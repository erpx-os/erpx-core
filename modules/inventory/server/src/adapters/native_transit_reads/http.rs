//! Owner-local axum router for the native stock-transit GET reads.
//!
//! Exact registered Holding target, one Company header, one optional
//! bounded branch header; `{data}` envelope and `Cache-Control:
//! private, no-store` identical to the retained TS GET route. Composition
//! mounts this router; no TS SQL or fallback exists behind it.

use crate::adapters::native_transit_reads::application::{
    InventoryTransitRead, detail_envelope, list_envelope,
};
use crate::adapters::native_transit_reads::domain::{
    DETAIL_PATH, LIST_PATH, TransitDetailRequest, TransitListRequest, invalid, valid_id, valid_slug,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::adapters::native_transit_reads::postgres::PgInventoryTransitRead as PgReader;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransitTarget {
    pub host: String,
    pub holding_slug: String,
}

struct TransitState {
    readers: BTreeMap<(String, String), Arc<dyn InventoryTransitRead>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn config_invalid() -> BusinessError {
    invalid(
        "INVENTORY_TRANSIT_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid(
            "INVENTORY_TRANSIT_REQUEST_INVALID",
            "Use one bounded native Inventory transit read.",
        ));
    }
    first
        .map(|value| {
            value.to_str().map_err(|_| {
                invalid(
                    "INVENTORY_TRANSIT_REQUEST_INVALID",
                    "Use one bounded native Inventory transit read.",
                )
            })
        })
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

fn bounded(body: serde_json::Value) -> Response {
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

fn scope(
    state: &TransitState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(Arc<dyn InventoryTransitRead>, TransitListRequest), BusinessError> {
    if !valid_slug(slug) {
        return Err(invalid(
            "INVENTORY_TRANSIT_SLUG_INVALID",
            "Use one bounded native Inventory transit read.",
        ));
    }
    let host = unique_header(headers, header::HOST)?
        .filter(|h| !h.is_empty())
        .ok_or_else(missing)?;
    let reader = state
        .readers
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?
        .clone();
    let company = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|v| valid_id(v))
        .ok_or_else(|| {
            invalid(
                "INVENTORY_TRANSIT_COMPANY_INVALID",
                "Use one bounded Company context.",
            )
        })?
        .to_owned();
    let branch = unique_header(headers, CONTEXT_BRANCH)?
        .filter(|v| !v.is_empty())
        .map(|value| {
            if valid_id(value) {
                Ok(value.to_owned())
            } else {
                Err(invalid(
                    "INVENTORY_TRANSIT_BRANCH_INVALID",
                    "Use one bounded branch scope.",
                ))
            }
        })
        .transpose()?;
    let request = TransitListRequest { company, branch };
    request.validate()?;
    Ok((reader, request))
}

async fn list(
    State(state): State<Arc<TransitState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let (reader, request) = scope(&state, request.headers(), &slug)?;
        Ok(list_envelope(reader.list(&request).await?))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn detail(
    State(state): State<Arc<TransitState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if !valid_id(&id) {
            return Err(invalid(
                "INVENTORY_TRANSIT_ID_INVALID",
                "Use one bounded transport identity.",
            ));
        }
        let (reader, scoped) = scope(&state, request.headers(), &slug)?;
        let request = TransitDetailRequest {
            id,
            company: scoped.company,
            branch: scoped.branch,
        };
        request.validate()?;
        Ok(detail_envelope(reader.detail(&request).await?))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

fn build(
    readers: BTreeMap<(String, String), Arc<dyn InventoryTransitRead>>,
) -> Result<Router, BusinessError> {
    if readers.is_empty() {
        return Err(config_invalid());
    }
    Ok(Router::new()
        .route(LIST_PATH, get(list))
        .route(DETAIL_PATH, get(detail))
        .with_state(Arc::new(TransitState { readers })))
}

pub fn router(pool: DatabasePool, targets: Vec<TransitTarget>) -> Result<Router, BusinessError> {
    router_with_reader(Arc::new(PgReader::new(pool)), targets)
}

pub fn router_with_reader(
    reader: Arc<dyn InventoryTransitRead>,
    targets: Vec<TransitTarget>,
) -> Result<Router, BusinessError> {
    let mut readers = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || readers
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    reader.clone(),
                )
                .is_some()
        {
            return Err(config_invalid());
        }
    }
    build(readers)
}

pub fn router_for_holdings(
    targets: Vec<(TransitTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let mut readers = BTreeMap::new();
    for (target, pool) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || readers
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    Arc::new(PgReader::new(pool)) as Arc<dyn InventoryTransitRead>,
                )
                .is_some()
        {
            return Err(config_invalid());
        }
    }
    build(readers)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubReader;
    impl InventoryTransitRead for StubReader {
        fn list<'a>(
            &'a self,
            _r: &'a TransitListRequest,
        ) -> crate::adapters::native_transit_reads::application::TransitReadFuture<
            'a,
            Vec<serde_json::Value>,
        > {
            Box::pin(async { Ok(vec![]) })
        }
        fn detail<'a>(
            &'a self,
            _r: &'a TransitDetailRequest,
        ) -> crate::adapters::native_transit_reads::application::TransitReadFuture<
            'a,
            crate::adapters::native_transit_reads::application::TransitDetail,
        > {
            Box::pin(async { Err(crate::adapters::native_transit_reads::domain::not_found()) })
        }
    }

    #[test]
    fn router_requires_registered_distinct_targets() {
        assert!(router_for_holdings(vec![]).is_err());
        assert!(
            router_with_reader(
                Arc::new(StubReader),
                vec![
                    TransitTarget {
                        host: "acme.example.com".into(),
                        holding_slug: "acme".into()
                    },
                    TransitTarget {
                        host: "acme.example.com".into(),
                        holding_slug: "acme".into()
                    },
                ],
            )
            .is_err()
        );
        assert!(
            router_with_reader(
                Arc::new(StubReader),
                vec![TransitTarget {
                    host: "acme.example.com".into(),
                    holding_slug: "acme".into()
                }],
            )
            .is_ok()
        );
    }

    #[test]
    fn error_status_mapping_is_closed() {
        assert_eq!(
            status(FailureKind::InvalidInput),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(status(FailureKind::NotFound), StatusCode::NOT_FOUND);
        assert_eq!(
            status(FailureKind::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[test]
    fn duplicate_context_headers_are_rejected() {
        let mut headers = HeaderMap::new();
        headers.append(CONTEXT_COMPANY, HeaderValue::from_static("company-1"));
        headers.append(CONTEXT_COMPANY, HeaderValue::from_static("company-2"));
        assert!(unique_header(&headers, CONTEXT_COMPANY).is_err());
    }
}
