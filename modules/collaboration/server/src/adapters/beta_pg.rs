//! Postgres owner reads for the beta `home`/`task`/`task-source` routes.
//!
//! SQL text comes from the retired owner registry
//! ([`crate::adapters::notification_statement::plan_values_statement`]):
//! the same `social_home_*` and `social_source_*` kinds the TS
//! `nativeOwnerReadAll` calls rendered, executed here with the
//! `workSocialReadScope` purchase scope resolved per read (pinned by
//! composition or from the `ERPX_*_PACKAGE_ENFORCEMENT` env modes, TS
//! `socialOwnerModes`): with no mode enforced that scope is the open
//! `TRUE` predicate TS returns, and any enforced mode fails closed
//! `503` instead of serving with it (the actor CTE and purchased
//! predicates need actor role facts the gateway does not send yet).
//! Bind order is the TS caller order in `social-home.ts`/`social-source.ts`.
//! Cross-owner facts stay exact to what this crate can prove from owner
//! tables: linked staff tasks/projects resolve id/title/version/state in
//! the actor Company, PMS sources by record existence, and task creation
//! delegates to a composition-supplied [`BetaTaskCreator`] (operations
//! owns `saveTask`). Without a creator, a non-existing task fails
//! `503 BETA_TASK_CREATOR_UNAVAILABLE` instead of inventing a task.
//! Gaps kept explicit: purchase presentation and handover receipts are
//! composition ports and are omitted (UI treats absent purchase as
//! allowed), post files and tracking state are not read here, and the AI
//! name falls back to `AI` when no company setting is read. `ai-drafts`
//! is orchestrated here (snapshot, draft identity, prior-draft replay,
//! roster readability probe) and delegates the reserve phase, provider
//! execution and finish/failure phases to a composition-supplied
//! [`BetaAiDraftPort`]; without one it keeps the fail-closed
//! `SOCIAL_AI_DRAFT_PORT_UNAVAILABLE` default.
use crate::adapters::beta_http::{
    BetaActor, BetaAiDraftRequest, BetaBackend, BetaFuture, BetaHomeRequest, BetaTaskRequest,
    BetaTaskSourceRequest,
};
use crate::adapters::http_ingress::{request_invalid, unique_header};
use crate::adapters::notification_statement::{NotificationStatementInput, plan_values_statement};
use crate::domain::beta_reads::{
    AiDraftKind, BetaHomeQuery, ReadScope, ScopeModes, assemble_post_view, assemble_snapshot,
    existing_task_response, normalize_comment_ids, read_scope, resolve_scope_mode,
    serialize_sources,
};
use crate::domain::social::post_not_found;
use crate::adapters::wave2_posts_collab::social_ai::{
    PriorAction, PriorCheck, PriorDraft, draft_id, draft_reply, month_key, parse_stored_result,
    prior_decision, read_prior_draft,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::Column as _;
use sqlx::Row as _;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

const SHA256_SQL: &str = "SELECT encode(sha256(convert_to($1,'UTF8')),'hex')";

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn reads_unavailable() -> BusinessError {
    unavailable(
        "BETA_READS_UNAVAILABLE",
        "The native beta read is unavailable.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "BETA_READ_INVALID",
        "Review the beta read request.",
    )
}

pub type BetaTaskCreatorFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Operations-owned staff-task creation (`saveTaskNative` in TS). The
/// composition supplies it; this crate never writes staff tasks.
pub trait BetaTaskCreator: Send + Sync {
    fn create_task<'a>(
        &'a self,
        actor: &'a BetaActor,
        post_id: &'a str,
        key: &'a str,
        input: Value,
        now: i64,
    ) -> BetaTaskCreatorFuture<'a, Value>;
}

/// One staff-directory candidate for the ai-draft roster probe (the
/// operations-owned `staffPeople` read, supplied by composition).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BetaAiStaffPerson {
    pub user_id: String,
    pub legal_name: String,
}

/// Per-actor ai-draft context composition supplies: the stored
/// actor-context expectation (`{assignmentId, role, authority}` JSON),
/// the configured-provider snapshot JSON (`None` on the unconfigured
/// env path), and the staff candidates probed for post readability.
#[derive(Clone, Debug)]
pub struct BetaAiDraftContext {
    pub expected_actor_json: String,
    pub provider_json: Option<String>,
    pub staff_people: Vec<BetaAiStaffPerson>,
}

/// Reserve + provider + finish execution for one fresh ai-draft. The
/// port owns the quota lock/guard, draft/usage reserve rows, provider
/// call, source/provider rechecks and finish/failure phases (the
/// cross-owner remainder of TS `createAiDraft`), answering
/// `reserve_failure()`/`provider_failure()` shapes from
/// `wave2_posts_collab::social_ai` on those phases. `snapshot` is the
/// [`assemble_snapshot`] output (`post`, `sources`, `hash`,
/// `commentIds`); `roster` holds readable `{id, name}` entries only.
pub struct BetaAiDraftRun<'a> {
    pub actor: &'a BetaActor,
    pub post_id: &'a str,
    pub key: &'a str,
    pub kind: AiDraftKind,
    pub draft_id: &'a str,
    pub expected_actor_json: &'a str,
    pub provider_json: Option<&'a str>,
    pub month: String,
    pub now_ms: i64,
    pub snapshot: Value,
    pub roster: Vec<Value>,
}

/// Composition-owned ai-draft execution port (agent quota/provider
/// owners). This crate never reserves usage or calls a provider.
pub trait BetaAiDraftPort: Send + Sync {
    fn context<'a>(&'a self, actor: &'a BetaActor) -> BetaFuture<'a, BetaAiDraftContext>;
    fn run<'a>(&'a self, request: BetaAiDraftRun<'a>) -> BetaFuture<'a, Value>;
}

/// Resolve the gateway-injected actor. Company and user are required and
/// single-valued; assignment/branch/department stay optional exactly as
/// the native command Postgres backend treats them.
pub fn beta_actor(headers: &HeaderMap) -> Result<BetaActor, BusinessError> {
    let company_id = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|value| !value.is_empty())
        .ok_or_else(request_invalid)?
        .to_owned();
    let user_id = unique_header(headers, CONTEXT_USER)?
        .filter(|value| !value.is_empty())
        .ok_or_else(request_invalid)?
        .to_owned();
    Ok(BetaActor {
        company_id,
        user_id,
        assignment_id: unique_header(headers, CONTEXT_ASSIGNMENT)?.map(str::to_owned),
        branch_id: unique_header(headers, CONTEXT_BRANCH)?.map(str::to_owned),
        department_id: unique_header(headers, CONTEXT_DEPARTMENT)?.map(str::to_owned),
    })
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Translate registry `?` placeholders to sqlx `$n` (operations precedent).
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
        user_id: "beta-read".into(),
        record_type: "beta-read".into(),
        record_id: kind.into(),
        record_version: 1,
        message: "beta-read".into(),
        now: 1,
        idempotency_key: "beta-read".into(),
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
        // sqlx decodes the owner row types (text, bigint, bool, jsonb)
        // straight into serde_json values; fall back through the scalar
        // tries so an unexpected column type degrades to null, not a panic.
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

#[derive(Clone)]
pub struct PgBetaBackend {
    pool: DatabasePool,
    task_creator: Option<Arc<dyn BetaTaskCreator>>,
    ai_port: Option<Arc<dyn BetaAiDraftPort>>,
    scope_modes: Option<ScopeModes>,
}

impl PgBetaBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            task_creator: None,
            ai_port: None,
            scope_modes: None,
        }
    }

    pub fn with_task_creator(pool: DatabasePool, creator: Arc<dyn BetaTaskCreator>) -> Self {
        Self {
            pool,
            task_creator: Some(creator),
            ai_port: None,
            scope_modes: None,
        }
    }

    pub fn with_ai_port(pool: DatabasePool, port: Arc<dyn BetaAiDraftPort>) -> Self {
        Self {
            pool,
            task_creator: None,
            ai_port: Some(port),
            scope_modes: None,
        }
    }

    /// Attach the ai-draft port to a backend built by another constructor.
    pub fn ai_port(mut self, port: Arc<dyn BetaAiDraftPort>) -> Self {
        self.ai_port = Some(port);
        self
    }

    /// Pin the purchase-scope modes instead of resolving
    /// `ERPX_APPS_PACKAGE_ENFORCEMENT`, `ERPX_PROJECTS_PACKAGE_ENFORCEMENT`
    /// and `ERPX_PMS_PACKAGE_ENFORCEMENT` (with `ERPX_ENVIRONMENT`) per
    /// read, mirroring TS `socialOwnerModes`.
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

    /// TS `readablePost`: published-post read, assignment variant when the
    /// actor carries an assignment (bind order preserved either way).
    async fn readable_post(
        &self,
        actor: &BetaActor,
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

    /// TS `sourceSnapshot`: readable post, linked check, comment
    /// normalization, selected comments, count check, serialized cap
    /// and SHA-256 hash (shared by `task-source` and `ai-drafts`).
    async fn source_snapshot(
        &self,
        actor: &BetaActor,
        post_id: &str,
        comment_ids: &[String],
    ) -> Result<Value, BusinessError> {
        let post = self.readable_post(actor, post_id).await?;
        if let Some(error) = linked_snapshot_error(&post) {
            return Err(error);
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

    async fn task_facts(
        &self,
        actor: &BetaActor,
        task_id: &str,
    ) -> Result<Option<Value>, BusinessError> {
        let row = sqlx::query(
            "SELECT id,state,source_post_id FROM staff_tasks WHERE id=$1 AND company_id=$2",
        )
        .bind(task_id)
        .bind(actor.company_id.as_str())
        .fetch_optional(self.pool.raw())
        .await
        .map_err(|_| reads_unavailable())?;
        let Some(row) = row else {
            return Ok(None);
        };
        let task = row_value(&row);
        // Match the dedicated post-task backend: TS `getTask` rechecks
        // source-post readability before the route answers the task.
        if let Some(source_post_id) = task.get("source_post_id").and_then(Value::as_str) {
            self.readable_post(actor, source_post_id).await?;
        }
        Ok(Some(task))
    }

    async fn post_views(
        &self,
        actor: &BetaActor,
        ids: &[String],
        comment_limit: i64,
    ) -> Result<Vec<Value>, BusinessError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let now = now_ms();
        let assignment = actor.assignment_id.clone().unwrap_or_default();
        let mut post_values: Vec<Value> = ids.iter().map(|id| json!(id)).collect();
        post_values.extend([
            json!(actor.company_id),
            json!(actor.user_id),
            json!(now),
            json!(now),
            json!(assignment),
        ]);
        let posts = self
            .planned_rows("social_home_posts_by_ids", post_values)
            .await?;
        if posts.is_empty() {
            return Ok(Vec::new());
        }
        let allowed: Vec<String> = posts
            .iter()
            .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect();
        let allowed_json = serde_json::to_string(&allowed).map_err(|_| reads_unavailable())?;
        let comments = self
            .planned_rows(
                "social_home_comments_by_posts",
                vec![json!(allowed_json), json!(comment_limit)],
            )
            .await?;
        let counts = self
            .planned_rows(
                "social_home_post_counts_by_posts",
                vec![
                    json!(actor.user_id),
                    json!(actor.user_id),
                    json!(allowed_json),
                ],
            )
            .await?;
        let origins = self
            .planned_rows(
                "social_home_task_origins_by_posts",
                vec![json!(allowed_json)],
            )
            .await?;
        let replies = self
            .planned_rows("social_home_replies_by_posts", vec![json!(allowed_json)])
            .await?;
        let sources = self
            .planned_rows("social_home_sources_by_posts", vec![json!(allowed_json)])
            .await?;
        let mut views = Vec::new();
        for id in ids {
            let Some(post) = posts
                .iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(id.as_str()))
            else {
                continue;
            };
            let origin = origins
                .iter()
                .find(|row| row.get("post_id").and_then(Value::as_str) == Some(id.as_str()))
                .and_then(|row| {
                    row.get("task_id")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                });
            let task = match &origin {
                Some(task_id) => self.task_facts(actor, task_id).await?,
                None => None,
            };
            let mut linked = Vec::new();
            for source in sources
                .iter()
                .filter(|row| row.get("post_id").and_then(Value::as_str) == Some(id.as_str()))
            {
                linked.push(self.linked_source(actor, source).await);
            }
            let post_comments: Vec<Value> = comments
                .iter()
                .filter(|row| row.get("post_id").and_then(Value::as_str) == Some(id.as_str()))
                .cloned()
                .collect();
            let post_replies: Vec<Value> = replies
                .iter()
                .filter(|row| row.get("post_id").and_then(Value::as_str) == Some(id.as_str()))
                .cloned()
                .collect();
            views.push(assemble_post_view(
                post.clone(),
                post_comments,
                counts
                    .iter()
                    .find(|row| row.get("id").and_then(Value::as_str) == Some(id.as_str())),
                task,
                None,
                post_replies,
                linked,
                Vec::new(),
                "AI",
            ));
        }
        Ok(views)
    }

    async fn linked_source(&self, actor: &BetaActor, source: &Value) -> Value {
        let kind = source
            .get("source_kind")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let id = source
            .get("source_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let unavailable = json!({"kind": kind, "available": false});
        match kind.as_str() {
            "staff_task" => {
                let row = sqlx::query(
                    "SELECT id,title,version FROM staff_tasks WHERE id=$1 AND company_id=$2",
                )
                .bind(id.as_str())
                .bind(actor.company_id.as_str())
                .fetch_optional(self.pool.raw())
                .await
                .ok()
                .flatten();
                match row.as_ref().map(row_value) {
                    Some(found) => json!({
                        "kind": kind,
                        "available": true,
                        "id": found["id"],
                        "title": found["title"],
                        "sourceKind": "staff_task",
                        "version": found["version"],
                        "label": "Task",
                        "href": format!("/staff-tasks/{}", encode_component(&id)),
                    }),
                    None => unavailable,
                }
            }
            "staff_project" => {
                let row = sqlx::query(
                    "SELECT id,title,version FROM staff_projects WHERE id=$1 AND company_id=$2",
                )
                .bind(id.as_str())
                .bind(actor.company_id.as_str())
                .fetch_optional(self.pool.raw())
                .await
                .ok()
                .flatten();
                match row.as_ref().map(row_value) {
                    Some(found) => json!({
                        "kind": kind,
                        "available": true,
                        "id": found["id"],
                        "title": found["title"],
                        "sourceKind": "staff_project",
                        "version": found["version"],
                        "label": "Project",
                        "href": format!("/projects/{}", encode_component(&id)),
                    }),
                    None => unavailable,
                }
            }
            "pms_record" => {
                // Existence-only approximation of the PMS owner read; the
                // PMS link fields stay a composition concern (see header).
                let found = sqlx::query_scalar::<_, String>(
                    "SELECT id FROM pms_records WHERE id=$1 AND company_id=$2",
                )
                .bind(id.as_str())
                .bind(actor.company_id.as_str())
                .fetch_optional(self.pool.raw())
                .await
                .map(|row| row.is_some())
                .unwrap_or(false);
                if found {
                    json!({"kind": kind, "available": true, "id": id})
                } else {
                    unavailable
                }
            }
            _ => unavailable,
        }
    }
}

/// `encodeURIComponent` equivalent for the identifier alphabet (unreserved
/// bytes pass through, everything else is percent-encoded UTF-8).
pub fn encode_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// TS `sourceSnapshot` head order (`social-source.ts`): the
/// linked-module check precedes dedup/sort/limit, so a linked post
/// answers `SOURCE_UNSUPPORTED` even when more than twenty comment ids
/// were selected. Delegating to [`assemble_snapshot`] keeps the exact
/// code/message; its linked check runs before the count and cap checks.
fn linked_snapshot_error(post: &Value) -> Option<BusinessError> {
    if post
        .get("linked_module")
        .is_some_and(|value| !value.is_null())
    {
        assemble_snapshot(post.clone(), Vec::new(), &[], String::new()).err()
    } else {
        None
    }
}

/// `(hash, commentIds, post version, sources)` read back from one
/// [`assemble_snapshot`] output (the TS `source` fields the replay and
/// reserve decisions consume).
fn snapshot_fields(snapshot: &Value) -> (String, Vec<String>, i64, Vec<(String, i64)>) {
    let hash = snapshot
        .get("hash")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let comment_ids: Vec<String> = snapshot
        .get("commentIds")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let version = snapshot
        .get("post")
        .and_then(|post| post.get("version"))
        .and_then(Value::as_i64)
        .unwrap_or_default();
    let sources: Vec<(String, i64)> = snapshot
        .get("sources")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some((
                        item.get("id")?.as_str()?.to_owned(),
                        item.get("version")?.as_i64()?,
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    (hash, comment_ids, version, sources)
}

/// TS prior-draft replay: decide against the current snapshot and, for
/// a ready unchanged row, answer its stored result with the current
/// snapshot's version/hash/sources. `Ok(None)` means proceed to reserve.
#[allow(clippy::too_many_arguments)]
fn replay_reply(
    prior: &PriorDraft,
    expected_actor_json: &str,
    provider_json: Option<&str>,
    now_ms: i64,
    kind: AiDraftKind,
    post_id: &str,
    snapshot: &Value,
    draft_id: &str,
) -> Result<Option<Value>, BusinessError> {
    let (hash, comment_ids, version, sources) = snapshot_fields(snapshot);
    match prior_decision(
        prior,
        PriorCheck {
            expected_actor_json,
            post_id,
            kind,
            source_hash: &hash,
            comment_ids: &comment_ids,
            provider_json,
            now_ms,
        },
    )? {
        PriorAction::Replay => {
            let result = parse_stored_result(prior.result_json.as_deref().unwrap_or_default())?;
            Ok(Some(draft_reply(
                draft_id,
                kind,
                &result,
                version,
                &hash,
                &sources,
                &comment_ids,
            )))
        }
        PriorAction::Proceed => Ok(None),
    }
}

impl BetaBackend for PgBetaBackend {
    fn home<'a>(&'a self, request: BetaHomeRequest<'a>) -> BetaFuture<'a, Value> {
        Box::pin(async move {
            let actor = beta_actor(request.headers)?;
            let now = now_ms();
            match request.query {
                BetaHomeQuery::PostView(id) => {
                    let views = self
                        .post_views(&actor, std::slice::from_ref(&id), 20)
                        .await?;
                    let first = views.into_iter().next().ok_or_else(post_not_found)?;
                    Ok(json!([first]))
                }
                BetaHomeQuery::Feed(filter) => {
                    let limit = filter.limit.unwrap_or(20).clamp(1, 20);
                    let before = filter.before.unwrap_or(now + 1);
                    let assignment = actor.assignment_id.clone().unwrap_or_default();
                    let following: i64 = if filter.following { 1 } else { 0 };
                    let null = Value::Null;
                    let tag = filter.tag.clone().map_or(null.clone(), Value::String);
                    let team = filter.team_id.clone().map_or(null.clone(), Value::String);
                    let stream = filter.stream.clone().map_or(null.clone(), Value::String);
                    let values = vec![
                        json!(actor.company_id),
                        json!(actor.user_id),
                        json!(now),
                        json!(now),
                        json!(assignment),
                        json!(actor.branch_id),
                        json!(actor.branch_id),
                        json!(filter.branch_id),
                        json!(filter.branch_id),
                        json!(before),
                        json!(before),
                        json!(filter.before_id.unwrap_or_default()),
                        json!(following),
                        json!(actor.user_id),
                        tag.clone(),
                        tag.clone(),
                        tag,
                        team.clone(),
                        team,
                        null.clone(),
                        null.clone(),
                        null.clone(),
                        null.clone(),
                        stream.clone(),
                        stream.clone(),
                        stream,
                        json!(limit),
                    ];
                    let rows = self.planned_rows("social_home_feed_ids", values).await?;
                    let ids: Vec<String> = rows
                        .iter()
                        .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_owned))
                        .collect();
                    Ok(Value::Array(self.post_views(&actor, &ids, 2).await?))
                }
            }
        })
    }

    fn task_source<'a>(&'a self, request: BetaTaskSourceRequest<'a>) -> BetaFuture<'a, Value> {
        Box::pin(async move {
            let actor = beta_actor(request.headers)?;
            self.source_snapshot(&actor, request.post_id, &request.comment_ids)
                .await
        })
    }

    fn task<'a>(&'a self, request: BetaTaskRequest<'a>) -> BetaFuture<'a, Value> {
        Box::pin(async move {
            let actor = beta_actor(request.headers)?;
            // TS branch: readablePost, then the existing-origin shortcut.
            let _post = self.readable_post(&actor, request.post_id).await?;
            if let Some(task_id) = self.task_origin(request.post_id).await? {
                let task = self.task_facts(&actor, &task_id).await?.ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::NotFound,
                        "TASK_NOT_FOUND",
                        "This task is unavailable.",
                    )
                })?;
                return Ok(existing_task_response(
                    task.get("id").and_then(Value::as_str).unwrap_or_default(),
                    task.get("state")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                ));
            }
            let Some(creator) = &self.task_creator else {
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
                    request.input.clone(),
                    now_ms(),
                )
                .await
            {
                Ok(created) => Ok(created),
                Err(error) => {
                    // TS recoverPostTask: a racing create may already exist.
                    if let Some(task_id) = self.task_origin(request.post_id).await?
                        && let Some(task) = self.task_facts(&actor, &task_id).await? {
                            return Ok(existing_task_response(
                                task.get("id").and_then(Value::as_str).unwrap_or_default(),
                                task.get("state")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default(),
                            ));
                        }
                    Err(error)
                }
            }
        })
    }

    fn ai_draft<'a>(&'a self, request: BetaAiDraftRequest<'a>) -> BetaFuture<'a, Value> {
        Box::pin(async move {
            let actor = beta_actor(request.headers)?;
            let snapshot = self
                .source_snapshot(&actor, request.post_id, &request.input.comment_ids)
                .await?;
            let Some(port) = &self.ai_port else {
                return Err(unavailable(
                    "SOCIAL_AI_DRAFT_PORT_UNAVAILABLE",
                    "The native Social AI draft service is unavailable.",
                ));
            };
            let now = now_ms();
            let id = draft_id(&actor.company_id, &actor.user_id, request.key);
            let context = port.context(&actor).await?;
            // Prior-draft replay first (TS order): actor mismatch, then
            // changed post/kind/hash/comments/expiry/provider, then state.
            let prior = {
                let mut connection = self
                    .pool
                    .raw()
                    .acquire()
                    .await
                    .map_err(|_| reads_unavailable())?;
                read_prior_draft(&mut connection, &id, &actor.user_id)
                    .await
                    .map_err(|_| reads_unavailable())?
            };
            if let Some(prior) = &prior
                && let Some(reply) = replay_reply(
                    prior,
                    &context.expected_actor_json,
                    context.provider_json.as_deref(),
                    now,
                    request.input.kind,
                    request.post_id,
                    &snapshot,
                    &id,
                )?
            {
                return Ok(reply);
            }
            // Roster probe: staff candidates capped at 100, keeping only
            // ids readable on this post (404 probes drop out, TS order).
            let mut roster = Vec::new();
            for person in context
                .staff_people
                .iter()
                .take(crate::adapters::wave2_posts_collab::social_ai::ROSTER_LIMIT)
            {
                let probe = BetaActor {
                    company_id: actor.company_id.clone(),
                    user_id: person.user_id.clone(),
                    assignment_id: None,
                    branch_id: None,
                    department_id: None,
                };
                match self.readable_post(&probe, request.post_id).await {
                    Ok(_) => roster.push(json!({
                        "id": person.user_id,
                        "name": person.legal_name,
                    })),
                    Err(error) if error.kind == FailureKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
            port.run(BetaAiDraftRun {
                actor: &actor,
                post_id: request.post_id,
                key: request.key,
                kind: request.input.kind,
                draft_id: &id,
                expected_actor_json: &context.expected_actor_json,
                provider_json: context.provider_json.as_deref(),
                month: month_key(now),
                now_ms: now,
                snapshot,
                roster,
            })
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderValue};

    fn headers(pairs: &'static [(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_static(name),
                HeaderValue::from_static(value),
            );
        }
        map
    }

    #[test]
    fn actor_resolution_requires_company_and_user() {
        let actor = beta_actor(&headers(&[
            ("x-erpx-context-company", "c1"),
            ("x-erpx-context-user", "u1"),
            ("x-erpx-context-assignment", "a1"),
        ]))
        .unwrap();
        assert_eq!(actor.company_id, "c1");
        assert_eq!(actor.assignment_id.as_deref(), Some("a1"));
        assert_eq!(actor.branch_id, None);
        let missing = beta_actor(&headers(&[("x-erpx-context-user", "u1")])).unwrap_err();
        assert_eq!(missing.code, "COLLABORATION_REQUEST_INVALID");
        let mut dup = headers(&[
            ("x-erpx-context-company", "c1"),
            ("x-erpx-context-user", "u1"),
        ]);
        dup.append(
            HeaderName::from_static("x-erpx-context-user"),
            HeaderValue::from_static("u2"),
        );
        assert_eq!(
            beta_actor(&dup).unwrap_err().code,
            "COLLABORATION_REQUEST_INVALID"
        );
    }

    #[test]
    fn planned_rejects_unregistered_kind_and_renumbers() {
        let open = read_scope(ScopeModes {
            work: crate::domain::beta_reads::ScopeMode::Disabled,
            project: crate::domain::beta_reads::ScopeMode::Disabled,
            pms: crate::domain::beta_reads::ScopeMode::Disabled,
        })
        .unwrap();
        assert!(planned("nope", vec![], &open).is_err());
        assert_eq!(renumber("SELECT ? AND ?"), "SELECT $1 AND $2");
        let (sql, values) = planned(
            "social_home_task_origins_by_posts",
            vec![json!("[\"p1\"]")],
            &open,
        )
        .unwrap();
        assert!(sql.contains("jsonb_array_elements_text($1::jsonb)"));
        assert_eq!(values, vec![json!("[\"p1\"]")]);
    }

    #[test]
    fn enforced_scope_modes_fail_closed_before_planning() {
        use crate::domain::beta_reads::ScopeMode;
        for modes in [
            ScopeModes {
                work: ScopeMode::Enforced,
                project: ScopeMode::Disabled,
                pms: ScopeMode::Disabled,
            },
            ScopeModes {
                work: ScopeMode::Disabled,
                project: ScopeMode::Enforced,
                pms: ScopeMode::Disabled,
            },
            ScopeModes {
                work: ScopeMode::Disabled,
                project: ScopeMode::Disabled,
                pms: ScopeMode::Enforced,
            },
        ] {
            let error = read_scope(modes).unwrap_err();
            assert_eq!(error.code, "WORK_SOCIAL_SCOPE_UNAVAILABLE");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
        // Shadow modes keep the open TS scope.
        let shadow = read_scope(ScopeModes {
            work: ScopeMode::Shadow,
            project: ScopeMode::Shadow,
            pms: ScopeMode::Shadow,
        })
        .unwrap();
        let (sql, _) = planned("social_source_published_post", vec![json!("p1")], &shadow).unwrap();
        assert!(sql.contains("TRUE"));
    }

    #[test]
    fn linked_post_yields_source_unsupported_before_comment_limit() {
        // TS `sourceSnapshot`: linked check first, then the 20-id limit.
        // Both errors apply here; the linked gate must win.
        let post = json!({"id": "p1", "linked_module": "workflow"});
        let error = linked_snapshot_error(&post).unwrap();
        assert_eq!(error.code, "SOURCE_UNSUPPORTED");
        assert_eq!(
            error.message,
            "Create a standalone team post for this workflow. Linked business records keep their existing permissions."
        );
        let ids: Vec<String> = (0..21).map(|index| format!("c{index}")).collect();
        assert_eq!(
            normalize_comment_ids(&ids).unwrap_err().code,
            "SOURCE_LIMIT"
        );
    }

    #[test]
    fn unlinked_post_passes_linked_gate() {
        assert!(linked_snapshot_error(&json!({"id": "p1"})).is_none());
        assert!(linked_snapshot_error(&json!({"id": "p1", "linked_module": null})).is_none());
    }

    fn ai_snapshot() -> Value {
        json!({
            "post": {"id": "p1", "version": 7},
            "sources": [
                {"id": "p1", "body": "post", "author": "Ann", "version": 7},
                {"id": "c1", "body": "note", "author": "Bob", "version": 2},
            ],
            "hash": "hash1",
            "commentIds": ["c1"],
        })
    }

    fn ready_prior() -> PriorDraft {
        use crate::adapters::wave2_posts_collab::social_ai::{actor_json, comments_json};
        PriorDraft {
            actor_json: Some(actor_json("as1", "member", &json!("holding"))),
            post_id: "p1".into(),
            kind: "task".into(),
            source_hash: "hash1".into(),
            result_json: Some(
                serde_json::to_string(&json!({
                    "summary": "Two updates.",
                    "title": "Follow up",
                    "description": null,
                    "assigneeUserId": null,
                    "reviewerUserId": null,
                    "dueAt": null,
                    "missing": [],
                    "citations": ["p1"],
                }))
                .unwrap(),
            ),
            state: "ready".into(),
            source_version: 3,
            comment_ids_json: comments_json(&["c1".into()]),
            expires_at: 2_000,
            provider_json: Some("{\"model\":\"m\"}".into()),
        }
    }

    #[test]
    fn snapshot_fields_reads_hash_ids_version_and_sources() {
        let (hash, ids, version, sources) = snapshot_fields(&ai_snapshot());
        assert_eq!(hash, "hash1");
        assert_eq!(ids, ["c1"]);
        assert_eq!(version, 7);
        assert_eq!(sources, [("p1".to_owned(), 7), ("c1".to_owned(), 2)]);
        let (hash, ids, version, sources) = snapshot_fields(&json!({}));
        assert_eq!(hash, "");
        assert!(ids.is_empty() && sources.is_empty());
        assert_eq!(version, 0);
    }

    #[test]
    fn replay_reply_answers_ready_prior_with_current_snapshot() {
        use crate::adapters::wave2_posts_collab::social_ai::actor_json;
        let prior = ready_prior();
        let expected = actor_json("as1", "member", &json!("holding"));
        let reply = replay_reply(
            &prior,
            &expected,
            Some("{\"model\":\"m\"}"),
            1_000,
            AiDraftKind::Task,
            "p1",
            &ai_snapshot(),
            "draft-1",
        )
        .unwrap()
        .unwrap();
        // Current snapshot wins over the stored row (TS replay order).
        assert_eq!(reply["id"], "draft-1");
        assert_eq!(reply["kind"], "task");
        assert_eq!(reply["sourceVersion"], 7);
        assert_eq!(reply["sourceHash"], "hash1");
        assert_eq!(reply["sources"][1]["id"], "c1");
        assert_eq!(reply["sources"][1]["version"], 2);
        assert_eq!(reply["commentIds"], json!(["c1"]));
        assert_eq!(reply["result"]["summary"], "Two updates.");
    }

    #[test]
    fn replay_reply_propagates_conflicts_and_corrupt_rows() {
        use crate::adapters::wave2_posts_collab::social_ai::actor_json;
        let expected = actor_json("as1", "member", &json!("holding"));
        let mut other_actor = ready_prior();
        other_actor.actor_json = Some("{\"assignmentId\":\"as2\"}".into());
        other_actor.source_hash = "changed".into();
        assert_eq!(
            replay_reply(
                &other_actor,
                &expected,
                None,
                1_000,
                AiDraftKind::Task,
                "p1",
                &ai_snapshot(),
                "d",
            )
            .unwrap_err()
            .code,
            "IDEMPOTENCY_CONFLICT"
        );

        let mut expired = ready_prior();
        expired.expires_at = 1_000;
        expired.state = "pending".into();
        assert_eq!(
            replay_reply(
                &expired,
                &expected,
                None,
                1_000,
                AiDraftKind::Task,
                "p1",
                &ai_snapshot(),
                "d",
            )
            .unwrap_err()
            .code,
            "AI_DRAFT_CHANGED"
        );

        let mut pending = ready_prior();
        pending.state = "pending".into();
        assert_eq!(
            replay_reply(
                &pending,
                &expected,
                None,
                1_000,
                AiDraftKind::Task,
                "p1",
                &ai_snapshot(),
                "d",
            )
            .unwrap_err()
            .code,
            "AI_REQUEST_EXISTS"
        );

        let mut corrupt = ready_prior();
        corrupt.result_json = Some("{nope".into());
        assert_eq!(
            replay_reply(
                &corrupt,
                &expected,
                Some("{\"model\":\"m\"}"),
                1_000,
                AiDraftKind::Task,
                "p1",
                &ai_snapshot(),
                "d",
            )
            .unwrap_err()
            .code,
            "AI_UNAVAILABLE"
        );
    }

    #[test]
    fn encode_component_matches_encode_uri_component_for_ids() {
        assert_eq!(encode_component("post-1_2.3~x"), "post-1_2.3~x");
        assert_eq!(encode_component("a/b?c"), "a%2Fb%3Fc");
    }
}
