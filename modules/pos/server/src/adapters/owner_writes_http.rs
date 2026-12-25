//! Native axum command ingress for the POS owner-wide write slice.
//!
//! Transport facts only: typed allow-listed kind, positional values, exact
//! registered Holding Host/Origin (browser route), one Idempotency-Key and a
//! bounded body. The router never mints a session or authority; composition
//! resolves the current Company and opens the serializable owner unit. The
//! returned owner statement is executed there together with receipt/audit/outbox.
use crate::adapters::actor_context::{
    PosActorContext, PosActorContextPort, deny_actor, require_company_header, resolve_actor,
    scope_mismatch,
};
use crate::adapters::owner_write_execute::{plan_shape_ok, planned_only};
use crate::adapters::owner_writes::{expected_arity, supported, PosOwnerStatement};
use erpx_platform_runtime_server::public::http_support::{
    header, routing::post, HeaderMap, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "POS_OWNER_WRITE_INVALID",
        "Review the POS owner write request.",
    )
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

/// One owner write command. `kind` is an owner allow-listed discriminator;
/// `values` are positional arguments and never SQL text.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PosOwnerWriteCommand {
    pub company: String,
    pub kind: String,
    pub values: Vec<Value>,
}

pub type PosOwnerWriteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<PosOwnerStatement, BusinessError>> + Send + 'a>>;

pub type PosOwnerWriteExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<Value>, BusinessError>> + Send + 'a>>;

pub struct PosOwnerWriteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub company: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [Value],
    pub key: &'a str,
    pub actor: PosActorContext,
}

/// Composition-owned session, Company and serializable-unit adapter.
pub trait PosOwnerWriteBackend: Send + Sync {
    fn statement<'a>(&'a self, request: PosOwnerWriteRequest<'a>) -> PosOwnerWriteFuture<'a>;

    fn execute_plan<'a>(
        &'a self,
        _request: PosOwnerWriteRequest<'a>,
    ) -> PosOwnerWriteExecuteFuture<'a> {
        Box::pin(async { Ok(None) })
    }
}

#[derive(Clone)]
pub struct PosOwnerWriteTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn PosOwnerWriteBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), PosOwnerWriteTarget>,
    actor: Arc<dyn PosActorContextPort>,
    company_backends: BTreeMap<String, Arc<dyn PosOwnerWriteBackend>>,
    /// Test-profile fallback for unregistered fixture companies; the
    /// executor already routes pool selection per company with a holding
    /// pool fallback, so the same backend serves every company.
    default_company: Option<Arc<dyn PosOwnerWriteBackend>>,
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

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host.bytes().any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count()) && port.bytes().all(|b| b.is_ascii_digit())
            })
    })
}

fn decode(body: &[u8]) -> Result<PosOwnerWriteCommand, BusinessError> {
    if body.len() > BODY_LIMIT {
        return Err(invalid());
    }
    let command: PosOwnerWriteCommand = serde_json::from_slice(body).map_err(|_| invalid())?;
    // Exact-arity gate: arity-0 lock kinds carry no values; every other kind
    // must carry exactly its owner-SQL placeholder count (the same count the
    // statement planner enforces). Unknown kinds fail closed here too.
    if command.company.is_empty()
        || command.company.chars().count() > 200
        || !supported(&command.kind)
        || command.values.len() > 64
        || expected_arity(&command.kind) != Some(command.values.len())
    {
        return Err(invalid());
    }
    Ok(command)
}

fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    unique_header(headers, "idempotency-key")?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })
        .and_then(CommandKey::new)
}

fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PosOwnerWriteTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .map(|value| value.split(':').next().unwrap_or_default().to_owned())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    if unique_header(headers, "origin")?.is_some_and(|value| value != target.origin) {
        return Err(origin_forbidden());
    }
    Ok(target)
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

fn execute_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_OWNER_WRITE_EXECUTE_UNAVAILABLE",
        "The POS owner statement execution is unavailable.",
    )
}

fn bounded_executed(value: Value) -> Result<Response, BusinessError> {
    if !value.is_object()
        || value
            .as_object()
            .is_some_and(|object| object.contains_key("sql") || object.contains_key("values"))
    {
        return Err(execute_unavailable());
    }
    let body = serde_json::json!({ "data": value });
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, header::HeaderValue::from_static(value));
    }
    Ok(response)
}

fn bounded_plan(value: Value) -> Result<Response, BusinessError> {
    if !plan_shape_ok(&value) {
        return Err(execute_unavailable());
    }
    let body = serde_json::json!({ "data": value });
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, header::HeaderValue::from_static(value));
    }
    Ok(response)
}

fn bounded_owner_result(kind: &str, value: Value) -> Result<Response, BusinessError> {
    if planned_only(kind) {
        bounded_plan(value)
    } else {
        bounded_executed(value)
    }
}

struct Parsed {
    headers: HeaderMap,
    command: PosOwnerWriteCommand,
    key: CommandKey,
}

async fn parse(request: Request) -> Result<Parsed, BusinessError> {
    let headers = request.headers().clone();
    let content_type = unique_header(&headers, "content-type")?
        .ok_or_else(invalid)?
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if content_type != "application/json" {
        return Err(invalid());
    }
    let key = command_key(&headers)?;
    let body = to_bytes(request.into_body(), BODY_LIMIT + 1)
        .await
        .map_err(|_| invalid())?;
    let command = decode(&body)?;
    Ok(Parsed { headers, command, key })
}

async fn write(State(state): State<Arc<AppState>>, Path(slug): Path<String>, request: Request) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let host = unique_header(&headers, "host")?
            .filter(|value| !value.is_empty())
            .map(|value| value.split(':').next().unwrap_or_default().to_owned())
            .ok_or_else(missing)?;
        let actor = resolve_actor(state.actor.as_ref(), &host, &slug, &headers).await?;
        let parsed = parse(request).await?;
        let target = target(&state, &parsed.headers, &slug)?;
        require_company_header(&actor, &parsed.headers)?;
        if parsed.command.company != actor.company_id {
            return Err(scope_mismatch());
        }
        let executed = target
            .backend
            .execute_plan(PosOwnerWriteRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                company: &actor.company_id,
                headers: &parsed.headers,
                kind: &parsed.command.kind,
                values: &parsed.command.values,
                key: parsed.key.as_str(),
                actor: actor.clone(),
            })
            .await?;
        match executed {
            Some(value) => bounded_owner_result(&parsed.command.kind, value),
            None => Err(execute_unavailable()),
        }
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

async fn company_write(State(state): State<Arc<AppState>>, Path(company): Path<String>, request: Request) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let host = unique_header(&headers, "host")?
            .filter(|value| !value.is_empty())
            .map(|value| value.split(':').next().unwrap_or_default().to_owned())
            .ok_or_else(missing)?;
        let actor =
            resolve_actor(state.actor.as_ref(), &host, &company, &headers).await?;
        let parsed = parse(request).await?;
        let backend = state
            .company_backends
            .get(&company)
            .or(state.default_company.as_ref())
            .ok_or_else(missing)?
            .clone();
        require_company_header(&actor, &parsed.headers)?;
        if company != actor.company_id || parsed.command.company != actor.company_id {
            return Err(scope_mismatch());
        }
        let executed = backend
            .execute_plan(PosOwnerWriteRequest {
                host: &host,
                holding_slug: &company,
                company: &actor.company_id,
                headers: &parsed.headers,
                kind: &parsed.command.kind,
                values: &parsed.command.values,
                key: parsed.key.as_str(),
                actor: actor.clone(),
            })
            .await?;
        match executed {
            Some(value) => bounded_owner_result(&parsed.command.kind, value),
            None => Err(execute_unavailable()),
        }
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

pub fn pos_owner_write_router(targets: Vec<PosOwnerWriteTarget>) -> Result<Router, BusinessError> {
    pos_owner_write_router_with_actor(targets, deny_actor())
}

pub fn pos_owner_write_router_with_actor(
    targets: Vec<PosOwnerWriteTarget>,
    actor: Arc<dyn PosActorContextPort>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        let host = target.host.split(':').next().unwrap_or_default().to_owned();
        if host.is_empty()
            || target.holding_slug.is_empty()
            || target.holding_slug.chars().count() > 128
            || !target.holding_slug.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
            })
            || !valid_origin(&target.origin)
            || configured
                .insert((host, target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "POS_OWNER_WRITE_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pos/owner-write",
            post(write),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            actor,
            company_backends: BTreeMap::new(),
            default_company: None,
        })))
}

pub fn pos_owner_write_company_router(
    pairs: Vec<(String, Arc<dyn PosOwnerWriteBackend>)>,
) -> Result<Router, BusinessError> {
    pos_owner_write_company_router_with_default(pairs, None)
}

pub fn pos_owner_write_company_router_with_actor(
    pairs: Vec<(String, Arc<dyn PosOwnerWriteBackend>)>,
    actor: Arc<dyn PosActorContextPort>,
) -> Result<Router, BusinessError> {
    pos_owner_write_company_router_with_default_and_actor(pairs, None, actor)
}

pub fn pos_owner_write_company_router_with_default(
    pairs: Vec<(String, Arc<dyn PosOwnerWriteBackend>)>,
    default_company: Option<Arc<dyn PosOwnerWriteBackend>>,
) -> Result<Router, BusinessError> {
    pos_owner_write_company_router_with_default_and_actor(pairs, default_company, deny_actor())
}

pub fn pos_owner_write_company_router_with_default_and_actor(
    pairs: Vec<(String, Arc<dyn PosOwnerWriteBackend>)>,
    default_company: Option<Arc<dyn PosOwnerWriteBackend>>,
    actor: Arc<dyn PosActorContextPort>,
) -> Result<Router, BusinessError> {
    let mut company_backends = BTreeMap::new();
    for (company, backend) in pairs {
        if company.is_empty()
            || company.chars().count() > 200
            || company_backends.insert(company, backend).is_some()
        {
            return Err(BusinessError::invalid(
                "POS_OWNER_WRITE_CONFIG_INVALID",
                "Use exact distinct registered Company targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/pos/owner-write",
            post(company_write),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            actor,
            company_backends,
            default_company,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(kind: &str, values: &str) -> Vec<u8> {
        format!(r#"{{"company":"acme-co","kind":"{kind}","values":{values}}}"#).into_bytes()
    }

    #[test]
    fn arity_zero_kinds_accept_empty_values() {
        let command =
            decode(&body("pos_lock_package_obligation_sources", "[]")).unwrap();
        assert!(command.values.is_empty());
        assert_eq!(command.kind, "pos_lock_package_obligation_sources");
        assert!(decode(&body("pos_lock_product_image_read", "[]")).is_ok());
    }

    #[test]
    fn arity_zero_kind_rejects_values() {
        let error = decode(&body("pos_lock_package_obligation_sources", r#"["x"]"#))
            .unwrap_err();
        assert_eq!(error.code, "POS_OWNER_WRITE_INVALID");
    }

    #[test]
    fn arity_positive_kind_rejects_empty_and_wrong_counts() {
        // pos_read_product_image carries exactly two binds (id, company).
        for values in ["[]", r#"["a"]"#, r#"["a","b","c"]"#] {
            let error = decode(&body("pos_read_product_image", values)).unwrap_err();
            assert_eq!(error.code, "POS_OWNER_WRITE_INVALID", "values={values}");
        }
        assert!(decode(&body("pos_read_product_image", r#"["a","b"]"#)).is_ok());
    }

    #[test]
    fn company_bound_counts_unicode_scalars() {
        let company = "é".repeat(200);
        let body = format!(
            r#"{{"company":"{company}","kind":"pos_read_product_image","values":["a","b"]}}"#
        )
        .into_bytes();
        assert!(decode(&body).is_ok());
        let company = "é".repeat(201);
        let body = format!(
            r#"{{"company":"{company}","kind":"pos_read_product_image","values":["a","b"]}}"#
        )
        .into_bytes();
        assert_eq!(decode(&body).unwrap_err().code, "POS_OWNER_WRITE_INVALID");
    }

    #[test]
    fn origin_port_bound_counts_unicode_scalars() {
        assert!(valid_origin("https://acme.example.test:8443"));
        assert!(!valid_origin("https://acme.example.test:é1234"));
        assert!(!valid_origin("https://acme.example.test:123456"));
    }

    #[test]
    fn planned_kind_accepts_only_the_plan_shape() {
        let plan = serde_json::json!({"sql": "UPDATE pos_registers SET name=? WHERE id=?", "values": ["Retail", "register-1"]});
        assert!(bounded_owner_result("core_writeposregisters3_251", plan.clone()).is_ok());
        let error = bounded_owner_result("core_writeposregisters3_251", serde_json::json!({"rows": []}))
            .unwrap_err();
        assert_eq!(error.code, "POS_OWNER_WRITE_EXECUTE_UNAVAILABLE");
        let error = bounded_owner_result(
            "core_writeposregisters3_251",
            serde_json::json!({"affected": 1}),
        )
        .unwrap_err();
        assert_eq!(error.code, "POS_OWNER_WRITE_EXECUTE_UNAVAILABLE");
    }

    #[test]
    fn execute_kind_accepts_only_the_executed_shape() {
        let kind = "attach_stagebackfillspecializedattachmentseffect13_5";
        assert!(bounded_owner_result(kind, serde_json::json!({"affected": 1})).is_ok());
        assert!(bounded_owner_result(kind, serde_json::json!({"rows": []})).is_ok());
        let plan = serde_json::json!({"sql": "UPDATE pos_product_images SET attachment_set_id=? WHERE id=?", "values": ["set-1", "image-1"]});
        let error = bounded_owner_result(kind, plan).unwrap_err();
        assert_eq!(error.code, "POS_OWNER_WRITE_EXECUTE_UNAVAILABLE");
    }

    #[test]
    fn unknown_kind_fails_closed() {
        assert_eq!(
            decode(&body("not_a_pos_owner_write_kind", "[]")).unwrap_err().code,
            "POS_OWNER_WRITE_INVALID"
        );
        assert!(decode(&body("not_a_pos_owner_write_kind", r#"["a"]"#)).is_err());
    }
}
