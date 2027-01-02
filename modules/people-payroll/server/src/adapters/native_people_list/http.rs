//! Owner-local axum ingress for the native people-directory list read. Host and
//! Holding targets, Company/branch/department context headers, bounded query
//! values, payload order and error mapping are owned here; the PostgreSQL
//! execution lives in `postgres`. No TypeScript SQL or business fallback exists
//! for this operation.

use super::application::ListFuture;
use super::domain::{PersonListRow, filter, invalid, missing, valid_id};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");

/// One exact registered browser origin/Holding pair. Duplicates or loose
/// patterns are rejected so one Holding cannot read another Holding's people.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleListTarget {
    pub host: String,
    pub holding_slug: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleListScope {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    pub assignment_id: String,
    pub revision: i64,
    pub assignment_version: i64,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
}

pub struct PeopleListHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub company: &'a str,
    pub branch: Option<&'a str>,
    pub department: Option<&'a str>,
    pub level: Option<&'a str>,
    pub filter_department: Option<&'a str>,
}

pub trait PeopleListHttpBackend: Send + Sync {
    fn list<'a>(
        &'a self,
        request: PeopleListHttpRequest<'a>,
    ) -> ListFuture<'a, Vec<PersonListRow>>;
}

type PeopleListBackends = BTreeMap<(String, String), Arc<dyn PeopleListHttpBackend>>;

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

#[derive(serde::Serialize)]
struct ListResponse {
    data: Vec<PersonListRow>,
}

fn bounded(body: ListResponse) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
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

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_PEOPLE_LIST_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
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

fn legacy_scope_present(headers: &HeaderMap, name: HeaderName) -> bool {
    !matches!(unique_header(headers, name), Ok(None))
}

/// Only the two query keys the retired route read are accepted. A duplicate
/// key or an unexpected value fails closed; unknown keys are ignored exactly as
/// the TypeScript `URLSearchParams.get` call ignored them.
fn query_value(query: Option<&str>, key: &str) -> Result<Option<String>, BusinessError> {
    let mut found = None;
    for pair in query
        .unwrap_or("")
        .split('&')
        .filter(|part| !part.is_empty())
    {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == key && found.replace(value.to_owned()).is_some() {
            return Err(invalid());
        }
    }
    filter(found.as_deref())
}

fn configure<T>(
    entries: impl IntoIterator<Item = (PeopleListTarget, T)>,
) -> Result<BTreeMap<(String, String), T>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader) in entries {
        if target.host.is_empty()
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

pub fn composed_people_list_router(
    targets: Vec<(PeopleListTarget, Arc<dyn PeopleListHttpBackend>)>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people-payroll/people-list",
            get(composed_people),
        )
        .with_state(Arc::new(configure(targets)?)))
}

struct Transport {
    company: String,
    branch: Option<String>,
    department: Option<String>,
    level: Option<String>,
    filter_department: Option<String>,
}

fn transport(headers: &HeaderMap, raw: Option<&str>) -> Result<Transport, BusinessError> {
    let company = match unique_header(headers, CONTEXT_COMPANY) {
        Ok(Some(value)) if valid_id(value) => value.to_owned(),
        _ => return Err(invalid()),
    };
    if legacy_scope_present(headers, CONTEXT_BRANCH)
        || legacy_scope_present(headers, CONTEXT_DEPARTMENT)
    {
        return Err(invalid());
    }
    let branch = match unique_header(headers, WORKSPACE_BRANCH) {
        Ok(Some(value)) if valid_slug(value) => Some(value.to_owned()),
        Ok(None) => None,
        _ => return Err(invalid()),
    };
    let department = match unique_header(headers, WORKSPACE_DEPARTMENT) {
        Ok(Some(value)) if valid_slug(value) => Some(value.to_owned()),
        Ok(None) => None,
        _ => return Err(invalid()),
    };
    Ok(Transport {
        company,
        branch,
        department,
        level: query_value(raw, "levelId")?,
        filter_department: query_value(raw, "departmentId")?,
    })
}

fn request_host(headers: &HeaderMap) -> Result<String, BusinessError> {
    match unique_header(headers, header::HOST) {
        Ok(Some(host)) if !host.is_empty() => Ok(host.to_owned()),
        _ => Err(missing()),
    }
}

async fn composed_people(
    State(state): State<Arc<PeopleListBackends>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let host = match request_host(&headers) {
        Ok(host) => host,
        Err(error) => return error_response(error),
    };
    let backend = match state.get(&(host.clone(), slug.clone())) {
        Some(backend) => backend.clone(),
        None => return error_response(missing()),
    };
    let transport = match transport(&headers, request.uri().query()) {
        Ok(transport) => transport,
        Err(error) => return error_response(error),
    };
    let rows = backend
        .list(PeopleListHttpRequest {
            host: &host,
            holding_slug: &slug,
            headers: &headers,
            company: &transport.company,
            branch: transport.branch.as_deref(),
            department: transport.department.as_deref(),
            level: transport.level.as_deref(),
            filter_department: transport.filter_department.as_deref(),
        })
        .await;
    match rows {
        Ok(rows) => bounded(ListResponse { data: rows }),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_people_list::domain::{
        conflict, fixture_row, forbidden, unauthenticated, unavailable,
    };
    use crate::adapters::native_people_list::postgres::SQL_ORACLE_SHA256;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;
    use sha2::Digest;
    use std::sync::Mutex;

    #[derive(Clone, Copy)]
    enum BackendFail {
        Unauthenticated,
        Forbidden,
        Conflict,
        Unavailable,
    }

    struct Capture {
        seen: Arc<
            Mutex<
                Vec<(
                    String,
                    Option<String>,
                    Option<String>,
                    Option<String>,
                    Option<String>,
                )>,
            >,
        >,
        fail: Arc<Mutex<Option<BackendFail>>>,
    }

    impl Capture {
        fn new() -> Self {
            Self {
                seen: Arc::new(Mutex::new(Vec::new())),
                fail: Arc::new(Mutex::new(None)),
            }
        }
    }

    impl PeopleListHttpBackend for Capture {
        fn list<'a>(
            &'a self,
            request: PeopleListHttpRequest<'a>,
        ) -> ListFuture<'a, Vec<PersonListRow>> {
            self.seen.lock().unwrap().push((
                request.company.to_owned(),
                request.branch.map(str::to_owned),
                request.department.map(str::to_owned),
                request.level.map(str::to_owned),
                request.filter_department.map(str::to_owned),
            ));
            let fail = *self.fail.lock().unwrap();
            Box::pin(async move {
                match fail {
                    None => Ok(vec![fixture_row()]),
                    Some(BackendFail::Unauthenticated) => Err(unauthenticated()),
                    Some(BackendFail::Forbidden) => Err(forbidden()),
                    Some(BackendFail::Conflict) => Err(conflict()),
                    Some(BackendFail::Unavailable) => Err(unavailable()),
                }
            })
        }
    }

    fn target(host: &str, slug: &str) -> PeopleListTarget {
        PeopleListTarget {
            host: host.into(),
            holding_slug: slug.into(),
        }
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        let backend: Arc<dyn PeopleListHttpBackend> = Arc::new(Capture::new());
        assert!(
            composed_people_list_router(vec![(target("acme.test", "acme"), backend.clone())])
                .is_ok()
        );
        assert!(
            composed_people_list_router(vec![
                (target("acme.test", "acme"), backend.clone()),
                (target("acme.test", "acme"), backend.clone()),
            ])
            .is_err()
        );
        assert!(composed_people_list_router(vec![]).is_err());
        assert!(
            composed_people_list_router(vec![(target("acme.test", "Acme"), backend)]).is_err()
        );
    }

    #[test]
    fn payload_matches_the_retired_typescript_output() {
        let body = serde_json::to_string(&ListResponse {
            data: vec![fixture_row()],
        })
        .unwrap();
        let hex = sha2::Sha256::digest(body.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(
            hex, "d9b65f42da52f75dfb1bc00945a66b972ee0f5906ae59c798612c5a8534084e0",
            "update this oracle in Rust and tests/unit/people_payroll/native-people-list.test.ts"
        );
        assert_eq!(SQL_ORACLE_SHA256.len(), 64);
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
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

    #[tokio::test]
    async fn composed_transport_binds_scope_and_rejects_before_backend() {
        let backend = Arc::new(Capture::new());
        let router = composed_people_list_router(vec![(
            target("acme.test", "acme"),
            backend.clone() as Arc<dyn PeopleListHttpBackend>,
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let get = |host: &str, slug: &str, company: &str, query: &str| {
            format!(
                "GET /api/v1/holdings/{slug}/people-payroll/people-list{query} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\
                 x-erpx-context-company: {company}\r\nx-erpx-context-assignment: asg-1\r\n\
                 x-erpx-context-revision: 7\r\nx-erpx-context-assignment-version: 2\r\n\
                 x-erpx-workspace-branch: bangkok-branch\r\n\
                 x-erpx-workspace-department: engineering\r\n\r\n"
            )
        };
        let ok = http(
            addr,
            get(
                "acme.test",
                "acme",
                "acme-co",
                "?levelId=unset&departmentId=dept-2",
            ),
        )
        .await;
        assert_eq!(ok.0, 200);
        assert_eq!(ok.1["data"][0]["id"], json!("person-1"));
        let bound = backend.seen.lock().unwrap().last().cloned().unwrap();
        assert_eq!(bound.0, "acme-co");
        assert_eq!(bound.1.as_deref(), Some("bangkok-branch"));
        assert_eq!(bound.2.as_deref(), Some("engineering"));
        assert_eq!(bound.3.as_deref(), Some("unset"));
        assert_eq!(bound.4.as_deref(), Some("dept-2"));

        assert_eq!(
            http(addr, get("other.test", "acme", "acme-co", "")).await.0,
            404
        );
        assert_eq!(
            http(addr, get("acme.test", "other", "acme-co", "")).await.0,
            404
        );
        assert_eq!(
            http(addr, get("acme.test", "acme", "bad company", ""))
                .await
                .0,
            422
        );
        assert_eq!(
            http(
                addr,
                get("acme.test", "acme", "acme-co", "?levelId=drop%20table")
            )
            .await
            .0,
            422
        );
        assert_eq!(
            http(
                addr,
                get("acme.test", "acme", "acme-co", "?levelId=a&levelId=b")
            )
            .await
            .0,
            422
        );
        assert_eq!(
            http(
                addr,
                "GET /api/v1/holdings/acme/people-payroll/people-list HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-branch: branch-1\r\n\r\n".into()
            )
            .await
            .0,
            422
        );
        assert_eq!(
            http(
                addr,
                "GET /api/v1/holdings/acme/people-payroll/people-list HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\nx-erpx-context-company: acme-co\r\nx-erpx-workspace-branch: bangkok-branch\r\nx-erpx-workspace-branch: other-branch\r\n\r\n".into()
            )
            .await
            .0,
            422
        );
        assert_eq!(
            http(
                addr,
                "GET /api/v1/holdings/acme/people-payroll/people-list HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\nx-erpx-context-company: acme-co\r\nx-erpx-workspace-branch: Bad Branch!\r\n\r\n".into()
            )
            .await
            .0,
            422
        );
        assert_eq!(
            http(
                addr,
                "GET /api/v1/holdings/acme/people-payroll/people-list HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\nx-erpx-context-company: acme-co\r\nx-erpx-workspace-branch: bangkok-branch\r\n\r\n".into()
            )
            .await
            .0,
            200
        );
        assert_eq!(backend.seen.lock().unwrap().len(), 2);
        server.abort();
    }

    #[tokio::test]
    async fn composed_backend_errors_pass_through_without_rows() {
        let backend = Arc::new(Capture::new());
        let router = composed_people_list_router(vec![(
            target("acme.test", "acme"),
            backend.clone() as Arc<dyn PeopleListHttpBackend>,
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let request = "GET /api/v1/holdings/acme/people-payroll/people-list HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-assignment: asg-1\r\nx-erpx-context-revision: 7\r\nx-erpx-context-assignment-version: 2\r\n\r\n";
        for (fail, status, code) in [
            (BackendFail::Unauthenticated, 401, "UNAUTHENTICATED"),
            (BackendFail::Forbidden, 403, "PERMISSION_REQUIRED"),
            (BackendFail::Conflict, 409, "WORK_CONTEXT_CHANGED"),
            (
                BackendFail::Unavailable,
                503,
                "PEOPLE_PAYROLL_PEOPLE_LIST_READ_UNAVAILABLE",
            ),
        ] {
            *backend.fail.lock().unwrap() = Some(fail);
            let denied = http(addr, request.into()).await;
            assert_eq!(denied.0, status);
            assert_eq!(denied.1["error"]["code"], code);
            assert!(denied.1.get("data").is_none());
        }
        server.abort();
    }

    #[tokio::test]
    async fn composed_router_forwards_headers_and_transport_to_backend() {
        struct ComposedProbe {
            seen: Mutex<Vec<(String, String, String, Option<String>, String)>>,
            fail: bool,
        }

        impl PeopleListHttpBackend for ComposedProbe {
            fn list<'a>(
                &'a self,
                request: PeopleListHttpRequest<'a>,
            ) -> ListFuture<'a, Vec<PersonListRow>> {
                self.seen.lock().unwrap().push((
                    request.host.to_owned(),
                    request.holding_slug.to_owned(),
                    request.company.to_owned(),
                    request.level.map(str::to_owned),
                    request
                        .headers
                        .get(header::COOKIE)
                        .and_then(|value| value.to_str().ok())
                        .unwrap_or_default()
                        .to_owned(),
                ));
                let fail = self.fail;
                Box::pin(async move {
                    if fail {
                        return Err(forbidden());
                    }
                    Ok(vec![fixture_row()])
                })
            }
        }

        let backend = Arc::new(ComposedProbe {
            seen: Mutex::new(Vec::new()),
            fail: false,
        });
        let router = composed_people_list_router(vec![(
            target("acme.test", "acme"),
            backend.clone() as Arc<dyn PeopleListHttpBackend>,
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let ok = http(
            addr,
            "GET /api/v1/holdings/acme/people-payroll/people-list?levelId=unset HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\nCookie: account=synthetic\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-assignment: asg-1\r\nx-erpx-context-revision: 7\r\nx-erpx-context-assignment-version: 2\r\n\r\n".into(),
        )
        .await;
        assert_eq!(ok.0, 200);
        assert_eq!(ok.1["data"][0]["id"], json!("person-1"));
        assert_eq!(
            http(
                addr,
                "GET /api/v1/holdings/other.test/people-payroll/people-list HTTP/1.1\r\nHost: other.test\r\nConnection: close\r\nx-erpx-context-company: acme-co\r\n\r\n".into()
            )
            .await
            .0,
            404
        );
        assert_eq!(
            http(
                addr,
                "GET /api/v1/holdings/acme/people-payroll/people-list HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\nx-erpx-context-assignment: asg-1\r\n\r\n".into()
            )
            .await
            .0,
            422
        );
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            &[(
                "acme.test".to_owned(),
                "acme".to_owned(),
                "acme-co".to_owned(),
                Some("unset".to_owned()),
                "account=synthetic".to_owned(),
            )]
        );
        server.abort();

        let denied_backend = Arc::new(ComposedProbe {
            seen: Mutex::new(Vec::new()),
            fail: true,
        });
        let router = composed_people_list_router(vec![(
            target("acme.test", "acme"),
            denied_backend.clone() as Arc<dyn PeopleListHttpBackend>,
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let denied = http(
            addr,
            "GET /api/v1/holdings/acme/people-payroll/people-list HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-assignment: asg-1\r\nx-erpx-context-revision: 7\r\nx-erpx-context-assignment-version: 2\r\n\r\n".into(),
        )
        .await;
        assert_eq!(denied.0, 403);
        assert_eq!(denied.1["error"]["code"], "PERMISSION_REQUIRED");
        server.abort();
    }
}
