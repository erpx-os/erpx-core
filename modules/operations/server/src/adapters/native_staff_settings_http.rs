//! Owner-local axum ingress for the native staff-settings writes.
//!
//! Transport facts only: exact registered Host/Holding target, Origin,
//! Idempotency-Key and a bounded JSON body. The injected authority port
//! resolves the current Account/IAM context; the owner store executes the
//! serializable command unit. Composition mounts this router.

use super::native_staff_settings_pg::PgStaffSettingsStore;
use crate::application::staff_settings::{
    AssignLevelInput, HeadInput, SaveLevelInput, StaffSettingsAuthority, StaffSettingsCommand,
    StaffSettingsFuture, StaffSettingsHandler, StaffSettingsReceipt, StaffSettingsRequest,
};
use crate::application::staff_settings_org::StaffOrganizationPort;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::post,
    serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub trait StaffSettingsBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: StaffSettingsCommandRequest<'a>,
    ) -> StaffSettingsFuture<'a, StaffSettingsReceipt>;
}

#[derive(Clone, Debug)]
pub enum StaffSettingsHttpCommand {
    SaveLevel {
        id: Option<String>,
        input: SaveLevelInput,
    },
    AssignLevel {
        id: String,
        input: AssignLevelInput,
    },
    SetDepartmentHead {
        id: String,
        input: HeadInput,
    },
}

pub struct StaffSettingsCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: CommandKey,
    pub command: StaffSettingsHttpCommand,
}

/// Registered target. `origin` is the exact browser origin for the Holding.
#[derive(Clone, Debug)]
pub struct StaffSettingsTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

pub struct StaffSettingsHttpTarget {
    pub target: StaffSettingsTarget,
    pub backend: Arc<dyn StaffSettingsBackend>,
}

struct RouterState {
    targets: BTreeMap<(String, String), StaffSettingsHttpTarget>,
}

/// Default owner backend: one Holding pool and the caller-supplied IAM
/// authority. Composition never supplies a raw pool to an unregistered host.
pub struct PgStaffSettingsBackend {
    handler: StaffSettingsHandler,
}

impl PgStaffSettingsBackend {
    pub fn new(
        pool: DatabasePool,
        authority: Arc<dyn StaffSettingsAuthority>,
    ) -> Self {
        Self::with_organization(pool, authority, Arc::new(
            crate::application::staff_settings_org::NoStaffOrganizationPort,
        ))
    }

    /// The composed Organization port is mounted here; it runs on the same
    /// Holding transaction and is the only way assign/head can succeed.
    pub fn with_organization(
        pool: DatabasePool,
        authority: Arc<dyn StaffSettingsAuthority>,
        organization: Arc<dyn StaffOrganizationPort>,
    ) -> Self {
        Self {
            handler: StaffSettingsHandler::new(
                authority,
                Arc::new(PgStaffSettingsStore::with_organization(pool, organization)),
            ),
        }
    }
}

impl StaffSettingsBackend for PgStaffSettingsBackend {
    fn command<'a>(
        &'a self,
        request: StaffSettingsCommandRequest<'a>,
    ) -> StaffSettingsFuture<'a, StaffSettingsReceipt> {
        let command = match request.command {
            StaffSettingsHttpCommand::SaveLevel { id, input } => {
                StaffSettingsCommand::SaveLevel { id, input }
            }
            StaffSettingsHttpCommand::AssignLevel { id, input } => {
                StaffSettingsCommand::AssignLevel { id, input }
            }
            StaffSettingsHttpCommand::SetDepartmentHead { id, input } => {
                StaffSettingsCommand::SetDepartmentHead { id, input }
            }
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|value| value.as_millis().min(i64::MAX as u128) as i64)
            .unwrap_or(0);
        let key = request.key.as_str().to_owned();
        let handler = &self.handler;
        Box::pin(async move {
            handler
                .execute(
                    StaffSettingsRequest {
                        host: request.host,
                        holding_slug: request.holding_slug,
                        headers: request.headers,
                    },
                    &key,
                    command,
                    now,
                )
                .await
        })
    }
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "STAFF_SETTINGS_REQUEST_INVALID",
        "Use one bounded staff settings request.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "STAFF_SETTINGS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Staff action not found.")
}

fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_')
}

fn valid_origin(value: &str) -> bool {
    value
        .strip_prefix("https://")
        .is_some_and(|rest| !rest.is_empty() && !rest.contains('/') && !rest.contains('@'))
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first.map(|value| value.to_str().map_err(|_| invalid())).transpose()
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

fn envelope(receipt: &StaffSettingsReceipt) -> serde_json::Value {
    serde_json::json!({"data": {
        "id": receipt.id,
        "operation": receipt.operation,
        "version": receipt.version,
    }})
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

/// Build the router from composition-owned backends.
pub fn router(targets: Vec<StaffSettingsHttpTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for entry in targets {
        let target = entry.target;
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    StaffSettingsHttpTarget {
                        target,
                        backend: entry.backend,
                    },
                )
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
            "/api/v1/holdings/{holding_slug}/staff-settings/levels",
            post(save_level_create),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/staff-settings/levels/{id}",
            post(save_level_update),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/staff-settings/engagements/{id}/level",
            post(assign_level),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/staff-settings/departments/{id}/head",
            post(set_department_head),
        )
        .with_state(Arc::new(RouterState {
            targets: configured,
        })))
}

/// One owner pool per registered Holding plus the caller's current IAM
/// authority. This is the single line the lead mounts in composition.
pub fn router_for_holdings(
    targets: Vec<(StaffSettingsTarget, DatabasePool)>,
    authority: Arc<dyn StaffSettingsAuthority>,
) -> Result<Router, BusinessError> {
    router_with_organization(targets, authority, Arc::new(
        crate::application::staff_settings_org::NoStaffOrganizationPort,
    ))
}

/// Mount point for the composed Organization owner port. One shared port is
/// stateless; all owner reads and effects stay on each Holding's connection.
pub fn router_for_holdings_with_organization(
    targets: Vec<(StaffSettingsTarget, DatabasePool)>,
    authority: Arc<dyn StaffSettingsAuthority>,
    organization: Arc<dyn StaffOrganizationPort>,
) -> Result<Router, BusinessError> {
    router_with_organization(targets, authority, organization)
}

fn router_with_organization(
    targets: Vec<(StaffSettingsTarget, DatabasePool)>,
    authority: Arc<dyn StaffSettingsAuthority>,
    organization: Arc<dyn StaffOrganizationPort>,
) -> Result<Router, BusinessError> {
    router(
        targets
            .into_iter()
            .map(|(target, pool)| StaffSettingsHttpTarget {
                target,
                backend: Arc::new(PgStaffSettingsBackend::with_organization(
                    pool,
                    authority.clone(),
                    organization.clone(),
                )) as Arc<dyn StaffSettingsBackend>,
            })
            .collect(),
    )
}

fn key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    let raw = unique_header(headers, HeaderName::from_static("idempotency-key"))?
        .ok_or_else(invalid)?;
    CommandKey::new(raw).map_err(|_| invalid())
}

fn origin(target: &StaffSettingsHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    if unique_header(headers, header::ORIGIN)? != Some(target.target.origin.as_str()) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(())
}

fn target<'a>(
    state: &'a RouterState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a StaffSettingsHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn body(request: Request) -> Result<serde_json::Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    if bytes.is_empty() {
        return Err(invalid());
    }
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if !value.is_object() {
        return Err(invalid());
    }
    Ok(value)
}

async fn run(
    state: Arc<RouterState>,
    slug: String,
    request: Request,
    command: fn(Option<String>, serde_json::Value) -> Result<StaffSettingsHttpCommand, BusinessError>,
    id: Option<String>,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some_and(|query| !query.is_empty()) {
            return Err(invalid());
        }
        origin(target, &headers)?;
        let key = key(&headers)?;
        if !unique_header(&headers, header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(invalid());
        }
        let parsed = command(id, body(request).await?)?;
        target
            .backend
            .command(StaffSettingsCommandRequest {
                host: &target.target.host,
                holding_slug: &target.target.holding_slug,
                headers: &headers,
                key,
                command: parsed,
            })
            .await
            .map(|receipt| envelope(&receipt))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

fn create(id: Option<String>, value: serde_json::Value) -> Result<StaffSettingsHttpCommand, BusinessError> {
    if id.is_some() {
        return Err(invalid());
    }
    Ok(StaffSettingsHttpCommand::SaveLevel {
        id: None,
        input: serde_json::from_value(value).map_err(|_| invalid())?,
    })
}

fn update(id: Option<String>, value: serde_json::Value) -> Result<StaffSettingsHttpCommand, BusinessError> {
    let id = id.ok_or_else(missing)?;
    Ok(StaffSettingsHttpCommand::SaveLevel {
        id: Some(id),
        input: serde_json::from_value(value).map_err(|_| invalid())?,
    })
}

fn assign(id: Option<String>, value: serde_json::Value) -> Result<StaffSettingsHttpCommand, BusinessError> {
    Ok(StaffSettingsHttpCommand::AssignLevel {
        id: id.ok_or_else(missing)?,
        input: serde_json::from_value(value).map_err(|_| invalid())?,
    })
}

fn head(id: Option<String>, value: serde_json::Value) -> Result<StaffSettingsHttpCommand, BusinessError> {
    Ok(StaffSettingsHttpCommand::SetDepartmentHead {
        id: id.ok_or_else(missing)?,
        input: serde_json::from_value(value).map_err(|_| invalid())?,
    })
}

async fn save_level_create(
    State(state): State<Arc<RouterState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    run(state, slug, request, create, None).await
}

async fn save_level_update(
    State(state): State<Arc<RouterState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, request, update, Some(id)).await
}

async fn assign_level(
    State(state): State<Arc<RouterState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, request, assign, Some(id)).await
}

async fn set_department_head(
    State(state): State<Arc<RouterState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    run(state, slug, request, head, Some(id)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::staff_settings::LEVEL_CREATE;

    #[test]
    fn envelope_matches_the_retained_data_shape() {
        let receipt = StaffSettingsReceipt {
            operation: LEVEL_CREATE,
            id: "level-1".into(),
            version: 1,
        };
        assert_eq!(
            envelope(&receipt),
            serde_json::json!({"data": {"id":"level-1","operation":"staff.level.create","version":1}})
        );
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        let info = || StaffSettingsTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
        };
        let entry = || StaffSettingsHttpTarget {
            target: info(),
            backend: Arc::new(Probe) as Arc<dyn StaffSettingsBackend>,
        };
        assert!(router(vec![entry()]).is_ok());
        assert!(router(vec![entry(), entry()]).is_err());
        assert!(router(vec![StaffSettingsHttpTarget {
            target: StaffSettingsTarget {
                origin: String::new(),
                ..info()
            },
            backend: Arc::new(Probe) as Arc<dyn StaffSettingsBackend>,
        }])
        .is_err());
    }

    struct Probe;

    impl StaffSettingsBackend for Probe {
        fn command<'a>(
            &'a self,
            _: StaffSettingsCommandRequest<'a>,
        ) -> StaffSettingsFuture<'a, StaffSettingsReceipt> {
            Box::pin(async {
                Ok(StaffSettingsReceipt {
                    operation: LEVEL_CREATE,
                    id: "level-1".into(),
                    version: 1,
                })
            })
        }
    }

    #[test]
    fn validation_codes_are_stable() {
        assert_eq!(missing().code, "NOT_FOUND");
        assert_eq!(status(FailureKind::Conflict), StatusCode::CONFLICT);
        assert!(valid_slug("acme-1"));
        assert!(!valid_slug("Acme"));
        assert!(valid_origin("https://acme.example.test"));
        assert!(!valid_origin("http://acme.example.test"));
    }
}
