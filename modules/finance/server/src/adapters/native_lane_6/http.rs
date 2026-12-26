//! Owner-local axum ingress for the native Finance chart-list read.
//!
//! Composition supplies one pool per registered Holding; this router accepts no
//! SQL and no caller predicate. The exact `(Host, holding_slug)` pair selects a
//! single Holding reader, and the Company header is the only SQL bind.

use crate::adapters::finance_actor_context::{
    FinanceActorContextPort, deny_actor, require_company_header, resolve_actor,
};
use crate::adapters::native_lane_6::{
    application::{ChartListRead, handle},
    domain::{configuration_invalid, invalid_request, missing, valid_host, valid_slug},
    postgres::PgChartListRead,
};
use erpx_platform_runtime_server::public::{
    http_support::{
        HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
        State, StatusCode, header, routing::get, serde_json,
    },
    postgres::DatabasePool,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

/// A registered Holding host/slug pair. Both the Host header and the path slug
/// must match exactly; no suffix or first-holding fallback exists.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaneTarget {
    pub host: String,
    pub holding_slug: String,
}

struct LaneState {
    readers: BTreeMap<(String, String), Arc<dyn ChartListRead>>,
    actor: Arc<dyn FinanceActorContextPort>,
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

fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_request());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_request()))
        .transpose()
}

fn state_from<I>(entries: I) -> Result<Arc<LaneState>, BusinessError>
where
    I: IntoIterator<Item = (LaneTarget, Arc<dyn ChartListRead>)>,
{
    state_from_with_actor(entries, deny_actor())
}

fn state_from_with_actor<I>(
    entries: I,
    actor: Arc<dyn FinanceActorContextPort>,
) -> Result<Arc<LaneState>, BusinessError>
where
    I: IntoIterator<Item = (LaneTarget, Arc<dyn ChartListRead>)>,
{
    let mut readers = BTreeMap::new();
    for (target, reader) in entries {
        if !valid_host(&target.host)
            || !valid_slug(&target.holding_slug)
            || readers
                .insert((target.host.clone(), target.holding_slug.clone()), reader)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if readers.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Arc::new(LaneState { readers, actor }))
}

fn mounted(state: Arc<LaneState>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/native-lane-6/chart-list",
            get(read),
        )
        .with_state(state)
}

/// Build the router with one shared reader. Retained for injectable tests.
pub fn router_with_reader(
    reader: Arc<dyn ChartListRead>,
    targets: Vec<LaneTarget>,
) -> Result<Router, BusinessError> {
    router_with_reader_and_actor(reader, targets, deny_actor())
}

pub fn router_with_reader_and_actor(
    reader: Arc<dyn ChartListRead>,
    targets: Vec<LaneTarget>,
    actor: Arc<dyn FinanceActorContextPort>,
) -> Result<Router, BusinessError> {
    Ok(mounted(state_from_with_actor(
        targets.into_iter().map(|target| (target, reader.clone())),
        actor,
    )?))
}

/// Build the router with one owner reader per Holding pool. `pools[0]` is the
/// control plane; entry `i` pairs `config.holdings[i]` with `pools[i + 1]`.
pub fn router_for_holdings(
    targets: Vec<(LaneTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    router_for_holdings_with_actor(targets, deny_actor())
}

pub fn router_for_holdings_with_actor(
    targets: Vec<(LaneTarget, DatabasePool)>,
    actor: Arc<dyn FinanceActorContextPort>,
) -> Result<Router, BusinessError> {
    let state = state_from_with_actor(
        targets.into_iter().map(|(target, pool)| {
            let reader: Arc<dyn ChartListRead> = Arc::new(PgChartListRead::new(pool));
            (target, reader)
        }),
        actor,
    )?;
    Ok(mounted(state))
}

async fn read(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| valid_host(host))
            .ok_or_else(missing)?
            .to_owned();
        let reader = state
            .readers
            .get(&(host.clone(), slug.clone()))
            .ok_or_else(missing)?;
        let headers = request.headers().clone();
        let actor = resolve_actor(state.actor.as_ref(), &host, &slug, &headers, "finance.read")
            .await?;
        require_company_header(&actor, &headers)?;
        let value = handle(reader.as_ref(), &actor.company_id).await?;
        Ok::<_, BusinessError>(value)
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_lane_6::{application::ChartListFuture, domain::unavailable};

    struct FakeReader;

    impl ChartListRead for FakeReader {
        fn chart_list<'a>(&'a self, _company_id: &'a str) -> ChartListFuture<'a> {
            Box::pin(async {
                Ok(vec![
                    serde_json::json!({"id": "c1", "name": "Operations ledger"}),
                ])
            })
        }
    }

    fn target(host: &str, slug: &str) -> LaneTarget {
        LaneTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
        }
    }

    #[test]
    fn native_lane_6_router_requires_distinct_registered_targets() {
        let reader: Arc<dyn ChartListRead> = Arc::new(FakeReader);
        assert!(router_with_reader(reader.clone(), vec![]).is_err());
        assert!(
            router_with_reader(reader.clone(), vec![target("acme.example.com", "acme")]).is_ok()
        );
        assert!(
            router_with_reader(
                reader.clone(),
                vec![
                    target("acme.example.com", "acme"),
                    target("acme.example.com", "acme")
                ]
            )
            .is_err()
        );
        assert!(router_with_reader(reader, vec![target("", "acme")]).is_err());
    }

    #[test]
    fn native_lane_6_error_mapping_and_bounded_headers() {
        assert_eq!(
            error_response(unavailable()).status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            error_response(invalid_request()).status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(error_response(missing()).status(), StatusCode::NOT_FOUND);
        let response = bounded(serde_json::json!({"data": []}));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
    }
}
