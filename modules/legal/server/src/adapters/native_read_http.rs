//! Native Legal read-plan axum ingress.
//!
//! Transport facts only: an exact registered Host/Holding target, browser
//! Origin, a closed owner plan kind (read, guard or write branch) and the
//! caller's positional bind values. The owner planners validate every value
//! and count against the frozen registry; no SQL is accepted from the wire
//! and no TypeScript fallback exists. The returned statement is executed by
//! the caller on its own unit, so caller snapshot semantics stay inside the
//! caller's transaction.
use crate::adapters::native_read_plan::{plan_legal_guard, plan_legal_read, plan_legal_write};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;
const MAX_VALUES: usize = 64;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");

/// The owner-planned statement for one closed plan kind.
pub type NativeLegalPlanFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

/// Which frozen planner branch a route dispatches to. Read, guard and write
/// kinds never resolve across branches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegalPlanBranch {
    Read,
    Guard,
    Write,
}

/// One plan request: closed kind plus caller bind values in positional order.
pub struct NativeLegalPlanRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [Value],
    pub branch: LegalPlanBranch,
}

/// Pure owner backend. Composition injects it; it plans one exact static
/// statement and never opens a connection, commits or locks.
pub trait NativeLegalPlanBackend: Send + Sync {
    fn plan<'a>(&'a self, request: NativeLegalPlanRequest<'a>) -> NativeLegalPlanFuture<'a>;
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlanEnvelope {
    kind: String,
    #[serde(default)]
    values: Vec<Value>,
}

pub struct NativeLegalPlanTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn NativeLegalPlanBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), NativeLegalPlanTarget>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "LEGAL_READ_PLAN_INVALID",
        "Use a registered Legal plan kind with exact bind values.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "LEGAL_READ_ROUTE_CONFIG_INVALID",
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

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|p| {
                (1..=5).contains(&p.len())
                    && p.bytes().all(|b| b.is_ascii_digit())
                    && p.parse::<u16>().is_ok_and(|v| v > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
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

fn bounded_response(body: serde_json::Value) -> Response {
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

/// Plan one closed Legal kind on its branch. The branch planners validate
/// kind registration, bind count and every bind value; cross-branch kinds
/// never resolve.
pub fn plan(
    branch: LegalPlanBranch,
    kind: &str,
    values: &[Value],
) -> Result<serde_json::Value, BusinessError> {
    if kind.is_empty() || kind.len() > 120 || values.len() > MAX_VALUES {
        return Err(invalid());
    }
    let (sql, planned) = match branch {
        LegalPlanBranch::Read => {
            let statement = plan_legal_read(kind, values)?;
            (statement.sql, statement.values)
        }
        LegalPlanBranch::Guard => {
            let statement = plan_legal_guard(kind, values)?;
            (statement.sql, statement.values)
        }
        LegalPlanBranch::Write => {
            let statement = plan_legal_write(kind, values)?;
            (statement.sql, statement.values)
        }
    };
    Ok(serde_json::json!({
        "kind": kind,
        "statement": {"sql": sql, "values": planned},
    }))
}

/// Build the exact Holding-target Legal plan router. Every target must be a
/// distinct registered host/slug pair with a valid browser Origin.
pub fn native_legal_read_router(
    targets: Vec<NativeLegalPlanTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/legal/read-plan",
            post(read_plan),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/legal/guard-plan",
            post(guard_plan),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/legal/write-plan",
            post(write_plan),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

async fn read_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    plan_route(state, slug, request, LegalPlanBranch::Read).await
}

async fn guard_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    plan_route(state, slug, request, LegalPlanBranch::Guard).await
}

async fn write_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    plan_route(state, slug, request, LegalPlanBranch::Write).await
}

async fn plan_route(
    state: Arc<AppState>,
    slug: String,
    request: Request,
    branch: LegalPlanBranch,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let host = unique_header(&headers, header::HOST)?
            .filter(|v| !v.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let origin = unique_header(&headers, ORIGIN_HEADER)?.ok_or_else(forbidden)?;
        // fetch() forbids overriding Host, so native loopback POSTs arrive with a
        // loopback Host. Fall back to the validated Origin host; the exact Origin
        // check below still applies to the selected target.
        let target = state
            .targets
            .get(&(host, slug.clone()))
            .or_else(|| {
                origin
                    .strip_prefix("https://")
                    .and_then(|rest| match rest.rsplit_once(':') {
                        Some((h, _)) => Some(h),
                        None => Some(rest),
                    })
                    .and_then(|h| state.targets.get(&(h.to_owned(), slug.clone())))
            })
            .ok_or_else(missing)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let envelope: PlanEnvelope = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if envelope.kind.is_empty()
            || envelope.kind.len() > 120
            || envelope.values.len() > MAX_VALUES
        {
            return Err(invalid());
        }
        target
            .backend
            .plan(NativeLegalPlanRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: &envelope.kind,
                values: &envelope.values,
                branch,
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded_response(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_plan::{
        LEGAL_GUARD_KINDS, LEGAL_RD_KINDS, LEGAL_WRITE_KINDS, legal_guard_plan_sql,
        legal_read_plan_sql, legal_write_plan_sql,
    };

    fn null_binds(sql: &str) -> Vec<Value> {
        vec![Value::Null; sql.matches('?').count()]
    }

    #[test]
    fn every_kind_dispatches_only_on_its_branch() {
        // Registry-complete planner coverage lives in native_read_plan
        // tests; read kinds carry heterogeneous bind shapes (scheduled
        // fragments, id lists, built frames), so null binds cannot plan
        // every kind here. This transport test proves branch dispatch:
        // every kind fails closed on both foreign branches, and each
        // branch plans at least one registered kind end to end.
        assert!(!LEGAL_RD_KINDS.is_empty());
        assert!(!LEGAL_GUARD_KINDS.is_empty());
        assert!(!LEGAL_WRITE_KINDS.is_empty());
        let mut planned = 0usize;
        for kind in LEGAL_RD_KINDS {
            let sql = legal_read_plan_sql(kind).expect("read kind registered");
            let values = null_binds(sql);
            assert!(
                plan(LegalPlanBranch::Guard, kind, &values).is_err(),
                "read kind {kind} on guard branch"
            );
            assert!(
                plan(LegalPlanBranch::Write, kind, &values).is_err(),
                "read kind {kind} on write branch"
            );
            if let Ok(out) = plan(LegalPlanBranch::Read, kind, &values) {
                assert_eq!(out["kind"], *kind);
                planned += 1;
            }
        }
        assert!(planned > 0, "at least one read kind plans with null binds");
        let mut planned = 0usize;
        for kind in LEGAL_GUARD_KINDS {
            let sql = legal_guard_plan_sql(kind).expect("guard kind registered");
            let values = null_binds(sql);
            assert!(
                plan(LegalPlanBranch::Read, kind, &values).is_err(),
                "guard kind {kind} on read branch"
            );
            assert!(
                plan(LegalPlanBranch::Write, kind, &values).is_err(),
                "guard kind {kind} on write branch"
            );
            if plan(LegalPlanBranch::Guard, kind, &values).is_ok() {
                planned += 1;
            }
        }
        assert!(planned > 0, "at least one guard kind plans with null binds");
        let mut planned = 0usize;
        for kind in LEGAL_WRITE_KINDS {
            let sql = legal_write_plan_sql(kind).expect("write kind registered");
            let values = null_binds(sql);
            assert!(
                plan(LegalPlanBranch::Read, kind, &values).is_err(),
                "write kind {kind} on read branch"
            );
            assert!(
                plan(LegalPlanBranch::Guard, kind, &values).is_err(),
                "write kind {kind} on guard branch"
            );
            let out = plan(LegalPlanBranch::Write, kind, &values).expect("write kind plans");
            assert_eq!(out["statement"]["sql"], sql);
            assert_eq!(
                out["statement"]["values"],
                serde_json::to_value(&values).unwrap()
            );
            planned += 1;
        }
        assert_eq!(planned, LEGAL_WRITE_KINDS.len());
    }

    #[test]
    fn cross_branch_and_unknown_kinds_fail_closed() {
        let read_kind = LEGAL_RD_KINDS[0];
        let guard_kind = LEGAL_GUARD_KINDS[0];
        let write_kind = LEGAL_WRITE_KINDS[0];
        assert!(plan(LegalPlanBranch::Guard, read_kind, &[]).is_err());
        assert!(plan(LegalPlanBranch::Read, guard_kind, &[]).is_err());
        assert!(plan(LegalPlanBranch::Read, write_kind, &[]).is_err());
        assert!(plan(LegalPlanBranch::Write, read_kind, &[]).is_err());
        for branch in [
            LegalPlanBranch::Read,
            LegalPlanBranch::Guard,
            LegalPlanBranch::Write,
        ] {
            assert!(plan(branch, "legal_kind_does_not_exist", &[]).is_err());
            assert!(plan(branch, "", &[]).is_err());
        }
    }

    #[test]
    fn bind_count_mismatch_fails_closed() {
        let kind = LEGAL_RD_KINDS[0];
        let sql = legal_read_plan_sql(kind).unwrap();
        let mut values = null_binds(sql);
        values.push(Value::Null);
        assert!(plan(LegalPlanBranch::Read, kind, &values).is_err());
    }
}
