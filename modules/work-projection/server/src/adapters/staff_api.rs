//! Native staff/approvals API dispatch (r9 staff-approvals slice).
//!
//! Owner-local mirror of the TS `createStaffApiService`
//! (`modules/work-projection/server/src/application/staff-api.ts`) for the
//! `staff` and `approvals` resources behind
//! `GET|POST /api/v1/holdings/{holdingSlug}/staff/{...path}` and
//! `.../approvals/{...path}`. The `projects`/`staff-tasks` resources of the
//! same TS handler stay with their owners and fail closed here with the TS
//! `404 NOT_FOUND` wording.
//!
//! No SQL lives here: notifications (Collaboration), people/settings
//! (Operations), the approval queue and beta lookup (Workflow) and the
//! reroute write (Workflow) stay on their owners and are supplied by
//! composition through [`StaffApiPorts`]; verified work authority
//! (`requireWorkContext`) is supplied through [`StaffApiAuthority`]. This
//! module never mints authority, never opens a Holding transaction and
//! never falls back to TypeScript. The staff-settings POST branches and
//! the task-approval reroute already served natively by Operations in the
//! retained Next route keep that precedence until the lead deletes the
//! route; this slice owns the retained-handler dispatch underneath them.

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

// ---------------------------------------------------------------------------
// domain
// ---------------------------------------------------------------------------

/// The two resources this slice owns; the TS handler's other resources
/// (`projects`, `staff-tasks`) are not routed here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StaffApiResource {
    Staff,
    Approvals,
}

/// Verified work actor facts the dispatch reads (TS `WorkContext` subset:
/// `companyId`, `beta`). Composition resolves the full context; identity
/// beyond these fields crosses the ports opaquely through this struct.
#[derive(Clone, Debug, PartialEq)]
pub struct StaffApiActor {
    pub company_id: String,
    pub user_id: String,
    pub beta: bool,
}

/// Parsed `POST approvals/{id}/reroute` body (TS zod object; unknown keys
/// are stripped, `reason` is trimmed before the length checks).
#[derive(Clone, Debug, PartialEq)]
pub struct RerouteInput {
    pub expected_version: i64,
    pub instance_version: i64,
    pub approver_user_id: String,
    pub reason: String,
}

pub fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Use valid JSON.")
}

pub fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

pub fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

/// TS: `404 NOT_FOUND "Staff resource not found."` (GET fall-through).
pub fn resource_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Staff resource not found.",
    )
}

/// TS: `404 NOT_FOUND "Staff action not found."` (POST fall-through).
pub fn action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Staff action not found.",
    )
}

/// TS beta guard: `404 NOT_FOUND "Approval not found."`.
pub fn approval_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Approval not found.")
}

fn positive_int(body: &Value, field: &str, message: &'static str) -> Result<i64, BusinessError> {
    body.get(field)
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(|| validation(message))
}

/// Mirror of the TS reroute zod object: `expectedVersion`/`instanceVersion`
/// positive ints, `approverUserId` non-empty, `reason` trimmed to
/// 3..=2000 chars. Unknown keys are stripped exactly as zod strips them.
pub fn parse_reroute(body: &Value) -> Result<RerouteInput, BusinessError> {
    if body.as_object().is_none() {
        return Err(validation("Reroute input must be an object."));
    }
    let expected_version = positive_int(
        body,
        "expectedVersion",
        "expectedVersion must be a positive integer.",
    )?;
    let instance_version = positive_int(
        body,
        "instanceVersion",
        "instanceVersion must be a positive integer.",
    )?;
    let approver_user_id = body
        .get("approverUserId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| validation("approverUserId must be a non-empty string."))?
        .to_owned();
    let reason_raw = body
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(|| validation("reason must be a string."))?;
    let reason = reason_raw.trim().to_owned();
    let length = reason.chars().count();
    if !(3..=2000).contains(&length) {
        return Err(validation("reason must be between 3 and 2000 characters."));
    }
    Ok(RerouteInput {
        expected_version,
        instance_version,
        approver_user_id,
        reason,
    })
}

// ---------------------------------------------------------------------------
// application (no SQL, no authority minting)
// ---------------------------------------------------------------------------

pub type StaffApiFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition-supplied work authority (`requireWorkContext` equivalent).
pub trait StaffApiAuthority: Send + Sync {
    fn actor<'a>(
        &'a self,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> StaffApiFuture<'a, StaffApiActor>;
}

/// Owner read/write ports. Each method executes on its owning service over
/// the Holding connection composition binds; nothing executes here.
pub trait StaffApiPorts: Send + Sync {
    /// Collaboration `listStaffNotifications(actor)`.
    fn list_notifications<'a>(&'a self, actor: &'a StaffApiActor) -> StaffApiFuture<'a, Value>;
    /// Operations `activeStaff(companyId, userId)` gate before people.
    /// The TS result is discarded; any failure propagates.
    fn active_staff<'a>(&'a self, actor: &'a StaffApiActor) -> StaffApiFuture<'a, Value>;
    /// Operations `staffPeople(companyId, {departmentId, levelId})`.
    fn staff_people<'a>(
        &'a self,
        actor: &'a StaffApiActor,
        department_id: Option<&'a str>,
        level_id: Option<&'a str>,
    ) -> StaffApiFuture<'a, Value>;
    /// Operations `staffSettings(actor)`.
    fn staff_settings<'a>(&'a self, actor: &'a StaffApiActor) -> StaffApiFuture<'a, Value>;
    /// Operations `companyAuthority(actor)`.
    fn company_authority<'a>(&'a self, actor: &'a StaffApiActor) -> StaffApiFuture<'a, bool>;
    /// Workflow `approvalQueue(companyId, beta ? 1 : 0)` results array.
    fn approval_queue<'a>(
        &'a self,
        actor: &'a StaffApiActor,
        beta_flag: i64,
    ) -> StaffApiFuture<'a, Vec<Value>>;
    /// Workflow `betaApproval(instanceId, companyId)`; `None` is the TS
    /// null that trips the beta 404 guard.
    fn beta_approval<'a>(
        &'a self,
        actor: &'a StaffApiActor,
        instance_id: &'a str,
    ) -> StaffApiFuture<'a, Option<Value>>;
    /// Collaboration `markStaffNotificationRead(actor, id, key, now)`.
    fn mark_notification_read<'a>(
        &'a self,
        actor: &'a StaffApiActor,
        id: &'a str,
        key: &'a str,
        now_ms: i64,
    ) -> StaffApiFuture<'a, ()>;
    /// Workflow `rerouteApproval(actor, id, input, key)`.
    fn reroute_approval<'a>(
        &'a self,
        actor: &'a StaffApiActor,
        instance_id: &'a str,
        input: &'a RerouteInput,
        key: &'a str,
    ) -> StaffApiFuture<'a, Value>;
}

/// GET dispatch, mirroring the TS chain order exactly: notifications,
/// people (active-staff gate first), settings, then the approvals queue
/// behind `companyAuthority`; everything else is the TS resource 404.
pub async fn execute_get<P: StaffApiPorts + ?Sized>(
    ports: &P,
    actor: &StaffApiActor,
    resource: StaffApiResource,
    path: &[String],
    department_id: Option<&str>,
    level_id: Option<&str>,
) -> Result<Value, BusinessError> {
    match (resource, path.first().map(String::as_str)) {
        (StaffApiResource::Staff, Some("notifications")) => ports.list_notifications(actor).await,
        (StaffApiResource::Staff, Some("people")) => {
            ports.active_staff(actor).await?;
            ports.staff_people(actor, department_id, level_id).await
        }
        (StaffApiResource::Staff, Some("settings")) => ports.staff_settings(actor).await,
        (StaffApiResource::Approvals, _) => {
            if ports.company_authority(actor).await? {
                let rows = ports
                    .approval_queue(actor, if actor.beta { 1 } else { 0 })
                    .await?;
                Ok(Value::Array(rows))
            } else {
                Err(resource_not_found())
            }
        }
        _ => Err(resource_not_found()),
    }
}

/// POST dispatch. Origin, key and JSON gates run in the http layer in TS
/// order (origin, key, body); this function owns the action chain:
/// notification read, then approval reroute behind the beta guard.
pub async fn execute_post<P: StaffApiPorts + ?Sized>(
    ports: &P,
    actor: &StaffApiActor,
    now_ms: i64,
    resource: StaffApiResource,
    path: &[String],
    key: &str,
    body: &Value,
) -> Result<Value, BusinessError> {
    if resource == StaffApiResource::Staff
        && path.first().map(String::as_str) == Some("notifications")
        && path.get(2).map(String::as_str) == Some("read")
    {
        let id = path[1].clone();
        ports
            .mark_notification_read(actor, &id, key, now_ms)
            .await?;
        return Ok(serde_json::json!({ "id": id }));
    }
    if resource == StaffApiResource::Approvals && path.get(1).map(String::as_str) == Some("reroute")
    {
        let instance_id = path[0].clone();
        if actor.beta && ports.beta_approval(actor, &instance_id).await?.is_none() {
            return Err(approval_not_found());
        }
        let input = parse_reroute(body)?;
        return ports
            .reroute_approval(actor, &instance_id, &input, key)
            .await;
    }
    Err(action_not_found())
}

// ---------------------------------------------------------------------------
// http ingress
// ---------------------------------------------------------------------------

/// Request body cap for the POST gates. The retained TS handler read the
/// body unbounded; the native slices cap ingress (overtime precedent) and
/// an unparsable or oversized body fails as `INVALID_JSON`.
pub const STAFF_API_MAX_BODY: usize = 64 * 1024;

#[derive(Clone)]
pub struct StaffApiTarget {
    pub host: String,
    pub holding_slug: String,
    /// Expected public origin (`requestPublicOrigin` equivalent). POST
    /// fails closed when an `Origin` header differs.
    pub origin: String,
    pub authority: Arc<dyn StaffApiAuthority>,
    pub ports: Arc<dyn StaffApiPorts>,
    /// `Date.now` equivalent for the notification-read stamp.
    pub now_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
}

struct AppState {
    targets: BTreeMap<(String, String), StaffApiTarget>,
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_origin(origin: &str) -> bool {
    origin.starts_with("https://")
        && origin.len() > 8
        && !origin.ends_with('/')
        && !origin[8..].contains('/')
        && !origin.contains('@')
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

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn ok(data: Value) -> Response {
    let mut response = (StatusCode::OK, Json(serde_json::json!({"data": data}))).into_response();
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

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| validation("Invalid header."))?;
    if values.next().is_some() {
        return Err(validation("Duplicate header."));
    }
    Ok(first)
}

fn target_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a StaffApiTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)
}

fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    // Mirrors `URLSearchParams.get`: first occurrence wins, `%`-decoding
    // is left to the port value (slugs/ids are URL-safe here).
    query?
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| *name == key)
        .map(|(_, value)| value.to_owned())
}

fn split_path(rest: &str) -> Vec<String> {
    if rest.is_empty() {
        Vec::new()
    } else {
        rest.split('/').map(str::to_owned).collect()
    }
}

async fn handle(
    state: &AppState,
    slug: &str,
    resource: StaffApiResource,
    rest: &str,
    request: Request,
) -> Result<Value, BusinessError> {
    let headers = request.headers().clone();
    let target = target_for(state, &headers, slug)?;
    let path = split_path(rest);
    let actor = target.authority.actor(slug, &headers).await?;
    if request.method().as_str() == "GET" {
        let query = request.uri().query().map(str::to_owned);
        let department_id = query_param(query.as_deref(), "departmentId");
        let level_id = query_param(query.as_deref(), "levelId");
        return execute_get(
            target.ports.as_ref(),
            &actor,
            resource,
            &path,
            department_id.as_deref(),
            level_id.as_deref(),
        )
        .await;
    }
    // TS order after authority: Origin, then key, then JSON body.
    if let Some(origin) = unique_header(&headers, header::ORIGIN)? {
        if origin != target.origin {
            return Err(origin_forbidden());
        }
    }
    let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
        .filter(|value| !value.is_empty())
        .ok_or_else(command_key_required)?;
    let bytes = to_bytes(request.into_body(), STAFF_API_MAX_BODY)
        .await
        .map_err(|_| invalid_json())?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| invalid_json())?;
    execute_post(
        target.ports.as_ref(),
        &actor,
        (target.now_ms)(),
        resource,
        &path,
        &key,
        &body,
    )
    .await
}

async fn staff_exact(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    respond(handle(&state, &slug, StaffApiResource::Staff, "", request).await)
}

async fn staff_wild(
    State(state): State<Arc<AppState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    respond(handle(&state, &slug, StaffApiResource::Staff, &rest, request).await)
}

async fn approvals_exact(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    respond(handle(&state, &slug, StaffApiResource::Approvals, "", request).await)
}

async fn approvals_wild(
    State(state): State<Arc<AppState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    respond(handle(&state, &slug, StaffApiResource::Approvals, &rest, request).await)
}

fn respond(result: Result<Value, BusinessError>) -> Response {
    match result {
        Ok(data) => ok(data),
        Err(error) => error_response(error),
    }
}

/// Build the native router over composition-supplied ports. One exact
/// `(host, holding_slug)` target each; the optional catch-all mirrors the
/// retained `[[...path]]` routes (bare resource root included).
pub fn staff_api_router(targets: Vec<StaffApiTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(validation("Use exact distinct registered Holding targets."));
        }
    }
    if configured.is_empty() {
        return Err(validation("Use exact distinct registered Holding targets."));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/staff",
            get(staff_exact).post(staff_exact),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/staff/{*path}",
            get(staff_wild).post(staff_wild),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/approvals",
            get(approvals_exact).post(approvals_exact),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/approvals/{*path}",
            get(approvals_wild).post(approvals_wild),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        company_authority: bool,
        beta_approval: Option<Value>,
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl Fake {
        fn record(&self, call: &str) {
            self.calls.lock().unwrap().push(call.to_owned());
        }
    }

    impl StaffApiPorts for Fake {
        fn list_notifications<'a>(&'a self, _: &'a StaffApiActor) -> StaffApiFuture<'a, Value> {
            self.record("notifications");
            Box::pin(async move { Ok(serde_json::json!([{"id":"n1"}])) })
        }
        fn active_staff<'a>(&'a self, _: &'a StaffApiActor) -> StaffApiFuture<'a, Value> {
            self.record("active");
            Box::pin(async move { Ok(serde_json::json!(true)) })
        }
        fn staff_people<'a>(
            &'a self,
            _: &'a StaffApiActor,
            department_id: Option<&'a str>,
            level_id: Option<&'a str>,
        ) -> StaffApiFuture<'a, Value> {
            self.record(&format!("people:{department_id:?}:{level_id:?}"));
            Box::pin(async move { Ok(serde_json::json!([{"id":"p1"}])) })
        }
        fn staff_settings<'a>(&'a self, _: &'a StaffApiActor) -> StaffApiFuture<'a, Value> {
            self.record("settings");
            Box::pin(async move { Ok(serde_json::json!({"canManage":true})) })
        }
        fn company_authority<'a>(&'a self, _: &'a StaffApiActor) -> StaffApiFuture<'a, bool> {
            let value = self.company_authority;
            Box::pin(async move { Ok(value) })
        }
        fn approval_queue<'a>(
            &'a self,
            _: &'a StaffApiActor,
            beta_flag: i64,
        ) -> StaffApiFuture<'a, Vec<Value>> {
            self.record(&format!("queue:{beta_flag}"));
            Box::pin(async move { Ok(vec![serde_json::json!({"id":"a1"})]) })
        }
        fn beta_approval<'a>(
            &'a self,
            _: &'a StaffApiActor,
            instance_id: &'a str,
        ) -> StaffApiFuture<'a, Option<Value>> {
            self.record(&format!("beta:{instance_id}"));
            let value = self.beta_approval.clone();
            Box::pin(async move { Ok(value) })
        }
        fn mark_notification_read<'a>(
            &'a self,
            _: &'a StaffApiActor,
            id: &'a str,
            key: &'a str,
            now_ms: i64,
        ) -> StaffApiFuture<'a, ()> {
            self.record(&format!("read:{id}:{key}:{now_ms}"));
            Box::pin(async move { Ok(()) })
        }
        fn reroute_approval<'a>(
            &'a self,
            _: &'a StaffApiActor,
            instance_id: &'a str,
            input: &'a RerouteInput,
            key: &'a str,
        ) -> StaffApiFuture<'a, Value> {
            self.record(&format!("reroute:{instance_id}:{key}:{}", input.reason));
            Box::pin(async move { Ok(serde_json::json!({"id": instance_id})) })
        }
    }

    fn actor(beta: bool) -> StaffApiActor {
        StaffApiActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
            beta,
        }
    }

    fn path(segments: &[&str]) -> Vec<String> {
        segments.iter().map(|s| (*s).to_owned()).collect()
    }

    #[tokio::test]
    async fn get_dispatch_matches_ts_chain() {
        let fake = Fake::default();
        let who = actor(false);
        let data = execute_get(
            &fake,
            &who,
            StaffApiResource::Staff,
            &path(&["people"]),
            Some("d1"),
            None,
        )
        .await
        .unwrap();
        assert_eq!(data, serde_json::json!([{"id":"p1"}]));
        assert_eq!(
            fake.calls.lock().unwrap().clone(),
            vec!["active".to_owned(), "people:Some(\"d1\"):None".to_owned()]
        );
        let err = execute_get(
            &fake,
            &who,
            StaffApiResource::Staff,
            &path(&["unknown"]),
            None,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "NOT_FOUND");
        assert_eq!(err.message, "Staff resource not found.");
    }

    #[tokio::test]
    async fn approvals_get_requires_company_authority() {
        let fake = Fake {
            company_authority: false,
            ..Default::default()
        };
        let err = execute_get(
            &fake,
            &actor(false),
            StaffApiResource::Approvals,
            &[],
            None,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "NOT_FOUND");
        let fake = Fake {
            company_authority: true,
            ..Default::default()
        };
        let data = execute_get(
            &fake,
            &actor(true),
            StaffApiResource::Approvals,
            &[],
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(data, serde_json::json!([{"id":"a1"}]));
        assert!(fake.calls.lock().unwrap().iter().any(|c| c == "queue:1"));
    }

    #[tokio::test]
    async fn post_notification_read_and_reroute_beta_guard() {
        let fake = Fake::default();
        let data = execute_post(
            &fake,
            &actor(false),
            42,
            StaffApiResource::Staff,
            &path(&["notifications", "n9", "read"]),
            "k1",
            &serde_json::json!({}),
        )
        .await
        .unwrap();
        assert_eq!(data, serde_json::json!({"id":"n9"}));
        assert!(
            fake.calls
                .lock()
                .unwrap()
                .iter()
                .any(|c| c == "read:n9:k1:42")
        );

        let body = serde_json::json!({"expectedVersion":1,"instanceVersion":2,"approverUserId":"u2","reason":"  needs cover  ","extra":true});
        let fake = Fake {
            beta_approval: None,
            ..Default::default()
        };
        let err = execute_post(
            &fake,
            &actor(true),
            42,
            StaffApiResource::Approvals,
            &path(&["inst1", "reroute"]),
            "k1",
            &body,
        )
        .await
        .unwrap_err();
        assert_eq!(err.message, "Approval not found.");
        let fake = Fake {
            beta_approval: Some(serde_json::json!({"id":"x"})),
            ..Default::default()
        };
        let data = execute_post(
            &fake,
            &actor(true),
            42,
            StaffApiResource::Approvals,
            &path(&["inst1", "reroute"]),
            "k1",
            &body,
        )
        .await
        .unwrap();
        assert_eq!(data, serde_json::json!({"id":"inst1"}));
        assert!(
            fake.calls
                .lock()
                .unwrap()
                .iter()
                .any(|c| c == "reroute:inst1:k1:needs cover")
        );
    }

    #[test]
    fn reroute_schema_mirrors_ts_zod() {
        let good = serde_json::json!({"expectedVersion":1,"instanceVersion":2,"approverUserId":"u2","reason":"abc"});
        assert!(parse_reroute(&good).is_ok());
        let short = serde_json::json!({"expectedVersion":1,"instanceVersion":2,"approverUserId":"u2","reason":"  ab "});
        assert_eq!(parse_reroute(&short).unwrap_err().code, "VALIDATION_FAILED");
        let zero = serde_json::json!({"expectedVersion":0,"instanceVersion":2,"approverUserId":"u2","reason":"abc"});
        assert!(parse_reroute(&zero).is_err());
        assert!(parse_reroute(&serde_json::json!([])).is_err());
    }
}
