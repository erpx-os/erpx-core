//! Owner-local axum ingress for the native R3 country-packs read. Host/Holding
//! targets, Company scope, payload order and error mapping are owned here;
//! PostgreSQL execution lives in `postgres`. There is no TypeScript SQL
//! fallback for this operation.

use super::application::{CountryPacksRead, CountryPacksWrite};
use super::domain::{
    CountryPackActor, CountryPackRow, invalid, parse_create_country_pack,
    parse_transition_country_pack, valid_id, valid_slug, write_unavailable,
};
use super::postgres::{PgCountryPacksRead, PgCountryPacksWrite};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::{get, post}, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

pub const MAX_BODY: usize = 1_048_576;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One exact registered browser origin/Holding pair. Duplicates or loose
/// patterns are rejected so one Holding cannot read another Holding's data.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountryPacksTarget {
    pub host: String,
    pub holding_slug: String,
}

pub type CountryPacksPorts = (
    CountryPacksTarget,
    Arc<dyn CountryPacksRead>,
    Arc<dyn CountryPacksWrite>,
);

struct Pair {
    reader: Arc<dyn CountryPacksRead>,
    /// `None` only for the reader-only test constructor; POST handlers
    /// fail closed with the write-unavailable error in that shape.
    writer: Option<Arc<dyn CountryPacksWrite>>,
}

struct PacksState {
    targets: BTreeMap<(String, String), Arc<Pair>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_COUNTRY_PACKS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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

/// The retained route is plain `Response.json({ data })` with no extra
/// headers; byte parity requires no Cache-Control/Referrer-Policy injection.
#[derive(serde::Serialize)]
struct PacksResponse {
    data: Vec<CountryPackRow>,
}

fn configure_pairs(
    entries: impl IntoIterator<Item = (CountryPacksTarget, Arc<Pair>)>,
) -> Result<BTreeMap<(String, String), Arc<Pair>>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pair) in entries {
        if target.host.is_empty()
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

fn finish(configured: BTreeMap<(String, String), Arc<Pair>>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/country-packs",
            get(country_packs).post(create_country_pack_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/country-packs/{pack_id}/transition",
            post(transition_country_pack_handler),
        )
        .with_state(Arc::new(PacksState {
            targets: configured,
        }))
}

/// Native router with one Pg owner reader and writer per registered
/// Holding pool. This is the composition mount form: GET list plus the
/// create (201) and transition (200) writes.
pub fn router(targets: Vec<(CountryPacksTarget, DatabasePool)>) -> Result<Router, BusinessError> {
    Ok(finish(configure_pairs(targets.into_iter().map(
        |(target, pool)| {
            (
                target,
                Arc::new(Pair {
                    reader: Arc::new(PgCountryPacksRead::new(pool.clone()))
                        as Arc<dyn CountryPacksRead>,
                    writer: Some(
                        Arc::new(PgCountryPacksWrite::new(pool)) as Arc<dyn CountryPacksWrite>,
                    ),
                }),
            )
        },
    ))?))
}

/// Reader-injection path used by owner-local contract tests. POST routes
/// fail closed (503) in this shape.
pub fn router_with_reader(
    targets: Vec<(CountryPacksTarget, Arc<dyn CountryPacksRead>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure_pairs(targets.into_iter().map(
        |(target, reader)| {
            (
                target,
                Arc::new(Pair {
                    reader,
                    writer: None,
                }),
            )
        },
    ))?))
}

/// Reader+writer injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<CountryPacksPorts>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure_pairs(targets.into_iter().map(
        |(target, reader, writer)| {
            (
                target,
                Arc::new(Pair {
                    reader,
                    writer: Some(writer),
                }),
            )
        },
    ))?))
}

fn pair(state: &PacksState, headers: &HeaderMap, slug: &str) -> Result<Arc<Pair>, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .cloned()
        .ok_or_else(missing)
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid()),
    }
}

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned)
        .ok_or_else(invalid)
}

fn actor(headers: &HeaderMap) -> Result<CountryPackActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let role = unique_header(headers, CONTEXT_ROLE)?
        .filter(|value| valid_id(value))
        .unwrap_or_default()
        .to_owned();
    Ok(CountryPackActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        role,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

/// Retained handler transport order: actor, JSON body, then the
/// Idempotency-Key presence check (`command(request)`).
fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique_header(headers, KEY_HEADER)?
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| {
            BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
        })
}

async fn json_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| {
        BusinessError::invalid("INVALID_JSON", "Request body must be valid JSON.")
    })
}

#[derive(serde::Serialize)]
struct WriteResponse {
    data: serde_json::Value,
}

async fn country_packs(
    State(state): State<Arc<PacksState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?;
        let company = unique_header(&headers, CONTEXT_COMPANY)?
            .filter(|value| valid_id(value))
            .ok_or_else(invalid)?;
        let rows = pair.reader.packs(company).await?;
        Ok::<_, BusinessError>(PacksResponse { data: rows })
    }
    .await;
    match result {
        Ok(body) => (StatusCode::OK, Json(body)).into_response(),
        Err(error) => error_response(error),
    }
}

async fn create_country_pack_handler(
    State(state): State<Arc<PacksState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?;
        let actor = actor(&headers)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let writer = pair.writer.as_ref().ok_or_else(write_unavailable)?;
        let input = parse_create_country_pack(&body)?;
        let data = writer.create(&actor, &input, &key).await?;
        Ok::<_, BusinessError>((StatusCode::CREATED, Json(WriteResponse { data })))
    }
    .await;
    match result {
        Ok(response) => response.into_response(),
        Err(error) => error_response(error),
    }
}

async fn transition_country_pack_handler(
    State(state): State<Arc<PacksState>>,
    Path((slug, pack_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?;
        let actor = actor(&headers)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let writer = pair.writer.as_ref().ok_or_else(write_unavailable)?;
        let input = parse_transition_country_pack(&body)?;
        let data = writer.transition(&actor, &pack_id, &input, &key).await?;
        Ok::<_, BusinessError>((StatusCode::OK, Json(WriteResponse { data })))
    }
    .await;
    match result {
        Ok(response) => response.into_response(),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::CountryPackFuture;
    use super::super::domain::unavailable;
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;

    struct Probe {
        rows: Vec<CountryPackRow>,
        fail: bool,
    }

    impl CountryPacksRead for Probe {
        fn packs<'a>(&'a self, _company: &'a str) -> CountryPackFuture<'a, Vec<CountryPackRow>> {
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

    fn target(host: &str, slug: &str) -> CountryPacksTarget {
        CountryPacksTarget {
            host: host.into(),
            holding_slug: slug.into(),
        }
    }

    fn row() -> CountryPackRow {
        CountryPackRow {
            id: "pack-1".into(),
            country_code: "TH".into(),
            version: "1".into(),
            status: "active".into(),
            effective_from: Some("2026-01-01".into()),
            effective_to: None,
            adapter_id: None,
            source_digest: None,
            record_version: 1,
            export_formats_json: json!(["csv"]),
            validated_by: Some("auditor".into()),
            updated_at: "2026-01-02".into(),
        }
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        let reader: Arc<dyn CountryPacksRead> = Arc::new(Probe {
            rows: vec![],
            fail: false,
        });
        assert!(router_with_reader(vec![(target("acme.test", "acme"), reader.clone())]).is_ok());
        assert!(
            router_with_reader(vec![
                (target("acme.test", "acme"), reader.clone()),
                (target("acme.test", "acme"), reader.clone()),
            ])
            .is_err()
        );
        assert!(router_with_reader(vec![]).is_err());
        assert!(router_with_reader(vec![(target("acme.test", "Acme"), reader)]).is_err());
    }

    #[test]
    fn payload_matches_the_retained_typescript_envelope() {
        let body = serde_json::to_string(&PacksResponse { data: vec![row()] }).unwrap();
        assert_eq!(
            body,
            r#"{"data":[{"id":"pack-1","country_code":"TH","version":"1","status":"active","effective_from":"2026-01-01","effective_to":null,"adapter_id":null,"source_digest":null,"record_version":1,"export_formats_json":["csv"],"validated_by":"auditor","updated_at":"2026-01-02"}]}"#
        );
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
    async fn router_scopes_holding_and_validates_company() {
        let reader: Arc<dyn CountryPacksRead> = Arc::new(Probe {
            rows: vec![row()],
            fail: false,
        });
        let router = router_with_reader(vec![(target("acme.test", "acme"), reader)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let get = |host: &str, slug: &str, company: &str| {
            format!(
                "GET /api/v1/holdings/{slug}/people/country-packs HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nx-erpx-context-company: {company}\r\n\r\n"
            )
        };
        let ok = http(addr, get("acme.test", "acme", "acme-co")).await;
        assert_eq!(ok.0, 200);
        assert_eq!(ok.1["data"][0]["country_code"], json!("TH"));
        assert_eq!(
            http(addr, get("other.test", "acme", "acme-co")).await.0,
            404
        );
        assert_eq!(
            http(addr, get("acme.test", "other", "acme-co")).await.0,
            404
        );
        assert_eq!(http(addr, get("acme.test", "acme", "bad id")).await.0, 422);
        server.abort();

        let failing: Arc<dyn CountryPacksRead> = Arc::new(Probe {
            rows: vec![],
            fail: true,
        });
        let router = router_with_reader(vec![(target("acme.test", "acme"), failing)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let failed = http(addr, get("acme.test", "acme", "acme-co")).await;
        assert_eq!(failed.0, 503);
        assert_eq!(
            failed.1["error"]["code"],
            "PEOPLE_PAYROLL_COUNTRY_PACKS_READ_UNAVAILABLE"
        );
        server.abort();
    }

    struct ProbeWrite {
        created: serde_json::Value,
        transitioned: serde_json::Value,
        fail_code: Option<BusinessError>,
    }

    impl CountryPacksWrite for ProbeWrite {
        fn create<'a>(
            &'a self,
            _actor: &'a CountryPackActor,
            _input: &'a super::super::domain::CreateCountryPackInput,
            _key: &'a str,
        ) -> CountryPackFuture<'a, serde_json::Value> {
            let fail = self.fail_code.clone();
            let created = self.created.clone();
            Box::pin(async move {
                if let Some(error) = fail {
                    return Err(error);
                }
                Ok(created)
            })
        }

        fn transition<'a>(
            &'a self,
            _actor: &'a CountryPackActor,
            _pack_id: &'a str,
            _input: &'a super::super::domain::TransitionCountryPackInput,
            _key: &'a str,
        ) -> CountryPackFuture<'a, serde_json::Value> {
            let fail = self.fail_code.clone();
            let transitioned = self.transitioned.clone();
            Box::pin(async move {
                if let Some(error) = fail {
                    return Err(error);
                }
                Ok(transitioned)
            })
        }
    }

    fn write_headers(host: &str, key: Option<&str>, permissions: &str) -> String {
        let key_line = key
            .map(|value| format!("idempotency-key: {value}\r\n"))
            .unwrap_or_default();
        format!(
            "Host: {host}\r\nConnection: close\r\n{key_line}x-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assign-1\r\nx-erpx-context-role: payroll\r\nx-erpx-context-permissions: {permissions}\r\ncontent-type: application/json\r\n"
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

    #[tokio::test]
    async fn post_create_transition_status_and_error_gates() {
        use super::super::domain::permission_required;
        let reader: Arc<dyn CountryPacksRead> = Arc::new(Probe {
            rows: vec![],
            fail: false,
        });
        let writer: Arc<dyn CountryPacksWrite> = Arc::new(ProbeWrite {
            created: json!({"id":"pack-1","countryCode":"SG","version":"v1","status":"testing","recordVersion":1,"adapterId":null}),
            transitioned: json!({"id":"pack-1","status":"validated","recordVersion":2}),
            fail_code: None,
        });
        let router =
            router_with_ports(vec![(target("acme.test", "acme"), reader, writer)]).unwrap();
        let (addr, server) = serve(router).await;
        let post = |route: &str, key: Option<&str>, permissions: &str, body: &str| {
            format!(
                "POST {route} HTTP/1.1\r\n{}content-length: {}\r\n\r\n{}",
                write_headers("acme.test", key, permissions),
                body.len(),
                body
            )
        };
        let create_body = r#"{"countryCode":"sg","version":"v1","rules":{"a":1}}"#;
        let created = http(
            addr,
            post(
                "/api/v1/holdings/acme/people/country-packs",
                Some("cmd-0001"),
                "payroll.prepare",
                create_body,
            ),
        )
        .await;
        assert_eq!(created.0, 201);
        assert_eq!(created.1["data"]["status"], json!("testing"));
        assert_eq!(created.1["data"]["recordVersion"], json!(1));

        let transition_body = r#"{"status":"validated","proof":"evidence"}"#;
        let transitioned = http(
            addr,
            post(
                "/api/v1/holdings/acme/people/country-packs/pack-1/transition",
                Some("cmd-0002"),
                "people.compensation.approve",
                transition_body,
            ),
        )
        .await;
        assert_eq!(transitioned.0, 200);
        assert_eq!(transitioned.1["data"]["status"], json!("validated"));
        assert_eq!(transitioned.1["data"]["recordVersion"], json!(2));

        // Missing Idempotency-Key: handler transport error.
        let no_key = http(
            addr,
            post(
                "/api/v1/holdings/acme/people/country-packs",
                None,
                "payroll.prepare",
                create_body,
            ),
        )
        .await;
        assert_eq!(no_key.0, 422);
        assert_eq!(no_key.1["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");

        // Invalid JSON body.
        let bad_json = http(
            addr,
            post(
                "/api/v1/holdings/acme/people/country-packs",
                Some("cmd-0001"),
                "payroll.prepare",
                "{nope",
            ),
        )
        .await;
        assert_eq!(bad_json.0, 422);
        assert_eq!(bad_json.1["error"]["code"], "INVALID_JSON");

        // Schema failure after parse.
        let bad_schema = http(
            addr,
            post(
                "/api/v1/holdings/acme/people/country-packs",
                Some("cmd-0001"),
                "payroll.prepare",
                r#"{"countryCode":"SGX","version":"v1","rules":{}}"#,
            ),
        )
        .await;
        assert_eq!(bad_schema.0, 422);
        assert_eq!(bad_schema.1["error"]["code"], "VALIDATION_FAILED");

        // Unknown holding target never reaches the writer.
        let wrong_host = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/people/country-packs HTTP/1.1\r\n{}content-length: {}\r\n\r\n{}",
                write_headers("other.test", Some("cmd-0001"), "payroll.prepare"),
                create_body.len(),
                create_body
            ),
        )
        .await;
        assert_eq!(wrong_host.0, 404);
        server.abort();

        // Writer business errors map through the shared envelope.
        let reader: Arc<dyn CountryPacksRead> = Arc::new(Probe {
            rows: vec![],
            fail: false,
        });
        let denying: Arc<dyn CountryPacksWrite> = Arc::new(ProbeWrite {
            created: json!({}),
            transitioned: json!({}),
            fail_code: Some(permission_required()),
        });
        let router =
            router_with_ports(vec![(target("acme.test", "acme"), reader, denying)]).unwrap();
        let (addr, server) = serve(router).await;
        let denied = http(
            addr,
            post(
                "/api/v1/holdings/acme/people/country-packs",
                Some("cmd-0001"),
                "",
                create_body,
            ),
        )
        .await;
        assert_eq!(denied.0, 403);
        assert_eq!(denied.1["error"]["code"], "PERMISSION_REQUIRED");
        server.abort();

        // Reader-only mounting fails POST closed with 503.
        let reader: Arc<dyn CountryPacksRead> = Arc::new(Probe {
            rows: vec![],
            fail: false,
        });
        let router = router_with_reader(vec![(target("acme.test", "acme"), reader)]).unwrap();
        let (addr, server) = serve(router).await;
        let unbound = http(
            addr,
            post(
                "/api/v1/holdings/acme/people/country-packs",
                Some("cmd-0001"),
                "payroll.prepare",
                create_body,
            ),
        )
        .await;
        assert_eq!(unbound.0, 503);
        assert_eq!(
            unbound.1["error"]["code"],
            "PEOPLE_PAYROLL_COUNTRY_PACKS_WRITE_UNAVAILABLE"
        );
        server.abort();
    }
}
