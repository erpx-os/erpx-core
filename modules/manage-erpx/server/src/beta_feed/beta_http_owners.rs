//! Owner-local production owners for the four `PgBetaHttpBackend`
//! sub-ports that had no Rust owner (r18w07 §5): audience options,
//! task list, text suggestions, agent-reply retry. Each executes real
//! SQL on the Holding pool in one serializable unit, following the
//! `PgBetaBranches` registry-literal precedent; the two large
//! source-access literals live in `beta_http_owners_sql`.
//!
//! Parity: TS `socialAudienceOptions` (`social-home.ts:256`),
//! `listTasks` (`staff-tasks.ts:70`, Rust operations `TASK_SELECT`),
//! `textSuggestions` (`social-text.ts:53`), `retryAgentReply`
//! (`social-agent.ts:117`). Known deltas, all fail-closed or reused
//! snapshots rather than invented facts:
//! - Records search is behind [`BetaRecordSearchPort`] (composition
//!   binds the records native-search owner); unbound fails closed.
//! - Mention display names live on the Control pool
//!   (`with_control_pool`); absent fails closed when ids exist.
//! - Retry reuses the stored `actor_json` job-authority snapshot
//!   instead of re-capturing IAM authority (no owner-local capture).
//! - Retry fingerprint covers the actor fields `BetaHttpActor`
//!   carries (TS also hashes role/authority/iam).
//! - Projects read uses the Rust Projects owner query (owner or
//!   member, title order); TS commercial-package predicates are not
//!   replicated owner-locally.
use super::beta_http_backend::{
    BRANCHES_SQL, BetaAgentReplyRetryPort, BetaAudiencePort, BetaHttpActor, BetaHttpPortFuture,
    BetaPostDraftsPort, BetaStaffPeoplePort, BetaSuggestionsPort, BetaTaskListPort,
};
use super::beta_http_owners_sql::{GUARD_SQL, POST_DRAFTS_SQL, STAFF_PEOPLE_SQL, TAGS_SQL};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

const ASSISTANT_ID: &str = "erpx-assistant";
const MAX_TASKS: usize = 250;
const TEAMS_SQL: &str = "SELECT t.id,t.name FROM messaging_teams t WHERE t.company_id=$1 AND NOT t.organization_managed AND EXISTS(SELECT 1 FROM messaging_team_members m WHERE m.team_id=t.id AND m.user_id=$2) ORDER BY t.name,t.id LIMIT 100";
const PROJECTS_SQL: &str = "SELECT p.id,p.title,p.version FROM staff_projects p WHERE p.company_id=$1 AND (p.owner_user_id=$2 OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=$2)) ORDER BY p.title,p.id LIMIT 100";
const MENTION_ACCOUNTS_SQL: &str = "SELECT DISTINCT user_id FROM assignments WHERE company_id=$1 AND revoked_at IS NULL AND valid_from<=$2 AND valid_until>$3";
const PRINCIPALS_SQL: &str = "SELECT user_id,display_name FROM principals WHERE status='active' AND user_id IN (SELECT jsonb_array_elements_text($1::jsonb)) ORDER BY display_name,user_id";
const AI_NAME_SQL: &str = "SELECT home_ai_name FROM ai_company_settings WHERE company_id=$1";
const TASK_SELECT: &str = "SELECT (to_jsonb(t) || jsonb_build_object('source_post_id',o.post_id,'active_delegation_id',d.id,'active_delegate_user_id',d.delegate_user_id,'active_delegate_name',d.delegate_user_id,'active_delegate_expires_at',d.expires_at,'active_delegate_reason',d.reason,'active_delegate_version',d.version))::text image FROM staff_tasks t LEFT JOIN social_task_origins o ON o.task_id=t.id LEFT JOIN LATERAL (SELECT sd.id,sd.delegate_user_id,sd.expires_at,sd.reason,sd.version FROM staff_task_delegations sd WHERE sd.task_id=t.id AND sd.company_id=t.company_id AND sd.status='active' AND sd.starts_at<=$3 AND sd.expires_at>$3 ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) d ON TRUE";

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}
fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}
fn gone(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, code, message)
}
fn unit(pool: DatabasePool) -> PgUnitOfWork {
    PgUnitOfWork::new(pool)
}
fn tx<T>(result: Result<T, PgTransactionError<BusinessError>>) -> Result<T, BusinessError> {
    result.map_err(|error| match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(
            "BETA_HTTP_OWNER_UNAVAILABLE",
            "The native beta owner service is unavailable.",
        ),
    })
}

/// Published-post version when `actor` may read it (the
/// `social_source_published_guard` fence); `None` mirrors TS
/// `readablePost` 404 exactly.
async fn readable_version(
    connection: &mut PgConnection,
    actor: &BetaHttpActor,
    post_id: &str,
    now: i64,
) -> Result<Option<i64>, BusinessError> {
    let version: Option<i64> = sqlx::query_scalar(
        "SELECT version FROM social_posts WHERE id=$1 AND company_id=$2 AND state='published'",
    )
    .bind(post_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| {
        unavailable(
            "BETA_HTTP_OWNER_UNAVAILABLE",
            "The native beta owner service is unavailable.",
        )
    })?;
    let Some(version) = version else {
        return Ok(None);
    };
    let ok: bool = sqlx::query_scalar(GUARD_SQL)
        .bind(post_id)
        .bind(&actor.company_id)
        .bind(version)
        .bind(&actor.user_id)
        .bind(now)
        .bind(now)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| {
            unavailable(
                "BETA_HTTP_OWNER_UNAVAILABLE",
                "The native beta owner service is unavailable.",
            )
        })?;
    Ok(ok.then_some(version))
}

/// Actor scope for audience assembly. The assignment row wins when
/// the gateway sent one; otherwise the workspace headers derive it
/// (department slug, then branch slug, else holding) — `BetaHttpActor`
/// carries no scope kind of its own.
async fn scope_of(
    connection: &mut PgConnection,
    actor: &BetaHttpActor,
) -> Result<(String, Option<String>, Option<String>), BusinessError> {
    let err = || {
        unavailable(
            "BETA_HTTP_OWNER_UNAVAILABLE",
            "The native beta owner service is unavailable.",
        )
    };
    if let Some(id) = &actor.assignment_id {
        let row = sqlx::query(
            "SELECT scope_kind,scope_node_id FROM assignments WHERE id=$1 AND company_id=$2 AND user_id=$3 AND revoked_at IS NULL",
        )
        .bind(id)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| err())?;
        if let Some(row) = row {
            let kind: String = row.try_get("scope_kind").map_err(|_| err())?;
            let node: Option<String> = row.try_get("scope_node_id").map_err(|_| err())?;
            let name = match (&kind, &node) {
                (k, Some(node)) if k == "department" => dept_name(connection, actor, node).await?,
                _ => None,
            };
            return Ok((kind, node, name));
        }
    }
    if let Some(dept) = &actor.department_id {
        let name = dept_name(connection, actor, dept).await?;
        return Ok(("department".into(), Some(dept.clone()), name));
    }
    if actor.branch_id.is_some() {
        return Ok(("branch".into(), actor.branch_id.clone(), None));
    }
    Ok(("holding".into(), None, None))
}

async fn dept_name(
    connection: &mut PgConnection,
    actor: &BetaHttpActor,
    node: &str,
) -> Result<Option<String>, BusinessError> {
    sqlx::query_scalar(
        "SELECT display_name FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='department'",
    )
    .bind(node)
    .bind(&actor.company_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| unavailable("BETA_HTTP_OWNER_UNAVAILABLE", "The native beta owner service is unavailable."))
}

/// TS `socialAudienceOptions` audience list (base scope arm verbatim).
fn audience_list(
    scope_kind: &str,
    dept_node: Option<&str>,
    dept_name: Option<&str>,
    actor: &BetaHttpActor,
    branches: &[Value],
    teams: &[(String, String)],
    projects: &[Value],
) -> Vec<Value> {
    let mut out: Vec<Value> = match scope_kind {
        "holding" => {
            let mut v = vec![json!({"value": "company", "kind": "company", "label": "Everyone in the company"})];
            for b in branches {
                v.push(json!({"value": format!("branch:{}", b["id"].as_str().unwrap_or_default()), "kind": "branch", "label": format!("Branch · {}", b["display_name"].as_str().unwrap_or_default())}));
            }
            v
        }
        "department" if dept_node.is_some() => {
            let node = dept_node.unwrap_or_default();
            vec![json!({"value": format!("department:{node}"), "kind": "department", "label": format!("Department · {}", dept_name.unwrap_or("Your department"))})]
        }
        _ => branches
            .iter()
            .filter(|b| b["id"].as_str() == actor.branch_id.as_deref())
            .map(|b| json!({"value": format!("branch:{}", b["id"].as_str().unwrap_or_default()), "kind": "branch", "label": format!("Branch · {}", b["display_name"].as_str().unwrap_or_default())}))
            .collect(),
    };
    let within = match scope_kind {
        "holding" => "",
        "department" => " · in your department",
        _ => " · in your branch",
    };
    out.push(json!({"value": "participants", "kind": "participants", "label": format!("Selected people{within}")}));
    for (id, name) in teams {
        out.push(json!({"value": format!("team:{id}"), "kind": "team", "label": format!("Team · {name}{within}")}));
    }
    for p in projects {
        out.push(json!({"value": format!("project:{}", p["id"].as_str().unwrap_or_default()), "kind": "project", "label": format!("Project · {}{within}", p["title"].as_str().unwrap_or_default())}));
    }
    out
}

/// Audience facts (`socialAudienceOptions`): branches, teams and
/// projects in one Holding transaction; returns `(audiences, projects)`.
pub struct PgBetaAudience {
    pool: DatabasePool,
}
impl PgBetaAudience {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}
impl BetaAudiencePort for PgBetaAudience {
    fn audience_options<'a>(
        &'a self,
        actor: &'a BetaHttpActor,
    ) -> BetaHttpPortFuture<'a, (Value, Value)> {
        let unit = unit(self.pool.clone());
        let actor = actor.clone();
        Box::pin(async move {
            tx(unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    Box::pin(async move {
                        let err = || unavailable("BETA_HTTP_OWNER_UNAVAILABLE", "The native beta owner service is unavailable.");
                        let (kind, dept_node, dept) = scope_of(connection, &actor).await?;
                        let rows = sqlx::query(BRANCHES_SQL)
                            .bind(&actor.company_id)
                            .bind(actor.branch_id.as_deref())
                            .bind(actor.branch_id.as_deref())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| err())?;
                        let mut branches = Vec::with_capacity(rows.len());
                        for row in &rows {
                            branches.push(json!({"id": row.try_get::<String, _>("id").map_err(|_| err())?, "display_name": row.try_get::<String, _>("display_name").map_err(|_| err())?}));
                        }
                        let teams = sqlx::query_as::<_, (String, String)>(TEAMS_SQL)
                            .bind(&actor.company_id)
                            .bind(&actor.user_id)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| err())?;
                        let prows = sqlx::query_as::<_, (String, String, i64)>(PROJECTS_SQL)
                            .bind(&actor.company_id)
                            .bind(&actor.user_id)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| err())?;
                        let projects: Vec<Value> = prows
                            .iter()
                            .map(|(id, title, version)| json!({"id": id, "title": title, "version": version}))
                            .collect();
                        Ok((json!(audience_list(&kind, dept_node.as_deref(), dept.as_deref(), &actor, &branches, &teams, &projects)), json!(projects)))
                    })
                })
                .await)
        })
    }
}

/// Task list (`listTasks`): the operations list read verbatim
/// (company/project/now/branch/department binds, updated order,
/// 250-cap) with the TS source-post readability filter (404 skips).
pub struct PgBetaTaskList {
    pool: DatabasePool,
}
impl PgBetaTaskList {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}
impl BetaTaskListPort for PgBetaTaskList {
    fn list_tasks<'a>(&'a self, actor: &'a BetaHttpActor) -> BetaHttpPortFuture<'a, Value> {
        let unit = unit(self.pool.clone());
        let actor = actor.clone();
        Box::pin(async move {
            tx(unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    Box::pin(async move {
                        let err = || unavailable("BETA_HTTP_OWNER_UNAVAILABLE", "The native beta owner service is unavailable.");
                        let now = now_ms();
                        let sql = format!("{TASK_SELECT} WHERE t.company_id=$1 AND ($4::text IS NULL OR t.branch_id IS NULL OR t.branch_id=$4) AND ($5::text IS NULL OR t.department_id IS NULL OR t.department_id=$5) AND ($2::text IS NULL OR t.project_id=$2) ORDER BY t.updated_at DESC,t.id LIMIT {}", MAX_TASKS + 1);
                        let images: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                            .bind(&actor.company_id)
                            .bind(None::<&str>)
                            .bind(now)
                            .bind(actor.branch_id.as_deref())
                            .bind(actor.department_id.as_deref())
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| err())?;
                        if images.len() > MAX_TASKS {
                            return Err(unavailable("TASK_LIST_LIMIT", "The Staff Work task list exceeds its bounded read.").into());
                        }
                        let mut out = Vec::with_capacity(images.len());
                        for image in &images {
                            let row: Value = serde_json::from_str(image).map_err(|_| err())?;
                            if let Some(post) = row.get("source_post_id").and_then(Value::as_str)
                                && readable_version(connection, &actor, post, now).await?.is_none()
                            {
                                continue;
                            }
                            out.push(row);
                        }
                        Ok::<_, PgTransactionError<BusinessError>>(json!(out))
                    })
                })
                .await)
        })
    }
}

fn person_json(user_id: &str, legal_name: &str, branch_id: Option<&str>) -> Value {
    json!({"user_id": user_id, "legal_name": legal_name, "branch_id": branch_id})
}

pub struct PgBetaStaffPeople {
    pool: DatabasePool,
}
impl PgBetaStaffPeople {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}
impl BetaStaffPeoplePort for PgBetaStaffPeople {
    fn staff_people<'a>(&'a self, company: &'a str) -> BetaHttpPortFuture<'a, Vec<Value>> {
        let unit = unit(self.pool.clone());
        let company = company.to_owned();
        Box::pin(async move {
            tx(unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    Box::pin(async move {
                        let err = || unavailable("BETA_HTTP_OWNER_UNAVAILABLE", "The native beta owner service is unavailable.");
                        let now = now_ms();
                        let rows = sqlx::query(STAFF_PEOPLE_SQL)
                            .bind(company.as_str())
                            .bind(now)
                            .bind(now)
                            .bind(Option::<&str>::None)
                            .bind(Option::<&str>::None)
                            .bind(Option::<&str>::None)
                            .bind(Option::<&str>::None)
                            .bind(Option::<&str>::None)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| err())?;
                        let mut out = Vec::with_capacity(rows.len());
                        for row in &rows {
                            out.push(person_json(
                                &row.try_get::<String, _>("user_id").map_err(|_| err())?,
                                &row.try_get::<String, _>("legal_name").map_err(|_| err())?,
                                row.try_get::<Option<String>, _>("branch_id")
                                    .map_err(|_| err())?
                                    .as_deref(),
                            ));
                        }
                        Ok::<_, PgTransactionError<BusinessError>>(out)
                    })
                })
                .await)
        })
    }
}

struct DraftRow {
    id: String,
    body: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    audience_kind: Option<String>,
    audience_id: Option<String>,
    participants_json: String,
    sources_json: String,
    purpose: String,
    version: i64,
    mentions_json: String,
    content_json: Option<String>,
    rich_content_json: Option<String>,
}

fn draft_json(row: &DraftRow) -> Value {
    json!({
        "id": &row.id,
        "body": &row.body,
        "branch_id": row.branch_id.as_deref(),
        "department_id": row.department_id.as_deref(),
        "audience_kind": row.audience_kind.as_deref(),
        "audience_id": row.audience_id.as_deref(),
        "participants_json": &row.participants_json,
        "sources_json": &row.sources_json,
        "purpose": &row.purpose,
        "version": row.version,
        "mentions_json": &row.mentions_json,
        "content_json": row.content_json.as_deref(),
        "rich_content_json": row.rich_content_json.as_deref(),
    })
}

pub struct PgBetaPostDrafts {
    pool: DatabasePool,
}
impl PgBetaPostDrafts {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}
impl BetaPostDraftsPort for PgBetaPostDrafts {
    fn post_drafts<'a>(&'a self, actor: &'a BetaHttpActor) -> BetaHttpPortFuture<'a, Value> {
        let unit = unit(self.pool.clone());
        let actor = actor.clone();
        Box::pin(async move {
            tx(unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    Box::pin(async move {
                        let err = || unavailable("BETA_HTTP_OWNER_UNAVAILABLE", "The native beta owner service is unavailable.");
                        let rows = sqlx::query(POST_DRAFTS_SQL)
                            .bind(&actor.user_id)
                            .bind(&actor.company_id)
                            .fetch_all(&mut *connection)
                            .await
                            .map_err(|_| err())?;
                        let mut out = Vec::with_capacity(rows.len());
                        for row in &rows {
                            out.push(draft_json(&DraftRow {
                                id: row.try_get("id").map_err(|_| err())?,
                                body: row.try_get("body").map_err(|_| err())?,
                                branch_id: row.try_get("branch_id").map_err(|_| err())?,
                                department_id: row.try_get("department_id").map_err(|_| err())?,
                                audience_kind: row.try_get("audience_kind").map_err(|_| err())?,
                                audience_id: row.try_get("audience_id").map_err(|_| err())?,
                                participants_json: row
                                    .try_get("participants_json")
                                    .map_err(|_| err())?,
                                sources_json: row.try_get("sources_json").map_err(|_| err())?,
                                purpose: row.try_get("purpose").map_err(|_| err())?,
                                version: row.try_get("version").map_err(|_| err())?,
                                mentions_json: row.try_get("mentions_json").map_err(|_| err())?,
                                content_json: row.try_get("content_json").map_err(|_| err())?,
                                rich_content_json: row
                                    .try_get("rich_content_json")
                                    .map_err(|_| err())?,
                            }));
                        }
                        Ok::<_, PgTransactionError<BusinessError>>(json!(out))
                    })
                })
                .await)
        })
    }
}

/// Records reference search sub-port (composition binds the records
/// native-search owner). Hits are raw search rows
/// (`{kind, module_id, id, title}`); the suggestions owner applies
/// the TS kind filter, cap and shaping.
pub trait BetaRecordSearchPort: Send + Sync {
    fn search_records<'a>(
        &'a self,
        actor: &'a BetaHttpActor,
        query: &'a str,
        cookie: Option<&'a str>,
    ) -> BetaHttpPortFuture<'a, Vec<Value>>;
}

/// TS tag pattern: NFC-lowercased `q` with `\%`/`\_` escaped, + `%`.
/// (NFC normalization is approximated by Unicode lowercase; no
/// normalizer is in this crate's dependency set.)
fn tag_pattern(q: &str) -> String {
    let mut out = String::with_capacity(q.len() + 8);
    for ch in q.to_lowercase().chars() {
        if ch == '%' || ch == '_' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('%');
    out
}

fn agent_suggestion(name: &str, needle: &str) -> Option<Value> {
    ["ai", "erpx assistant", &name.to_lowercase()]
        .iter()
        .any(|candidate| candidate.contains(needle))
        .then(|| json!({"kind": "agent", "targetId": ASSISTANT_ID, "label": name, "detail": "AI · replies after publishing"}))
}

/// Text suggestions (`textSuggestions`): hashtag branch, else
/// people + agent + records in TS order.
pub struct PgBetaSuggestions {
    pool: DatabasePool,
    control: Option<DatabasePool>,
    records: Option<Arc<dyn BetaRecordSearchPort>>,
}
impl PgBetaSuggestions {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            control: None,
            records: None,
        }
    }
    pub fn with_control_pool(mut self, pool: DatabasePool) -> Self {
        self.control = Some(pool);
        self
    }
    pub fn with_records_port(mut self, port: Arc<dyn BetaRecordSearchPort>) -> Self {
        self.records = Some(port);
        self
    }
}
impl BetaSuggestionsPort for PgBetaSuggestions {
    fn suggestions<'a>(
        &'a self,
        actor: &'a BetaHttpActor,
        trigger: &'a str,
        q: &'a str,
        cookie: Option<&'a str>,
    ) -> BetaHttpPortFuture<'a, Value> {
        let unit = unit(self.pool.clone());
        let actor = actor.clone();
        let trigger = trigger.to_owned();
        let q = q.to_owned();
        let cookie = cookie.map(str::to_owned);
        let control = self.control.clone();
        let records = self.records.clone();
        Box::pin(async move {
            let err = || {
                unavailable(
                    "BETA_HTTP_OWNER_UNAVAILABLE",
                    "The native beta owner service is unavailable.",
                )
            };
            if trigger == "#" {
                let pattern = tag_pattern(&q);
                let now = now_ms();
                return tx(unit
                    .run::<_, BusinessError, _>(TransactionOptions::default(), {
                        let pattern = pattern.clone();
                        move |connection| {
                        let actor = actor.clone();
                        let pattern = pattern.clone();
                        Box::pin(async move {
                            let rows = sqlx::query_scalar::<_, String>(TAGS_SQL)
                                .bind(&pattern)
                                .bind(&actor.company_id)
                                .bind(&actor.user_id)
                                .bind(now)
                                .bind(now)
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(|_| err())?;
                            Ok(json!(rows.iter().map(|tag| json!({"kind": "tag", "targetId": tag, "label": tag, "detail": "Hashtag"})).collect::<Vec<_>>()))
                        })
                        }
                    })
                    .await);
            }
            let now = now_ms();
            let ids: Vec<String> = tx(unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), {
                    let actor = actor.clone();
                    move |connection| {
                        let actor = actor.clone();
                        Box::pin(async move {
                            Ok(sqlx::query_scalar::<_, String>(MENTION_ACCOUNTS_SQL)
                                .bind(&actor.company_id)
                                .bind(now)
                                .bind(now)
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(|_| err())?)
                        })
                    }
                })
                .await)?;
            let mut out: Vec<Value> = Vec::new();
            if !ids.is_empty() {
                let control = control.ok_or_else(|| {
                    unavailable(
                        "BETA_SUGGESTIONS_PRINCIPALS_UNAVAILABLE",
                        "The native beta suggestions principals service is unavailable.",
                    )
                })?;
                let encoded = serde_json::to_string(&ids).map_err(|_| err())?;
                let rows = sqlx::query(PRINCIPALS_SQL)
                    .bind(encoded)
                    .fetch_all(control.raw())
                    .await
                    .map_err(|_| err())?;
                let needle = q.to_lowercase();
                for row in &rows {
                    let name: String = row.try_get("display_name").map_err(|_| err())?;
                    if name.to_lowercase().contains(&needle) {
                        let user: String = row.try_get("user_id").map_err(|_| err())?;
                        out.push(json!({"kind": "person", "targetId": user, "label": name, "detail": format!("Person · {user}")}));
                    }
                }
                out.truncate(8);
            }
            let ai_name: Option<String> = tx(unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), {
                    let actor = actor.clone();
                    move |connection| {
                        let actor = actor.clone();
                        Box::pin(async move {
                            Ok(sqlx::query_scalar::<_, String>(AI_NAME_SQL)
                                .bind(&actor.company_id)
                                .fetch_optional(&mut *connection)
                                .await
                                .map_err(|_| err())?)
                        })
                    }
                })
                .await)?;
            let ai_name = ai_name.unwrap_or_else(|| "AI".into());
            if let Some(hit) = agent_suggestion(&ai_name, &q.to_lowercase()) {
                out.push(hit);
            }
            let port = records.ok_or_else(|| {
                unavailable(
                    "BETA_SUGGESTIONS_RECORDS_PORT_UNAVAILABLE",
                    "The native beta suggestions records service is unavailable.",
                )
            })?;
            let query = if q.is_empty() {
                "@".to_owned()
            } else {
                format!("@{q}")
            };
            let hits = port
                .search_records(&actor, &query, cookie.as_deref())
                .await?;
            for hit in hits
                .iter()
                .filter(|h| h.get("kind").and_then(Value::as_str) == Some("record"))
                .take(8)
            {
                let module = hit
                    .get("module_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let id = hit.get("id").and_then(Value::as_str).unwrap_or_default();
                let label = match hit.get("title") {
                    Some(Value::String(text)) => text.clone(),
                    Some(Value::Number(number)) => number.to_string(),
                    Some(Value::Bool(flag)) => flag.to_string(),
                    _ => String::new(),
                };
                out.push(json!({"kind": "record", "targetId": format!("{module}/{id}"), "label": label, "detail": format!("{module} · {id}")}));
            }
            Ok(json!(out))
        })
    }
}

/// TS request fingerprint minus role/authority/iam (unavailable on
/// `BetaHttpActor`): sha256 of the canonical JSON field order the TS
/// commit hashes. Replay is consistent within this owner.
fn retry_fingerprint(actor: &BetaHttpActor, post_id: &str, reply_id: &str) -> String {
    let raw = json!({
        "actor": actor.user_id,
        "assignment": actor.assignment_id,
        "company": actor.company_id,
        "branch": actor.branch_id,
        "department": actor.department_id,
        "operation": "social.agent.retry",
        "recordId": post_id,
        "input": {"id": reply_id},
    })
    .to_string();
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Agent-reply retry (`retryAgentReply`): reply read, readable-post
/// fence, trigger-comment check, failed→pending prepare (stored
/// `actor_json` reused verbatim), and the `social.agent.retry`
/// command ledger — one serializable Holding transaction.
pub struct PgBetaAgentRetry {
    pool: DatabasePool,
}
impl PgBetaAgentRetry {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}
impl BetaAgentReplyRetryPort for PgBetaAgentRetry {
    fn retry_agent_reply<'a>(
        &'a self,
        actor: &'a BetaHttpActor,
        id: &'a str,
        key: &'a str,
    ) -> BetaHttpPortFuture<'a, Value> {
        let unit = unit(self.pool.clone());
        let actor = actor.clone();
        let id = id.to_owned();
        let key = key.to_owned();
        Box::pin(async move {
            tx(unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let id = id.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        let err = || unavailable("BETA_HTTP_OWNER_UNAVAILABLE", "The native beta owner service is unavailable.");
                        let now = now_ms();
                        let row = sqlx::query(
                            "SELECT post_id,owner_type,owner_id,actor_json FROM social_agent_replies WHERE id=$1 AND company_id=$2 AND actor_id=$3",
                        )
                        .bind(&id)
                        .bind(&actor.company_id)
                        .bind(&actor.user_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| err())?
                        .ok_or_else(|| gone("REPLY_UNAVAILABLE", "This assistant request is unavailable."))?;
                        let post_id: String = row.try_get("post_id").map_err(|_| err())?;
                        let owner_type: String = row.try_get("owner_type").map_err(|_| err())?;
                        let owner_id: String = row.try_get("owner_id").map_err(|_| err())?;
                        let actor_json: String = row.try_get("actor_json").map_err(|_| err())?;
                        let fingerprint = retry_fingerprint(&actor, &post_id, &id);
                        let prior = sqlx::query(
                            "SELECT operation,actor_id,record_id,request_hash,result_json FROM command_receipts WHERE command_id=$1 FOR SHARE",
                        )
                        .bind(&key)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| err())?;
                        if let Some(prior) = prior {
                            let get = |name: &str| prior.try_get::<String, _>(name).map_err(|_| err());
                            if get("operation")? != "social.agent.retry"
                                || get("actor_id")? != actor.user_id
                                || get("record_id")? != post_id
                                || get("request_hash")? != fingerprint
                            {
                                return Err(BusinessError::new(FailureKind::Conflict, "IDEMPOTENCY_CONFLICT", "This command key belongs to a different request.").into());
                            }
                            let raw: Option<String> = prior.try_get("result_json").map_err(|_| err())?;
                            return serde_json::from_str(raw.as_deref().unwrap_or_default()).map_err(|_| PgTransactionError::Business(err()));
                        }
                        let version = readable_version(connection, &actor, &post_id, now)
                            .await?
                            .ok_or_else(|| gone("POST_NOT_FOUND", "This post is unavailable."))?;
                        if owner_type == "comment" {
                            let found: Option<i64> = sqlx::query_scalar(
                                "SELECT 1 FROM social_comments WHERE id=$1 AND post_id=$2 AND state='published'",
                            )
                            .bind(&owner_id)
                            .bind(&post_id)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| err())?;
                            if found.is_none() {
                                return Err(gone("SOURCE_UNAVAILABLE", "The question is no longer available.").into());
                            }
                        }
                        let updated = sqlx::query(
                            "UPDATE social_agent_replies SET state='pending',error=NULL,error_code=NULL,actor_json=$1,updated_at=$2 WHERE id=$3 AND state='failed'",
                        )
                        .bind(&actor_json)
                        .bind(now)
                        .bind(&id)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| err())?
                        .rows_affected();
                        if updated != 1 {
                            return Err(BusinessError::new(FailureKind::Conflict, "AGENT_REPLY_NOT_FAILED", "Only a failed assistant request can be retried.").into());
                        }
                        let result = json!({"id": id});
                        let authority = json!({"companyId": actor.company_id, "branchId": actor.branch_id, "departmentId": actor.department_id, "userId": actor.user_id, "assignmentId": actor.assignment_id});
                        let inserted = sqlx::query(
                            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
                        )
                        .bind(&key)
                        .bind("social.agent.retry")
                        .bind(&actor.user_id)
                        .bind(&fingerprint)
                        .bind(&post_id)
                        .bind(result.to_string())
                        .bind(now)
                        .bind(authority.to_string())
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| err())?
                        .rows_affected();
                        if inserted != 1 {
                            return Err(BusinessError::new(FailureKind::Conflict, "IDEMPOTENCY_CONFLICT", "This command key belongs to a different request.").into());
                        }
                        let assignment = actor.assignment_id.as_deref().unwrap_or_default();
                        sqlx::query(
                            "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,(SELECT authority_json FROM command_receipts WHERE command_id=$2))",
                        )
                        .bind(format!("collab-native-audit-{key}"))
                        .bind(&key)
                        .bind(&actor.user_id)
                        .bind(assignment)
                        .bind("social.agent.retry")
                        .bind("post")
                        .bind(&post_id)
                        .bind(version)
                        .bind(now)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| err())?;
                        sqlx::query(
                            "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
                        )
                        .bind(format!("collab-native-outbox-{key}"))
                        .bind(&key)
                        .bind("social.agent.retry")
                        .bind("post")
                        .bind(&post_id)
                        .bind(version)
                        .bind(result.to_string())
                        .bind(now)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| err())?;
                        Ok::<_, PgTransactionError<BusinessError>>(result)
                    })
                })
                .await)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(branch: Option<&str>, dept: Option<&str>) -> BetaHttpActor {
        BetaHttpActor {
            company_id: "c1".into(),
            user_id: "u1".into(),
            assignment_id: None,
            branch_id: branch.map(str::to_owned),
            department_id: dept.map(str::to_owned),
        }
    }

    #[test]
    fn audience_holding_scope_lists_company_and_branches() {
        let branches = vec![json!({"id": "b1", "display_name": "HQ"})];
        let list = audience_list(
            "holding",
            None,
            None,
            &actor(None, None),
            &branches,
            &[("t1".into(), "Core".into())],
            &[json!({"id": "p1", "title": "Alpha"})],
        );
        assert_eq!(list[0]["value"], "company");
        assert_eq!(list[1]["label"], "Branch · HQ");
        assert_eq!(list[2]["label"], "Selected people");
        assert_eq!(list[3]["label"], "Team · Core");
        assert_eq!(list[4]["label"], "Project · Alpha");
    }

    #[test]
    fn audience_branch_and_department_scopes_suffix_within() {
        let branches = vec![
            json!({"id": "b1", "display_name": "HQ"}),
            json!({"id": "b2", "display_name": "West"}),
        ];
        let list = audience_list(
            "branch",
            None,
            None,
            &actor(Some("b1"), None),
            &branches,
            &[],
            &[],
        );
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["value"], "branch:b1");
        assert_eq!(list[1]["label"], "Selected people · in your branch");
        let dept = audience_list(
            "department",
            Some("d9"),
            Some("Ops"),
            &actor(None, Some("d9")),
            &branches,
            &[],
            &[],
        );
        assert_eq!(dept[0]["label"], "Department · Ops");
        assert_eq!(dept[1]["label"], "Selected people · in your department");
        let unnamed = audience_list(
            "department",
            Some("d9"),
            None,
            &actor(None, None),
            &branches,
            &[],
            &[],
        );
        assert_eq!(unnamed[0]["label"], "Department · Your department");
    }

    #[test]
    fn tag_pattern_escapes_like_metachars() {
        assert_eq!(tag_pattern("He%llo_World"), r"he\%llo\_world%");
        assert_eq!(tag_pattern(""), "%");
    }

    #[test]
    fn agent_suggestion_matches_ts_name_probes() {
        assert!(agent_suggestion("Nova", "nov").is_some());
        assert!(agent_suggestion("Nova", "zzz").is_none());
        assert_eq!(
            agent_suggestion("Nova", "").unwrap()["targetId"],
            ASSISTANT_ID
        );
    }

    #[test]
    fn retry_fingerprint_is_stable_and_scoped() {
        let a = retry_fingerprint(&actor(None, None), "post-1", "r1");
        assert_eq!(a, retry_fingerprint(&actor(None, None), "post-1", "r1"));
        assert_ne!(a, retry_fingerprint(&actor(None, None), "post-1", "r2"));
        assert_eq!(a.len(), 64);
    }

    #[test]
    fn staff_people_sql_pins_tenant_binds() {
        assert!(STAFF_PEOPLE_SQL.starts_with("SELECT p.id person_id,p.user_id,p.legal_name"));
        assert!(STAFF_PEOPLE_SQL.contains("WHERE p.company_id=$1"));
        assert!(STAFF_PEOPLE_SQL.contains("e.company_id=p.company_id"));
        assert!(STAFF_PEOPLE_SQL.contains("a.company_id=p.company_id"));
        assert!(STAFF_PEOPLE_SQL.contains("iam_assignment_active(a.id"));
        assert!(STAFF_PEOPLE_SQL.contains("iam_principal_active(a.user_id,a.company_id"));
        assert!(STAFF_PEOPLE_SQL.contains("a.valid_from<=$2"));
        assert!(STAFF_PEOPLE_SQL.contains("a.valid_until>$3"));
        assert!(STAFF_PEOPLE_SQL.contains("e.department_id=$5"));
        assert!(STAFF_PEOPLE_SQL.contains("e.level_id=$8"));
        assert!(STAFF_PEOPLE_SQL.contains("ORDER BY p.legal_name,e.start_date DESC,e.id"));
        assert!(!STAFF_PEOPLE_SQL.contains('?'));
    }

    #[test]
    fn post_drafts_sql_pins_author_and_company_binds() {
        assert_eq!(
            POST_DRAFTS_SQL,
            "SELECT id,body,branch_id,department_id,audience_kind,audience_id,participants_json,sources_json,purpose,version,mentions_json,content_json,rich_content_json FROM social_post_drafts WHERE author_id=$1 AND company_id=$2 AND published_post_id IS NULL AND comment_parent_post_id IS NULL AND edit_post_id IS NULL ORDER BY updated_at DESC LIMIT 20"
        );
    }

    #[test]
    fn person_json_projects_meta_row_shape() {
        assert_eq!(
            person_json("u2", "Ada Lovelace", Some("b1")),
            json!({"user_id": "u2", "legal_name": "Ada Lovelace", "branch_id": "b1"})
        );
        assert_eq!(
            person_json("u3", "Grace Hopper", None),
            json!({"user_id": "u3", "legal_name": "Grace Hopper", "branch_id": null})
        );
    }

    #[test]
    fn draft_json_projects_lane15_wire_shape() {
        let row = DraftRow {
            id: "d1".into(),
            body: "hello".into(),
            branch_id: None,
            department_id: Some("dept".into()),
            audience_kind: Some("company".into()),
            audience_id: None,
            participants_json: "[]".into(),
            sources_json: "[]".into(),
            purpose: "update".into(),
            version: 2,
            mentions_json: "[]".into(),
            content_json: None,
            rich_content_json: None,
        };
        let value = draft_json(&row);
        assert_eq!(value.as_object().unwrap().len(), 13);
        assert_eq!(
            value,
            json!({
                "id": "d1",
                "body": "hello",
                "branch_id": null,
                "department_id": "dept",
                "audience_kind": "company",
                "audience_id": null,
                "participants_json": "[]",
                "sources_json": "[]",
                "purpose": "update",
                "version": 2,
                "mentions_json": "[]",
                "content_json": null,
                "rich_content_json": null,
            })
        );
    }

    #[test]
    fn tags_sql_pins_company_and_assignment_binds() {
        assert!(TAGS_SQL.contains("lower(t.tag) LIKE $1"));
        assert!(TAGS_SQL.contains("p.company_id=$2"));
        assert!(TAGS_SQL.contains("a.user_id=$3 AND a.company_id=p.company_id"));
        assert!(TAGS_SQL.contains("a.valid_from<=$4 AND a.valid_until>$5"));
        assert!(TAGS_SQL.ends_with("ORDER BY t.tag LIMIT 12"));
        assert!(!TAGS_SQL.contains('?'));
        assert_eq!(
            MENTION_ACCOUNTS_SQL,
            "SELECT DISTINCT user_id FROM assignments WHERE company_id=$1 AND revoked_at IS NULL AND valid_from<=$2 AND valid_until>$3"
        );
    }
}
