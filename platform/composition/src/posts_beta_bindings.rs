//! Posts beta bindings: composition wires the collaboration beta
//! backend task creator (operations) and AI-draft port (agent) into
//! `PgBetaBackend`. The beta routes stay mounted only through
//! `beta_router`; the dedicated r3 post-task/ai-drafts routers are
//! not mounted beside it.

use crate::operations::StaffWorkFactDelegates;
use erpx_agent_server::public::guided_intake_ports::AiProviderEnv;
use erpx_agent_server::public::social_ai_draft::{
    PgSocialAiDraftPort, SocialAiDraftActor, SocialAiDraftFuture, SocialAiDraftGenerator,
    SocialAiDraftKind, SocialAiDraftOwnerPort, SocialAiDraftPhase, SocialAiStaffPerson,
    SocialAiDraftStatement, provider_failure,
};
use erpx_agent_server::public::transport::{
    AiEndpoint, AiMessage, GeneratedJson, generate_provider_json,
};
use erpx_collaboration_server::public::beta_http::{
    AgentBetaAiDraftPort, AiDraftKind, BetaActor, BetaAiDraftPort, BetaTaskCreator, PgBetaBackend,
    ReadScope, ScopeModes, assemble_snapshot, normalize_comment_ids, read_scope,
    resolve_scope_mode, serialize_sources,
};
use erpx_collaboration_server::public::notification_statement::{
    NotificationStatementInput, plan_values_statement,
};
use erpx_collaboration_server::public::social_ai::{
    check_refs, check_summary, parse_result, system_prompt,
};
use erpx_collaboration_server::public::wf1a7::owner_sql;
use erpx_operations_server::public::staff_tasks::{
    BetaTaskSourceFactory, PgBetaTaskCreator, StaffTaskActor, StaffTaskFactDelegates,
};
use erpx_people_payroll_server::public::staff_facts as people_staff_facts;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, UserId,
};
use erpx_workflow_server::public::commands::{CommandActor, CommandField, WorkAuthority};
use serde_json::{Value, json};
use sqlx::Column as _;
use sqlx::Row as _;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const SHA256_SQL: &str = "SELECT encode(sha256(convert_to($1,'UTF8')),'hex')";

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Translate registry `?` placeholders to sqlx `$n` (beta_pg precedent).
fn renumber(literal: &str) -> String {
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

fn reads_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BETA_READS_UNAVAILABLE",
        "The native beta read is unavailable.",
    )
}

/// Purchase-scope modes from env, mirroring `PgBetaBackend::modes`
/// (the mounted backend pins no modes).
fn scope_modes() -> Result<ScopeModes, BusinessError> {
    let environment = std::env::var("ERPX_ENVIRONMENT").ok();
    let resolve =
        |key: &str| resolve_scope_mode(std::env::var(key).ok().as_deref(), environment.as_deref());
    Ok(ScopeModes {
        work: resolve("ERPX_APPS_PACKAGE_ENFORCEMENT")?,
        project: resolve("ERPX_PROJECTS_PACKAGE_ENFORCEMENT")?,
        pms: resolve("ERPX_PMS_PACKAGE_ENFORCEMENT")?,
    })
}

/// Render one registry kind with the open/enforced scope decision,
/// mirroring `beta_pg::planned` (dummy input, `values_json` binds).
fn planned(kind: &str, values: Vec<Value>) -> Result<(String, Vec<Value>), BusinessError> {
    let scope: ReadScope = read_scope(scope_modes()?)?;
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

/// `BetaTaskSourceFactory` over gateway-authenticated beta actors.
/// The gateway injected and validated the session headers already;
/// see the lane REPORT for the permissions/modules decision.
pub(crate) struct BetaTaskSourceFactoryImpl;

impl BetaTaskSourceFactory for BetaTaskSourceFactoryImpl {
    type Delegates = StaffWorkFactDelegates;

    fn actor(&self, actor: &BetaActor, _now: i64) -> Result<StaffTaskActor, BusinessError> {
        let assignment_id = actor
            .assignment_id
            .clone()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Forbidden,
                    "PERMISSION_REQUIRED",
                    "Your selected role does not grant this permission.",
                )
            })?;
        Ok(StaffTaskActor {
            user_id: actor.user_id.clone(),
            assignment_id,
            company_id: actor.company_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: vec!["records.write".to_owned()],
            modules: vec!["operations".to_owned()],
            expires_at: i64::MAX,
        })
    }

    fn delegates(&self, actor: &StaffTaskActor, now: i64) -> Self::Delegates {
        StaffWorkFactDelegates {
            now,
            actor_user_id: actor.user_id.clone(),
            actor_assignment_id: actor.assignment_id.clone(),
            actor_company_id: actor.company_id.clone(),
        }
    }
}

/// Thin `SocialAiDraftGenerator` over the composition transport.
/// A fresh `AiTransport` per call matches the `ComposedAiProvider`
/// precedent; reserve/finish read the clock inside the transport.
pub(crate) struct TransportSocialAiDraftGenerator {
    pool: DatabasePool,
}

fn transport_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => provider_failure(),
    }
}

impl SocialAiDraftGenerator for TransportSocialAiDraftGenerator {
    fn generate<'a>(
        &'a self,
        endpoint: &'a AiEndpoint,
        messages: &'a [AiMessage],
        max_tokens: i64,
    ) -> SocialAiDraftFuture<'a, GeneratedJson> {
        Box::pin(async move {
            let mut transport = crate::agent_ai_transport::AiTransport::new(self.pool.clone())
                .map_err(|_| provider_failure())?;
            generate_provider_json(&mut transport, endpoint, messages, max_tokens)
                .await
                .map_err(transport_error)
        })
    }
}

// Retained guard conditions, byte-identical to the workflow owner
// consts in `adapters/command_guards.rs` (leading promotion noted in
// the lane REPORT). Agent asserts execute them as `SELECT (<sql>)`.
const WORK_CONTEXT_CONDITION: &str = "EXISTS(SELECT 1 FROM active_work_contexts WHERE session_id=? AND company_id=? AND user_id=? AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
const ASSIGNMENT_VERSION_CONDITION: &str = concat!(
    "EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=? AND a.user_id=? AND a.role=? AND a.company_id=?\n",
    "         AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n",
    "         AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?))\n",
    "         AND EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) c WHERE c.id=a.company_id AND c.status='active')\n",
    "         AND (a.scope_kind='holding' OR EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.status='active'\n",
    "           AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) b WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active')))))"
);

fn json_text(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// TS stored actor context in retained key order:
/// `{assignmentId, role, authority:{sessionId, revision, assignmentVersion}}`.
fn actor_json_text(
    assignment_id: &str,
    role: &str,
    session_id: &str,
    revision: i64,
    assignment_version: i64,
) -> String {
    format!(
        "{{\"assignmentId\":{},\"role\":{},\"authority\":{{\"sessionId\":{},\"revision\":{},\"assignmentVersion\":{}}}}}",
        json_text(assignment_id),
        json_text(role),
        json_text(session_id),
        revision,
        assignment_version,
    )
}

fn context_key(actor: &SocialAiDraftActor) -> String {
    format!(
        "{}\n{}\n{}",
        actor.company_id,
        actor.user_id,
        actor.assignment_id.as_deref().unwrap_or_default()
    )
}

#[derive(Clone)]
struct CachedContext {
    command_actor: CommandActor,
    actor_json: String,
}

const CONTEXT_CACHE_LIMIT: usize = 1024;

/// `SocialAiDraftOwnerPort` over the Holding pool. Resolved work
/// contexts are cached by `actor_context_json` because the sync guard
/// methods need the same `CommandActor` the async resolver built.
pub(crate) struct PostsSocialAiDraftOwner {
    pool: DatabasePool,
    contexts: Mutex<HashMap<String, CachedContext>>,
}

impl PostsSocialAiDraftOwner {
    pub(crate) fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            contexts: Mutex::new(HashMap::new()),
        }
    }

    fn cached(&self, actor: &SocialAiDraftActor) -> Option<CachedContext> {
        self.contexts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&context_key(actor))
            .cloned()
    }

    async fn planned_rows(
        &self,
        kind: &str,
        values: Vec<Value>,
    ) -> Result<Vec<Value>, BusinessError> {
        let (sql, values) = planned(kind, values)?;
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
            .map_err(|_| provider_failure())?;
        Ok(rows.iter().map(row_value).collect())
    }

    async fn resolve_context(
        &self,
        actor: &SocialAiDraftActor,
    ) -> Result<CachedContext, BusinessError> {
        let assignment_id = actor
            .assignment_id
            .clone()
            .filter(|value| !value.is_empty())
            .ok_or_else(provider_failure)?;
        let now = now_ms();
        let mut connection = self
            .pool
            .raw()
            .acquire()
            .await
            .map_err(|_| provider_failure())?;
        let context_row = sqlx::query(
            "SELECT session_id,revision::bigint,assignment_version::bigint FROM active_work_contexts WHERE company_id=$1 AND user_id=$2 AND assignment_id=$3 AND expires_at>$4 ORDER BY updated_at DESC LIMIT 1",
        )
        .bind(actor.company_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(assignment_id.as_str())
        .bind(now)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| provider_failure())?
        .ok_or_else(provider_failure)?;
        let assignment_row = sqlx::query(
            "SELECT role::text,version::bigint,scope_kind,scope_node_id FROM assignments WHERE id=$1 AND company_id=$2 AND user_id=$3",
        )
        .bind(assignment_id.as_str())
        .bind(actor.company_id.as_str())
        .bind(actor.user_id.as_str())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| provider_failure())?
        .ok_or_else(provider_failure)?;
        let session_id: String = context_row.try_get(0).map_err(|_| provider_failure())?;
        let revision: i64 = context_row.try_get(1).map_err(|_| provider_failure())?;
        let assignment_version: i64 = context_row.try_get(2).map_err(|_| provider_failure())?;
        let role: String = assignment_row.try_get(0).map_err(|_| provider_failure())?;
        let scope_kind: String = assignment_row.try_get(2).map_err(|_| provider_failure())?;
        let scope_node_id: Option<String> =
            assignment_row.try_get(3).map_err(|_| provider_failure())?;
        let branch_field = |actor_branch: &Option<String>| match scope_kind.as_str() {
            "branch" => match &scope_node_id {
                Some(node) => CommandField::Value(node.clone()),
                None => CommandField::Null,
            },
            _ => match actor_branch {
                Some(branch) if !branch.is_empty() => CommandField::Value(branch.clone()),
                _ => CommandField::Null,
            },
        };
        let department_field = match scope_kind.as_str() {
            "department" => match &scope_node_id {
                Some(node) => CommandField::Value(node.clone()),
                None => CommandField::Null,
            },
            _ => CommandField::Null,
        };
        let command_actor = CommandActor {
            user_id: UserId::new(actor.user_id.clone())?,
            assignment_id: AssignmentId::new(assignment_id.clone())?,
            role: role.clone(),
            company_id: CompanyId::new(actor.company_id.clone())?,
            branch_id: branch_field(&actor.branch_id),
            department_id: department_field,
            authority: CommandField::Value(WorkAuthority {
                session_id: session_id.clone(),
                revision,
                assignment_version,
            }),
            iam: CommandField::Omitted,
            assignment_scope_kind: scope_kind,
            assignment_scope_node_id: scope_node_id,
        };
        Ok(CachedContext {
            actor_json: actor_json_text(
                &assignment_id,
                &role,
                &session_id,
                revision,
                assignment_version,
            ),
            command_actor,
        })
    }
}

fn field_value(field: &CommandField<String>) -> Value {
    match field {
        CommandField::Value(value) => json!(value),
        CommandField::Omitted | CommandField::Null => Value::Null,
    }
}

fn collab_kind(kind: SocialAiDraftKind) -> AiDraftKind {
    match kind {
        SocialAiDraftKind::Summary => AiDraftKind::Summary,
        SocialAiDraftKind::Task => AiDraftKind::Task,
    }
}

impl SocialAiDraftOwnerPort for PostsSocialAiDraftOwner {
    fn actor_context_json<'a>(
        &'a self,
        actor: &'a SocialAiDraftActor,
    ) -> SocialAiDraftFuture<'a, String> {
        Box::pin(async move {
            let resolved = self.resolve_context(actor).await?;
            let mut contexts = self
                .contexts
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if contexts.len() >= CONTEXT_CACHE_LIMIT {
                contexts.clear();
            }
            let actor_json = resolved.actor_json.clone();
            contexts.insert(context_key(actor), resolved);
            Ok(actor_json)
        })
    }

    fn staff_people<'a>(
        &'a self,
        company_id: &'a str,
    ) -> SocialAiDraftFuture<'a, Vec<SocialAiStaffPerson>> {
        Box::pin(async move {
            let mut connection = self
                .pool
                .raw()
                .acquire()
                .await
                .map_err(|_| provider_failure())?;
            let facts = people_staff_facts::staff_people(&mut connection, company_id).await?;
            Ok(facts
                .into_iter()
                .map(|fact| SocialAiStaffPerson {
                    user_id: fact.user_id,
                    legal_name: fact.legal_name,
                })
                .collect())
        })
    }

    fn phase_statements(
        &self,
        actor: &SocialAiDraftActor,
        phase: SocialAiDraftPhase,
        draft_id: &str,
        post_id: &str,
        _source_hash: &str,
        _provider_json: Option<&str>,
    ) -> Vec<SocialAiDraftStatement> {
        let mut statements = Vec::new();
        if let Ok((sql, values)) = planned("collaboration_lock_work_social_sources", Vec::new()) {
            statements.push(SocialAiDraftStatement::new(sql, values));
        }
        if phase == SocialAiDraftPhase::Reserve
            && let Some(cached) = self.cached(actor)
            && let Some(sql) = owner_sql("ai_draft_actor_backfill")
        {
            statements.push(SocialAiDraftStatement::new(
                renumber(sql),
                vec![
                    json!(cached.actor_json),
                    json!(draft_id),
                    json!(actor.user_id),
                    json!(post_id),
                ],
            ));
        }
        statements
    }

    fn context_guards(
        &self,
        actor: &SocialAiDraftActor,
        _draft_id: &str,
    ) -> Vec<SocialAiDraftStatement> {
        let Some(cached) = self.cached(actor) else {
            return vec![SocialAiDraftStatement::new("FALSE", Vec::new())];
        };
        let command = &cached.command_actor;
        let CommandField::Value(authority) = &command.authority else {
            return vec![SocialAiDraftStatement::new("FALSE", Vec::new())];
        };
        vec![
            SocialAiDraftStatement::new(
                renumber(WORK_CONTEXT_CONDITION),
                vec![
                    json!(authority.session_id),
                    json!(command.company_id.as_str()),
                    json!(command.user_id.as_str()),
                    json!(command.assignment_id.as_str()),
                    json!(authority.revision),
                    json!(authority.assignment_version),
                ],
            ),
            SocialAiDraftStatement::new(
                renumber(ASSIGNMENT_VERSION_CONDITION),
                vec![
                    json!(command.assignment_id.as_str()),
                    json!(authority.assignment_version),
                    json!(command.user_id.as_str()),
                    json!(command.role),
                    json!(command.company_id.as_str()),
                    field_value(&command.branch_id),
                    field_value(&command.department_id),
                ],
            ),
        ]
    }

    fn source_guard(
        &self,
        _draft_id: &str,
        post: &Value,
        user_id: &str,
        _label: &'static str,
    ) -> SocialAiDraftStatement {
        let now = now_ms();
        let values = vec![
            post.get("id").cloned().unwrap_or(Value::Null),
            post.get("company_id").cloned().unwrap_or(Value::Null),
            post.get("version").cloned().unwrap_or(Value::Null),
            json!(user_id),
            json!(now),
            json!(now),
        ];
        match planned("social_source_published_guard", values) {
            Ok((sql, values)) => SocialAiDraftStatement::new(sql, values),
            Err(_) => SocialAiDraftStatement::new("FALSE", Vec::new()),
        }
    }

    fn clear_assertions(&self, _company_id: &str, draft_id: &str) -> SocialAiDraftStatement {
        match planned("workflow_command_assertion_clear", vec![json!(draft_id)]) {
            Ok((sql, values)) => SocialAiDraftStatement::new(sql, values),
            Err(_) => SocialAiDraftStatement::new(
                renumber("DELETE FROM command_assertions WHERE command_id=?"),
                vec![json!(draft_id)],
            ),
        }
    }

    fn draft_statement(&self, kind: &str, values: Vec<Value>) -> SocialAiDraftStatement {
        match owner_sql(kind) {
            Some(sql) => SocialAiDraftStatement::new(renumber(sql), values),
            None => SocialAiDraftStatement::new("SELECT NULL WHERE FALSE", values),
        }
    }

    fn snapshot_hash<'a>(
        &'a self,
        actor: &'a SocialAiDraftActor,
        post_id: &'a str,
        comment_ids: &'a [String],
    ) -> SocialAiDraftFuture<'a, String> {
        Box::pin(async move {
            let now = now_ms();
            let (kind, values) = match &actor.assignment_id {
                Some(assignment) if !assignment.is_empty() => (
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
                _ => (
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
            let post = self
                .planned_rows(kind, values)
                .await?
                .into_iter()
                .next()
                .ok_or_else(provider_failure)?;
            // Linked/count/cap validation in retained order (the
            // linked check precedes normalization, as in beta_pg).
            assemble_snapshot(post.clone(), Vec::new(), &[], String::new())
                .map_err(|_| provider_failure())?;
            let ids = normalize_comment_ids(comment_ids).map_err(|_| provider_failure())?;
            let comments = if ids.is_empty() {
                Vec::new()
            } else {
                let ids_json = serde_json::to_string(&ids).map_err(|_| provider_failure())?;
                self.planned_rows(
                    "social_source_selected_comments",
                    vec![json!(post_id), json!(ids_json)],
                )
                .await?
            };
            assemble_snapshot(post.clone(), comments.clone(), &ids, String::new())
                .map_err(|_| provider_failure())?;
            let serialized = serialize_sources(&post, &comments);
            let hash: String = sqlx::query_scalar(sqlx::AssertSqlSafe(SHA256_SQL))
                .bind(serialized.as_str())
                .fetch_one(self.pool.raw())
                .await
                .map_err(|_| provider_failure())?;
            Ok(hash)
        })
    }

    fn social_output_prompt(&self) -> String {
        system_prompt()
    }

    fn validate_result(
        &self,
        kind: SocialAiDraftKind,
        result: &Value,
        source_ids: &[String],
        roster_ids: &[String],
    ) -> Result<Value, BusinessError> {
        let parsed = parse_result(result)?;
        check_refs(&parsed, source_ids, roster_ids)?;
        check_summary(collab_kind(kind), &parsed)?;
        serde_json::to_value(&parsed).map_err(|_| provider_failure())
    }
}

/// Bound beta backend for one Holding pool (see module docs).
pub(crate) fn beta_backend(pool: DatabasePool, env: AiProviderEnv) -> PgBetaBackend {
    let task_creator: Arc<dyn BetaTaskCreator> = Arc::new(PgBetaTaskCreator::new(
        pool.clone(),
        BetaTaskSourceFactoryImpl,
    ));
    let generator: Arc<dyn SocialAiDraftGenerator> =
        Arc::new(TransportSocialAiDraftGenerator { pool: pool.clone() });
    let owner: Arc<dyn SocialAiDraftOwnerPort> =
        Arc::new(PostsSocialAiDraftOwner::new(pool.clone()));
    let agent_port = Arc::new(PgSocialAiDraftPort::new(
        pool.clone(),
        env,
        crate::agent_ai_providers::credential_keys_from_environment(),
        generator,
        owner,
    ));
    let ai_port: Arc<dyn BetaAiDraftPort> = Arc::new(AgentBetaAiDraftPort::new(agent_port));
    PgBetaBackend::with_task_creator(pool, task_creator).ai_port(ai_port)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beta_actor() -> BetaActor {
        BetaActor {
            company_id: "c1".to_owned(),
            user_id: "u1".to_owned(),
            assignment_id: Some("a1".to_owned()),
            branch_id: Some("b1".to_owned()),
            department_id: Some("d1".to_owned()),
        }
    }

    #[test]
    fn factory_actor_maps_gateway_facts() {
        let actor = BetaTaskSourceFactoryImpl
            .actor(&beta_actor(), 100)
            .expect("actor");
        assert_eq!(actor.user_id, "u1");
        assert_eq!(actor.assignment_id, "a1");
        assert_eq!(actor.company_id, "c1");
        assert_eq!(actor.branch_id.as_deref(), Some("b1"));
        assert_eq!(actor.department_id.as_deref(), Some("d1"));
        assert_eq!(actor.permissions, vec!["records.write".to_owned()]);
        assert_eq!(actor.modules, vec!["operations".to_owned()]);
        actor.require_write(100).expect("write gate");
        let delegates = BetaTaskSourceFactoryImpl.delegates(&actor, 100);
        assert_eq!(delegates.now, 100);
        assert_eq!(delegates.actor_user_id, "u1");
        assert_eq!(delegates.actor_assignment_id, "a1");
        assert_eq!(delegates.actor_company_id, "c1");
    }

    #[test]
    fn factory_actor_without_assignment_fails_closed() {
        let mut actor = beta_actor();
        actor.assignment_id = None;
        let error = BetaTaskSourceFactoryImpl
            .actor(&actor, 100)
            .expect_err("no assignment");
        assert_eq!(error.code, "PERMISSION_REQUIRED");
    }

    #[test]
    fn actor_json_keeps_ts_key_order() {
        assert_eq!(
            actor_json_text("a1", "staff", "s1", 2, 3),
            "{\"assignmentId\":\"a1\",\"role\":\"staff\",\"authority\":{\"sessionId\":\"s1\",\"revision\":2,\"assignmentVersion\":3}}"
        );
    }

    fn test_owner() -> PostsSocialAiDraftOwner {
        let config = erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
            "postgres://erpx@localhost:5432/erpx_test_unused",
        )
        .expect("config");
        let pool = erpx_platform_runtime_server::public::postgres::connect_pool_lazy(
            &config,
            erpx_platform_runtime_server::public::postgres::PoolLimits::default(),
        )
        .expect("pool");
        PostsSocialAiDraftOwner::new(pool)
    }

    #[tokio::test]
    async fn validate_result_applies_schema_refs_and_summary_rule() {
        let owner = test_owner();
        let task = json!({
            "summary": "Two updates.",
            "title": "Follow up",
            "description": "Call.",
            "assigneeUserId": "u1",
            "reviewerUserId": null,
            "dueAt": null,
            "missing": [],
            "citations": ["p1"]
        });
        let ok = owner
            .validate_result(
                SocialAiDraftKind::Task,
                &task,
                &["p1".to_owned()],
                &["u1".to_owned()],
            )
            .expect("valid task result");
        assert_eq!(ok["title"], "Follow up");
        // Summary kind with task fields, unknown citation, off-roster
        // assignee and unknown keys all answer the provider shape.
        for (kind, result, sources, roster) in [
            (
                SocialAiDraftKind::Summary,
                task.clone(),
                vec!["p1".to_owned()],
                vec!["u1".to_owned()],
            ),
            (
                SocialAiDraftKind::Task,
                json!({"summary":"x","title":null,"description":null,"assigneeUserId":null,"reviewerUserId":null,"dueAt":null,"missing":[],"citations":["nope"]}),
                vec!["p1".to_owned()],
                vec!["u1".to_owned()],
            ),
            (
                SocialAiDraftKind::Task,
                {
                    let mut bad = task.clone();
                    bad["extra"] = json!(1);
                    bad
                },
                vec!["p1".to_owned()],
                vec!["u1".to_owned()],
            ),
        ] {
            let error = owner
                .validate_result(kind, &result, &sources, &roster)
                .expect_err("invalid result");
            assert_eq!(error.code, "AI_UNAVAILABLE");
        }
    }

    #[tokio::test]
    async fn draft_statement_renders_owner_sql() {
        let owner = test_owner();
        let statement = owner.draft_statement(
            erpx_agent_server::public::social_ai_draft::AI_DRAFT_FINISH,
            vec![json!("{}"), json!("d1")],
        );
        assert_eq!(
            statement.sql,
            "UPDATE social_ai_drafts SET result_json=$1,state='ready' WHERE id=$2"
        );
        let cached = owner.cached(&SocialAiDraftActor::new(
            "c1",
            "u1",
            Some("a1".to_owned()),
            None,
        ));
        assert!(cached.is_none());
        let guards = owner.context_guards(
            &SocialAiDraftActor::new("c1", "u1", Some("a1".to_owned()), None),
            "d1",
        );
        assert_eq!(guards[0].sql, "FALSE");
    }
}
