//! Owner-local axum ingress for the native POS customer-search read.
//!
//! Transport facts only: registered Host/Holding target, exact bounded Company
//! header, composition-supplied authority/package decisions and a strict query
//! parser. The pool-backed owner reader owns the SQL, the projection and the
//! complete response payload.

use crate::adapters::actor_context::{
    PosActorContextPort, deny_actor, require_company_header, resolve_actor,
};
use crate::adapters::native_customer_search::application::{search, PosCustomerReader};
use crate::adapters::native_customer_search::domain::{
    CustomerActorDecision, CustomerPackageDecision, CustomerSearchQuery, invalid,
};
use crate::adapters::native_customer_search::postgres::PgCustomerSearchReader;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

const MAX_QUERY_BYTES: usize = 1024;

pub struct CustomerSearchTarget {
    pub host: String,
    pub holding_slug: String,
}

struct CustomerSearchState {
    targets: BTreeMap<(String, String), Arc<dyn PosCustomerReader>>,
    actor: Arc<dyn PosActorContextPort>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "POS_CUSTOMERS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_POS_CUSTOMERS_UNAVAILABLE",
        "The native POS customer service is unavailable.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_')
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = bytes.get(index + 1).copied().ok_or_else(invalid)?;
                let low = bytes.get(index + 2).copied().ok_or_else(invalid)?;
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                let byte = (hex(high).ok_or_else(invalid)? << 4) | hex(low).ok_or_else(invalid)?;
                decoded.push(byte);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|_| invalid())
}

/// Parse the single optional `q` filter, rejecting duplicates, unknown keys
/// and malformed percent escapes exactly like the retained Next query.
fn parse_query(query: Option<&str>) -> Result<String, BusinessError> {
    let Some(query) = query.filter(|value| !value.is_empty()) else {
        return Ok(String::new());
    };
    if query.chars().count() > MAX_QUERY_BYTES {
        return Err(invalid());
    }
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').ok_or_else(invalid)?;
        if decode(name)? != "q" {
            return Err(invalid());
        }
        return decode(value);
    }
    Ok(String::new())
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

impl CustomerSearchState {
    fn with_readers_and_actor(
        entries: Vec<(CustomerSearchTarget, Arc<dyn PosCustomerReader>)>,
        actor: Arc<dyn PosActorContextPort>,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for (target, reader) in entries {
            if target.host.is_empty()
                || !valid_slug(&target.holding_slug)
                || configured
                    .insert(
                        (target.host.clone(), target.holding_slug.clone()),
                        reader,
                    )
                    .is_some()
            {
                return Err(configuration_invalid());
            }
        }
        if configured.is_empty() {
            return Err(configuration_invalid());
        }
        Ok(Self {
            targets: configured,
            actor,
        })
    }

    async fn customers(&self, headers: &HeaderMap, slug: &str, query: Option<&str>) -> Response {
        match self.customers_inner(headers, slug, query).await {
            Ok(rows) => bounded(serde_json::json!({"data": rows})),
            Err(error) => error_response(error),
        }
    }

    async fn customers_inner(
        &self,
        headers: &HeaderMap,
        slug: &str,
        query: Option<&str>,
    ) -> Result<Vec<serde_json::Value>, BusinessError> {
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let actor = resolve_actor(self.actor.as_ref(), host, slug, headers).await?;
        let reader = self
            .targets
            .get(&(host.to_owned(), slug.to_owned()))
            .ok_or_else(missing)?;
        require_company_header(&actor, headers)?;
        let query = CustomerSearchQuery {
            company: actor.company_id.clone(),
            q: parse_query(query)?,
            actor: CustomerActorDecision {
                read: actor.has_permission("pos.read"),
                department: actor.department(),
            },
            package: CustomerPackageDecision {
                enforced: actor.package_enforced,
                history: actor.package_history,
            },
        };
        search(reader.as_ref(), &query)
            .await
            .map_err(|error| {
                if matches!(error.kind, FailureKind::Unavailable) {
                    unavailable()
                } else {
                    error
                }
            })
    }
}

async fn customers(
    State(state): State<Arc<CustomerSearchState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    state.customers(&headers, &slug, query.as_deref()).await
}

pub fn router(
    pool: DatabasePool,
    targets: Vec<CustomerSearchTarget>,
) -> Result<Router, BusinessError> {
    router_with_reader(Arc::new(PgCustomerSearchReader::new(pool)), targets)
}

pub fn router_with_actor(
    pool: DatabasePool,
    targets: Vec<CustomerSearchTarget>,
    actor: Arc<dyn PosActorContextPort>,
) -> Result<Router, BusinessError> {
    router_with_reader_and_actor(Arc::new(PgCustomerSearchReader::new(pool)), targets, actor)
}

pub fn router_with_reader(
    reader: Arc<dyn PosCustomerReader>,
    targets: Vec<CustomerSearchTarget>,
) -> Result<Router, BusinessError> {
    router_with_readers(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )
}

pub fn router_with_reader_and_actor(
    reader: Arc<dyn PosCustomerReader>,
    targets: Vec<CustomerSearchTarget>,
    actor: Arc<dyn PosActorContextPort>,
) -> Result<Router, BusinessError> {
    router_with_readers_and_actor(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
        actor,
    )
}

pub fn router_for_holdings(
    targets: Vec<(CustomerSearchTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    router_with_readers(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    Arc::new(PgCustomerSearchReader::new(pool)) as Arc<dyn PosCustomerReader>,
                )
            })
            .collect(),
    )
}

pub fn router_for_holdings_with_actor(
    targets: Vec<(CustomerSearchTarget, DatabasePool)>,
    actor: Arc<dyn PosActorContextPort>,
) -> Result<Router, BusinessError> {
    router_with_readers_and_actor(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    Arc::new(PgCustomerSearchReader::new(pool)) as Arc<dyn PosCustomerReader>,
                )
            })
            .collect(),
        actor,
    )
}

pub fn router_with_readers(
    entries: Vec<(CustomerSearchTarget, Arc<dyn PosCustomerReader>)>,
) -> Result<Router, BusinessError> {
    router_with_readers_and_actor(entries, deny_actor())
}

pub fn router_with_readers_and_actor(
    entries: Vec<(CustomerSearchTarget, Arc<dyn PosCustomerReader>)>,
    actor: Arc<dyn PosActorContextPort>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pos/customers/search",
            get(customers),
        )
        .with_state(Arc::new(CustomerSearchState::with_readers_and_actor(
            entries, actor,
        )?)))
}
