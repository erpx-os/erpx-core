//! Native HTTP ingress for the two post-to-task routes:
//! `GET /api/v1/holdings/{holdingSlug}/posts/{id}/task-source` and
//! `POST /api/v1/holdings/{holdingSlug}/posts/{id}/task`.
//!
//! Deletion-bound port of the retained TS `betaHandler("task-source")`
//! and `betaHandler("task")` handlers
//! (`products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/posts/
//! [id]/task-source/route.ts`, `.../task/route.ts`). The TS chain is
//! `betaBody` transport + `createBetaApiApplication.handle`
//! (`modules/manage-erpx/server/src/application/api.ts`):
//! task-source reads `sourceSnapshot` (collaboration `social-source`
//! application: readable post, linked check, dedup/sort comment ids,
//! count/cap guards, SHA-256 of the serialized sources); task runs
//! `readablePost`, the existing-origin shortcut (`postTask` ->
//! `getTask` -> `{id, state, existing: true}`), then
//! `taskSourceSchema` + `taskSchema` parses, then `saveTaskNative`
//! (operations-owned creation), with the `recoverPostTask` race reply.
//!
//! Transport mirrors TS exactly: GETs take every `commentId` value in
//! request order with no origin gate (`betaBody` runs only on
//! non-GET); the POST runs `betaBody` order first (origin-if-present,
//! 24000-byte cap with `413 INPUT_TOO_LARGE`, `422 INVALID_JSON`),
//! then the Idempotency-Key rule (`422 COMMAND_KEY_REQUIRED`), then
//! the backend. Success answers `{data}` through
//! `canonicalDestinationLinks` with `private, no-store`, like the TS
//! wrapper. Session/actor facts stay behind the gateway context
//! headers ([`post_task_actor`]); staff-task creation stays behind
//! the composition-bound [`PostTaskCreator`] (operations owns
//! `saveTask`), failing closed `503 BETA_TASK_CREATOR_UNAVAILABLE`
//! while unbound. [`BetaPostTaskCreator`] prepares that binding
//! owner-side: one landed `BetaTaskCreator` (the `beta_pg` port,
//! public as `collaboration.beta_http`) can back both backends, with
//! the parsed task/source re-serialized by
//! `domain::native_r3_post_task::task_creator_input`. SQL comes from the retired owner registry
//! (`plan_values_statement`, the `social_source_*` /
//! `social_home_task_origins_by_posts` kinds TS renders through
//! `nativeOwnerRead*`) plus the owner-local `staff_tasks` fact read.
//! Purchase-scope enforcement (`workSocialReadScope` enforced modes)
//! fails closed `503` exactly as the beta owner backend does today.
use crate::adapters::beta_http::BetaActor;
use crate::adapters::beta_pg::BetaTaskCreator;
use crate::adapters::collaboration_work_http::canonical_destination_links;
use crate::adapters::http_ingress::{
    bounded, error_response, request_invalid, unique_header, valid_origin,
};
use crate::adapters::notification_statement::{NotificationStatementInput, plan_values_statement};
use crate::domain::beta_reads::{
    MAX_BODY, ReadScope, ScopeModes, assemble_snapshot, command_key_required,
    existing_task_response, normalize_comment_ids, parse_task_source_query, read_scope,
    resolve_scope_mode, serialize_sources, valid_command_key,
};
use crate::domain::native_r3_post_task::{
    PostTaskInput, PostTaskSource, parse_post_task_input, parse_post_task_source,
    task_creator_input,
};
use crate::domain::social::post_not_found;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::Column as _;
use sqlx::Row as _;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const SHA256_SQL: &str = "SELECT encode(sha256(convert_to($1,'UTF8')),'hex')";

pub type PostTaskFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Gateway-injected actor facts for one registered Holding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostTaskActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Resolve the gateway-injected actor (TS `requireWorkContext`
/// equivalent at this boundary): Company and user are required and
/// single-valued; assignment/branch/department stay optional.
pub fn post_task_actor(headers: &HeaderMap) -> Result<PostTaskActor, BusinessError> {
    let company_id = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| !value.is_empty())
        .ok_or_else(request_invalid)?
        .to_owned();
    let user_id = unique_header(headers, CONTEXT_USER)?
        .filter(|value| !value.is_empty())
        .ok_or_else(request_invalid)?
        .to_owned();
    Ok(PostTaskActor {
        company_id,
        user_id,
        assignment_id: unique_header(headers, CONTEXT_ASSIGNMENT)?.map(str::to_owned),
        branch_id: unique_header(headers, CONTEXT_BRANCH)?.map(str::to_owned),
        department_id: unique_header(headers, CONTEXT_DEPARTMENT)?.map(str::to_owned),
    })
}

pub struct PostTaskSourceRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub post_id: &'a str,
    pub comment_ids: Vec<String>,
}

pub struct PostTaskCreateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub post_id: &'a str,
    pub key: &'a str,
    pub input: Value,
}

/// The landed beta actor carries the same five gateway facts.
impl From<&PostTaskActor> for BetaActor {
    fn from(actor: &PostTaskActor) -> Self {
        Self {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
        }
    }
}

/// Operations-owned staff-task creation from a reviewed post
/// (TS `saveTaskNative`); composition supplies it. This crate never
/// writes staff tasks.
pub trait PostTaskCreator: Send + Sync {
    fn create_task<'a>(
        &'a self,
        actor: &'a PostTaskActor,
        post_id: &'a str,
        key: &'a str,
        task: &'a PostTaskInput,
        source: &'a PostTaskSource,
        now: i64,
    ) -> PostTaskFuture<'a, Value>;
}

/// Owner-side binding preparation: adapts the landed
/// [`BetaTaskCreator`] to [`PostTaskCreator`] so composition binds
/// one operations creator to both `PgBetaBackend` and
/// [`PgPostTaskBackend`] instead of writing the actor/body
/// conversion in the composition root. The inner creator receives
/// the same actor facts, key and `now`, and the parsed body from
/// [`task_creator_input`] in place of the raw HTTP `input` the beta
/// backend forwards (parsing here already matched the TS order).
pub struct BetaPostTaskCreator {
    inner: Arc<dyn BetaTaskCreator>,
}

impl BetaPostTaskCreator {
    pub fn new(inner: Arc<dyn BetaTaskCreator>) -> Self {
        Self { inner }
    }
}

impl PostTaskCreator for BetaPostTaskCreator {
    fn create_task<'a>(
        &'a self,
        actor: &'a PostTaskActor,
        post_id: &'a str,
        key: &'a str,
        task: &'a PostTaskInput,
        source: &'a PostTaskSource,
        now: i64,
    ) -> PostTaskFuture<'a, Value> {
        Box::pin(async move {
            let beta_actor = BetaActor::from(actor);
            self.inner
                .create_task(
                    &beta_actor,
                    post_id,
                    key,
                    task_creator_input(task, source),
                    now,
                )
                .await
        })
    }
}

/// Composition-owned session/scope adapter for the two routes.
pub trait PostTaskBackend: Send + Sync {
    fn task_source<'a>(&'a self, request: PostTaskSourceRequest<'a>) -> PostTaskFuture<'a, Value>;
    fn task<'a>(&'a self, request: PostTaskCreateRequest<'a>) -> PostTaskFuture<'a, Value>;
}

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn reads_unavailable() -> BusinessError {
    unavailable(
        "POST_TASK_READS_UNAVAILABLE",
        "The native post task read is unavailable.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "POST_TASK_READ_INVALID",
        "Review the post task read request.",
    )
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Translate registry `?` placeholders to sqlx `$n` (owner precedents).
pub fn renumber(literal: &str) -> String {
    let mut next = 0usize;
    literal
        .chars()
        .map(|c| {
            if c == '?' {
                next += 1;
                format!("${next}")
            } else {
                c.to_string()
            }
        })
        .collect()
}

fn planned(
    kind: &str,
    values: Vec<Value>,
    scope: &ReadScope,
) -> Result<(String, Vec<Value>), BusinessError> {
    let input = NotificationStatementInput {
        company_id: String::new(),
        user_id: "post-task-read".into(),
        record_type: "post-task-read".into(),
        record_id: kind.into(),
        record_version: 1,
        message: "post-task-read".into(),
        now: 1,
        idempotency_key: "post-task-read".into(),
        cte_prefix: Some(scope.prefix.clone()),
        runtime_predicate: Some(scope.predicate.into()),
        values_json: Some(serde_json::to_string(&values).map_err(|_| reads_unavailable())?),
        ..Default::default()
    };
    match plan_values_statement(kind, &input) {
        Some(Ok(statement)) => Ok((renumber(&statement.sql), statement.values)),
        _ => Err(reads_unavailable()),
    }
}

fn row_value(row: &sqlx::postgres::PgRow) -> Value {
    let mut map = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value: Value = row
            .try_get::<Value, _>(name)
            .or_else(|_| row.try_get::<String, _>(name).map(Value::String))
            .or_else(|_| row.try_get::<i64, _>(name).map(|n| json!(n)))
            .or_else(|_| row.try_get::<bool, _>(name).map(Value::Bool))
            .unwrap_or(Value::Null);
        map.insert(name.to_owned(), value);
    }
    Value::Object(map)
}

/// Postgres owner implementation for the two routes. Task creation
/// delegates to the optional composition-bound [`PostTaskCreator`].
#[derive(Clone)]
pub struct PgPostTaskBackend {
    pool: DatabasePool,
    creator: Option<Arc<dyn PostTaskCreator>>,
    scope_modes: Option<ScopeModes>,
}

impl PgPostTaskBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            creator: None,
            scope_modes: None,
        }
    }

    pub fn with_creator(pool: DatabasePool, creator: Arc<dyn PostTaskCreator>) -> Self {
        Self {
            pool,
            creator: Some(creator),
            scope_modes: None,
        }
    }

    /// Bind the landed beta creator through [`BetaPostTaskCreator`].
    pub fn with_beta_creator(pool: DatabasePool, creator: Arc<dyn BetaTaskCreator>) -> Self {
        Self::with_creator(pool, Arc::new(BetaPostTaskCreator::new(creator)))
    }

    /// Attach a creator to a backend built by another constructor
    /// (the `PgBetaBackend::ai_port` builder precedent).
    pub fn creator(mut self, creator: Arc<dyn PostTaskCreator>) -> Self {
        self.creator = Some(creator);
        self
    }

    /// Pin the purchase-scope modes instead of resolving the
    /// `ERPX_*_PACKAGE_ENFORCEMENT` env modes per read (TS
    /// `socialOwnerModes`).
    pub fn scope_modes(mut self, modes: ScopeModes) -> Self {
        self.scope_modes = Some(modes);
        self
    }

    fn modes(&self) -> Result<ScopeModes, BusinessError> {
        if let Some(modes) = self.scope_modes {
            return Ok(modes);
        }
        let environment = std::env::var("ERPX_ENVIRONMENT").ok();
        let resolve = |key: &str| {
            resolve_scope_mode(std::env::var(key).ok().as_deref(), environment.as_deref())
        };
        Ok(ScopeModes {
            work: resolve("ERPX_APPS_PACKAGE_ENFORCEMENT")?,
            project: resolve("ERPX_PROJECTS_PACKAGE_ENFORCEMENT")?,
            pms: resolve("ERPX_PMS_PACKAGE_ENFORCEMENT")?,
        })
    }

    async fn planned_rows(
        &self,
        kind: &str,
        values: Vec<Value>,
    ) -> Result<Vec<Value>, BusinessError> {
        let scope = read_scope(self.modes()?)?;
        let (sql, values) = planned(kind, values, &scope)?;
        for value in &values {
            if let Value::Number(number) = value
                && ((number.is_u64() && number.as_i64().is_none())
                    || (number.as_i64().is_none()
                        && number.as_f64().is_none_or(|float| !float.is_finite())))
            {
                return Err(invalid());
            }
        }
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
        for value in &values {
            query = match value {
                Value::String(text) => query.bind(text.as_str()),
                Value::Number(number) => match number.as_i64() {
                    Some(int) => query.bind(int),
                    None => query.bind(number.as_f64().unwrap_or_default()),
                },
                Value::Bool(flag) => query.bind(*flag),
                _ => query.bind(Option::<String>::None),
            };
        }
        let rows = query
            .fetch_all(self.pool.raw())
            .await
            .map_err(|_| reads_unavailable())?;
        Ok(rows.iter().map(row_value).collect())
    }

    async fn planned_first(
        &self,
        kind: &str,
        values: Vec<Value>,
    ) -> Result<Option<Value>, BusinessError> {
        Ok(self.planned_rows(kind, values).await?.into_iter().next())
    }

    /// TS `readablePost`: published-post read, assignment variant when
    /// the actor carries an assignment (bind order preserved).
    async fn readable_post(
        &self,
        actor: &PostTaskActor,
        post_id: &str,
    ) -> Result<Value, BusinessError> {
        let now = now_ms();
        let (kind, values) = match &actor.assignment_id {
            Some(assignment) => (
                "social_source_published_post_with_assignment",
                vec![
                    json!(post_id),
                    json!(actor.company_id),
                    json!(actor.user_id),
                    json!(now),
                    json!(now),
                    json!(assignment),
                ],
            ),
            None => (
                "social_source_published_post",
                vec![
                    json!(post_id),
                    json!(actor.company_id),
                    json!(actor.user_id),
                    json!(now),
                    json!(now),
                ],
            ),
        };
        self.planned_first(kind, values)
            .await?
            .ok_or_else(post_not_found)
    }

    /// TS `sourceSnapshot` head order: the linked-module check
    /// precedes dedup/sort/limit, so a linked post answers
    /// `SOURCE_UNSUPPORTED` even when more than twenty comment ids
    /// were selected (delegated to [`assemble_snapshot`]).
    async fn source_snapshot(
        &self,
        actor: &PostTaskActor,
        post_id: &str,
        comment_ids: &[String],
    ) -> Result<Value, BusinessError> {
        let post = self.readable_post(actor, post_id).await?;
        if post
            .get("linked_module")
            .is_some_and(|value| !value.is_null())
        {
            return assemble_snapshot(post, Vec::new(), &[], String::new());
        }
        let ids = normalize_comment_ids(comment_ids)?;
        let comments = if ids.is_empty() {
            Vec::new()
        } else {
            let ids_json = serde_json::to_string(&ids).map_err(|_| reads_unavailable())?;
            self.planned_rows(
                "social_source_selected_comments",
                vec![json!(post_id), json!(ids_json)],
            )
            .await?
        };
        if comments.len() != ids.len() {
            return assemble_snapshot(post, comments, &ids, String::new());
        }
        let serialized = serialize_sources(&post, &comments);
        if serialized.len() > 18_000 {
            return assemble_snapshot(post, comments, &ids, String::new());
        }
        let hash: String = sqlx::query_scalar(sqlx::AssertSqlSafe(SHA256_SQL))
            .bind(serialized.as_str())
            .fetch_one(self.pool.raw())
            .await
            .map_err(|_| reads_unavailable())?;
        assemble_snapshot(post, comments, &ids, hash)
    }

    /// TS repository `postTask`/`recoverPostTask`: the task id already
    /// bound to this post through its task origin.
    async fn task_origin(&self, post_id: &str) -> Result<Option<String>, BusinessError> {
        let ids = serde_json::to_string(&[post_id]).map_err(|_| reads_unavailable())?;
        let rows = self
            .planned_rows("social_home_task_origins_by_posts", vec![json!(ids)])
            .await?;
        Ok(rows
            .into_iter()
            .find(|row| row.get("post_id").and_then(Value::as_str) == Some(post_id))
            .and_then(|row| {
                row.get("task_id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            }))
    }

    /// TS `getTask` facts the route consumes (`id`, `state`), with the
    /// TS source-post readability recheck. Not replicated here: the
    /// operations visibility guard (`readGetTaskRow` participant
    /// checks) and purchase-access calls, which need operations
    /// fragments this crate's registry does not carry (see REPORT).
    /// Enforced purchase modes still fail closed earlier, at the
    /// `readable_post` planned read on both routes.
    async fn get_task(&self, actor: &PostTaskActor, task_id: &str) -> Result<Value, BusinessError> {
        let row = sqlx::query(
            "SELECT id,state,source_post_id FROM staff_tasks WHERE id=$1 AND company_id=$2",
        )
        .bind(task_id)
        .bind(actor.company_id.as_str())
        .fetch_optional(self.pool.raw())
        .await
        .map_err(|_| reads_unavailable())?;
        let Some(row) = row else {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "TASK_NOT_FOUND",
                "Task not found.",
            ));
        };
        let task = row_value(&row);
        if let Some(source_post_id) = task.get("source_post_id").and_then(Value::as_str) {
            self.readable_post(actor, source_post_id).await?;
        }
        Ok(task)
    }

    async fn existing_reply(
        &self,
        actor: &PostTaskActor,
        post_id: &str,
    ) -> Result<Option<Value>, BusinessError> {
        let Some(task_id) = self.task_origin(post_id).await? else {
            return Ok(None);
        };
        let task = self.get_task(actor, &task_id).await?;
        Ok(Some(existing_task_response(
            task.get("id").and_then(Value::as_str).unwrap_or_default(),
            task.get("state")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        )))
    }
}

impl PostTaskBackend for PgPostTaskBackend {
    fn task_source<'a>(&'a self, request: PostTaskSourceRequest<'a>) -> PostTaskFuture<'a, Value> {
        Box::pin(async move {
            let actor = post_task_actor(request.headers)?;
            self.source_snapshot(&actor, request.post_id, &request.comment_ids)
                .await
        })
    }

    fn task<'a>(&'a self, request: PostTaskCreateRequest<'a>) -> PostTaskFuture<'a, Value> {
        Box::pin(async move {
            let actor = post_task_actor(request.headers)?;
            // TS order: readablePost, existing-origin shortcut, then
            // source/task schema parses, then saveTask.
            self.readable_post(&actor, request.post_id).await?;
            if let Some(reply) = self.existing_reply(&actor, request.post_id).await? {
                return Ok(reply);
            }
            let source = parse_post_task_source(&request.input, request.post_id)?;
            let task = parse_post_task_input(&request.input)?;
            let Some(creator) = &self.creator else {
                return Err(unavailable(
                    "BETA_TASK_CREATOR_UNAVAILABLE",
                    "The native beta task creator is unavailable.",
                ));
            };
            match creator
                .create_task(
                    &actor,
                    request.post_id,
                    request.key,
                    &task,
                    &source,
                    now_ms(),
                )
                .await
            {
                Ok(created) => Ok(created),
                Err(error) => {
                    // TS recoverPostTask: a racing create may already exist.
                    if let Some(reply) = self.existing_reply(&actor, request.post_id).await? {
                        return Ok(reply);
                    }
                    Err(error)
                }
            }
        })
    }
}

#[derive(Clone)]
pub struct PostTaskHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn PostTaskBackend>,
}

pub struct PostTaskHttpState {
    targets: BTreeMap<(String, String), PostTaskHttpTarget>,
}

impl PostTaskHttpState {
    /// Validate exact distinct registered Holding targets.
    pub fn new(targets: Vec<PostTaskHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.host, &target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "POST_TASK_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn target<'a>(
    state: &'a PostTaskHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PostTaskHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// TS `betaBody` origin rule (POST only): absent is allowed, present
/// must match the registered Holding origin.
fn ensure_origin(target: &PostTaskHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(())
}

fn post_task_error(error: BusinessError) -> Response {
    // TS betaBody answers 413 INPUT_TOO_LARGE; no FailureKind maps to 413.
    if error.code == "INPUT_TOO_LARGE" {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({"error": {"code": error.code, "message": error.message}})),
        )
            .into_response();
    }
    error_response(error)
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |at: usize| (bytes[at] as char).to_digit(16);
                match (hex(index + 1), hex(index + 2)) {
                    (Some(hi), Some(lo)) => {
                        out.push(hi as u8 * 16 + lo as u8);
                        index += 3;
                    }
                    _ => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_pairs(request: &Request) -> Vec<(String, String)> {
    request
        .uri()
        .query()
        .unwrap_or("")
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            (percent_decode(key), percent_decode(value))
        })
        .collect()
}

pub fn native_r3_post_task_router(
    targets: Vec<PostTaskHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = PostTaskHttpState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/posts/{post_id}/task-source",
            get(read_task_source),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/posts/{post_id}/task",
            post(create_task),
        )
        .with_state(Arc::new(state)))
}

async fn read_task_source(
    State(state): State<Arc<PostTaskHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        // TS parity: GET never runs betaBody, so no origin gate here.
        let comment_ids = parse_task_source_query(&query_pairs(&request));
        let headers = request.headers().clone();
        target
            .backend
            .task_source(PostTaskSourceRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                post_id: &post_id,
                comment_ids,
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(canonical_destination_links(&data)),
        Err(error) => post_task_error(error),
    }
}

fn too_large() -> BusinessError {
    BusinessError::invalid("INPUT_TOO_LARGE", "Please shorten your request.")
}

async fn create_task(
    State(state): State<Arc<PostTaskHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        // TS order: betaBody (origin, size, JSON) before the key rule.
        ensure_origin(target, request.headers())?;
        if let Some(length) = unique_header(request.headers(), header::CONTENT_LENGTH)?
            && length.parse::<usize>().is_ok_and(|value| value > MAX_BODY)
        {
            return Err(too_large());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), MAX_BODY)
            .await
            .map_err(|_| too_large())?;
        let input: Value = serde_json::from_slice(&bytes)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Provide a JSON request."))?;
        let key = unique_header(&headers, KEY_HEADER)?
            .unwrap_or("")
            .to_owned();
        if !valid_command_key(&key) {
            return Err(command_key_required());
        }
        target
            .backend
            .task(PostTaskCreateRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                post_id: &post_id,
                key: &key,
                input,
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(canonical_destination_links(&data)),
        Err(error) => post_task_error(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_static(name),
                header::HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    #[test]
    fn actor_requires_single_company_and_user() {
        let map = headers(&[
            ("x-erpx-context-company", "co1"),
            ("x-erpx-context-user", "u1"),
            ("x-erpx-workspace-branch", "b1"),
        ]);
        let actor = post_task_actor(&map).unwrap();
        assert_eq!(actor.company_id, "co1");
        assert_eq!(actor.user_id, "u1");
        assert_eq!(actor.branch_id.as_deref(), Some("b1"));
        assert_eq!(actor.assignment_id, None);
        for map in [
            headers(&[("x-erpx-context-user", "u1")]),
            headers(&[
                ("x-erpx-context-company", ""),
                ("x-erpx-context-user", "u1"),
            ]),
        ] {
            let error = post_task_actor(&map).unwrap_err();
            assert_eq!(error.code, "COLLABORATION_REQUEST_INVALID");
        }
    }

    struct Capture {
        seen: Arc<Mutex<Vec<Value>>>,
    }

    impl BetaTaskCreator for Capture {
        fn create_task<'a>(
            &'a self,
            actor: &'a BetaActor,
            post_id: &'a str,
            key: &'a str,
            input: Value,
            now: i64,
        ) -> crate::adapters::beta_pg::BetaTaskCreatorFuture<'a, Value> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(json!({
                    "company": actor.company_id,
                    "user": actor.user_id,
                    "assignment": actor.assignment_id,
                    "post": post_id,
                    "key": key,
                    "now": now,
                    "input": input,
                }));
                Ok(json!({"id": "t1", "state": "ready"}))
            })
        }
    }

    #[tokio::test]
    async fn beta_creator_bridge_forwards_actor_and_parsed_body() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let creator = BetaPostTaskCreator::new(Arc::new(Capture { seen: seen.clone() }));
        let actor = PostTaskActor {
            company_id: "co1".into(),
            user_id: "u1".into(),
            assignment_id: Some("as1".into()),
            branch_id: None,
            department_id: Some("d1".into()),
        };
        let source = PostTaskSource {
            post_id: "p1".into(),
            source_version: 3,
            source_hash: "a".repeat(64),
            comment_ids: vec!["c2".into(), "c1".into()],
            ai_draft_id: None,
        };
        let task = PostTaskInput {
            title: "Follow up".into(),
            description: String::new(),
            assignee_user_id: "u9".into(),
            project_id: None,
            start_approvers: Vec::new(),
            completion_approvers: Vec::new(),
            due_at: None,
            expected_version: 1,
            reason: String::new(),
        };
        let created = creator
            .create_task(&actor, "p1", "task-key-0001", &task, &source, 42)
            .await
            .unwrap();
        assert_eq!(created, json!({"id": "t1", "state": "ready"}));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0]["company"], "co1");
        assert_eq!(seen[0]["assignment"], "as1");
        assert_eq!(seen[0]["now"], 42);
        assert_eq!(
            seen[0]["input"]["source"]["commentIds"],
            json!(["c2", "c1"])
        );
        assert_eq!(seen[0]["input"]["source"]["aiDraftId"], Value::Null);
        assert_eq!(seen[0]["input"]["task"]["projectId"], Value::Null);
    }

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl PostTaskBackend for Probe {
        fn task_source<'a>(
            &'a self,
            request: PostTaskSourceRequest<'a>,
        ) -> PostTaskFuture<'a, Value> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(format!(
                    "source:{}:{}",
                    request.post_id,
                    request.comment_ids.join(",")
                ));
                Ok(json!({"post": {"id": request.post_id}, "hash": "h"}))
            })
        }

        fn task<'a>(&'a self, request: PostTaskCreateRequest<'a>) -> PostTaskFuture<'a, Value> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock()
                    .unwrap()
                    .push(format!("task:{}:{}", request.post_id, request.key));
                Ok(json!({"id": "t1", "state": "ready"}))
            })
        }
    }

    fn target(backend: Arc<dyn PostTaskBackend>) -> PostTaskHttpTarget {
        PostTaskHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    #[test]
    fn router_rejects_duplicate_and_mismatched_targets() {
        let probe = || {
            Arc::new(Probe {
                seen: Arc::new(Mutex::new(Vec::new())),
            }) as Arc<dyn PostTaskBackend>
        };
        assert!(native_r3_post_task_router(vec![target(probe()), target(probe())]).is_err());
        let mut bad = target(probe());
        bad.origin = "http://acme.example.test".into();
        assert!(native_r3_post_task_router(vec![bad]).is_err());
        assert!(native_r3_post_task_router(vec![target(probe())]).is_ok());
    }

    async fn start(seen: Arc<Mutex<Vec<String>>>) -> std::net::SocketAddr {
        let router = native_r3_post_task_router(vec![target(Arc::new(Probe { seen }))]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, Value, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(Value::Null),
            text,
        )
    }

    fn post_task(body: &str, key: Option<&str>, origin: Option<&str>) -> String {
        let mut raw = format!(
            "POST /api/v1/holdings/acme/posts/p1/task HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        if let Some(origin) = origin {
            raw.push_str(&format!("Origin: {origin}\r\n"));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        raw
    }

    #[tokio::test]
    async fn routes_keep_beta_transport_order() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let addr = start(seen.clone()).await;
        // GET: every commentId in request order, and no origin gate
        // (betaBody runs only on non-GET in TS).
        let raw = "GET /api/v1/holdings/acme/posts/p1/task-source?commentId=c2&commentId=c1 HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nConnection: close\r\n\r\n";
        let (status, body, text) = http(addr, raw).await;
        assert_eq!(status, 200);
        assert_eq!(body, json!({"data": {"post": {"id": "p1"}, "hash": "h"}}));
        assert!(text.contains("private, no-store"), "{text}");

        // POST order: origin, size, JSON, then the key rule.
        let (status, body, _) = http(
            addr,
            &post_task("not-json", None, Some("https://evil.example.test")),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, body, _) = http(addr, &post_task("not-json", None, None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "INVALID_JSON");
        let (status, body, _) = http(addr, &post_task("{}", None, None)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
        let oversize = format!("{{\"a\":\"{}\"}}", "x".repeat(23_995));
        let (status, body, _) = http(addr, &post_task(&oversize, None, None)).await;
        assert_eq!(status, 413);
        assert_eq!(body["error"]["code"], "INPUT_TOO_LARGE");

        let (status, body, text) = http(
            addr,
            &post_task(
                "{}",
                Some("task-key-0001"),
                Some("https://acme.example.test"),
            ),
        )
        .await;
        assert_eq!(status, 200, "{text}");
        assert_eq!(body, json!({"data": {"id": "t1", "state": "ready"}}));
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "source:p1:c2,c1".to_owned(),
                "task:p1:task-key-0001".to_owned()
            ]
        );
    }
}
