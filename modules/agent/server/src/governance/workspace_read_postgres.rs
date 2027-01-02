//! PostgreSQL adapter for the native Agent workspace/evidence reads. Rows are
//! rendered by PostgreSQL itself with `row_to_json`, so column names and JSON
//! types stay identical to the retained reader; the application layer applies
//! privacy and performs the final validation. No write authority is present.
use crate::governance::application_governance::AgentActor;
use crate::governance::workspace_read::{AgentWorkspaceReadPorts, WorkspaceReadFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::commands::{CommandField, WorkAuthority};
use serde_json::Value;
use sqlx::{PgConnection, Row};

type Error = BusinessError;

const AGENTS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.updated_at DESC,t.id ASC), '[]'::jsonb) FROM (SELECT id,company_id,name,purpose,status,created_by,reviewed_by,version,created_at,updated_at FROM agent_catalog WHERE company_id=$1) t";
const VERSIONS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.created_at DESC,t.id ASC), '[]'::jsonb) FROM (SELECT v.id,v.agent_id,v.version_number,v.prompt,v.allowed_sources_json,v.prohibited_actions_json,v.status,v.created_by,v.reviewed_by,v.version,v.created_at,v.updated_at,a.name agent_name FROM agent_versions v JOIN agent_catalog a ON a.id=v.agent_id WHERE a.company_id=$1) t";
const POOLS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.name), '[]'::jsonb) FROM (SELECT id,company_id,name,status,created_by,version,created_at,updated_at FROM agent_pools WHERE company_id=$1) t";
const ASSIGNMENTS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.updated_at DESC,t.id ASC), '[]'::jsonb) FROM (SELECT x.id,x.company_id,x.agent_version_id,x.pool_id,x.user_id,x.scope_path,x.status,x.created_by,x.revoked_by,x.version,x.created_at,x.updated_at,v.version_number,a.name agent_name FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id JOIN agent_catalog a ON a.id=v.agent_id WHERE x.company_id=$1 AND a.company_id=$1) t";
const INVOCATIONS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.created_at DESC,t.id ASC), '[]'::jsonb) FROM (SELECT e.id,e.turn_id,e.company_id,e.user_id,e.agent_version_id,e.question_digest,e.sources_digest,e.outcome,e.input_tokens,e.output_tokens,e.error,e.created_at FROM ai_invocation_evidence e LEFT JOIN agent_versions v ON v.id=e.agent_version_id LEFT JOIN agent_catalog a ON a.id=v.agent_id WHERE e.company_id=$1 AND (e.agent_version_id IS NULL OR a.company_id=$1) ORDER BY e.created_at DESC,e.id ASC LIMIT 50) t";
const PEOPLE: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.name,t.id), '[]'::jsonb) FROM (SELECT DISTINCT x.user_id id,COALESCE(p.legal_name,x.user_id) name FROM assignments x LEFT JOIN hr_people p ON p.company_id=x.company_id AND p.user_id=x.user_id AND p.merged_into_id IS NULL WHERE x.company_id=$1 AND iam_assignment_active(x.id,$2) AND iam_principal_active(x.user_id,x.company_id,$3) ORDER BY 2) t";
const MEMBERS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.pool_id,t.user_id), '[]'::jsonb) FROM (SELECT m.id,m.pool_id,m.user_id,m.created_by,m.created_at,m.revoked_at,m.version FROM agent_pool_members m JOIN agent_pools p ON p.id=m.pool_id WHERE p.company_id=$1) t";
const POOL_HISTORY: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.created_at DESC,t.id ASC), '[]'::jsonb) FROM (SELECT r.id,r.pool_id,r.version,r.members_json,r.reason,r.created_by,r.created_at FROM agent_pool_revisions r JOIN agent_pools p ON p.id=r.pool_id WHERE p.company_id=$1) t";
const SESSIONS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.updated_at DESC,t.id ASC), '[]'::jsonb) FROM (SELECT s.id,s.company_id,s.user_id,s.assignment_id,s.conversation_key,s.generation,s.created_at,c.status,c.expires_at,c.legal_hold,c.hold_reason,c.version,c.last_used_at,c.updated_at FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.company_id=$1 AND (s.user_id=$2 OR $3) ORDER BY c.updated_at DESC,s.id ASC LIMIT 100) t";
const INVOCATION: &str = "SELECT row_to_json(t) FROM (SELECT e.id,e.turn_id,e.company_id,e.user_id,e.agent_version_id,e.question_digest,e.sources_digest,e.outcome,e.input_tokens,e.output_tokens,e.error,e.created_at FROM ai_invocation_evidence e LEFT JOIN agent_versions v ON v.id=e.agent_version_id LEFT JOIN agent_catalog a ON a.id=v.agent_id WHERE e.company_id=$1 AND (e.agent_version_id IS NULL OR a.company_id=$1) AND e.id=$2) t LIMIT 1";
const SESSION: &str = "SELECT row_to_json(t) FROM (SELECT s.id,s.company_id,s.user_id,s.assignment_id,s.conversation_key,s.generation,s.created_at,c.status,c.expires_at,c.legal_hold,c.hold_reason,c.version,c.last_used_at,c.updated_at FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.company_id=$1 AND s.id=$2 AND (s.user_id=$3 OR $4)) t LIMIT 1";
const ACTOR: &str = "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.company_id=$3 AND g.version=$5 AND iam_assignment_active(g.id,$4) AND iam_principal_active(g.user_id,g.company_id,$4) AND g.role=$8 AND iam_role_allows(g.role,g.company_id,$9) AND (NOT $10 OR iam_role_allows(g.role,g.company_id,$11)) AND EXISTS(SELECT 1 FROM active_work_contexts w WHERE w.session_id=$6 AND w.company_id=$3 AND w.user_id=$2 AND w.assignment_id=g.id AND w.revision=$7 AND w.assignment_version=g.version AND w.expires_at>$4))";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AGENT_WORKSPACE_READ_UNAVAILABLE",
        "The Agent workspace read is unavailable.",
    )
}

fn authorized(actor: &AgentActor, company: &str) -> Result<(), Error> {
    if actor.require_agent_module().is_err() || company.is_empty() || company != actor.company_id() {
        return Err(unavailable());
    }
    Ok(())
}

fn authorized_user(
    actor: &AgentActor,
    company: &str,
    user: &str,
    manage: bool,
) -> Result<(), Error> {
    authorized(actor, company)?;
    if user != actor.user_id() || manage != actor.can_manage() {
        return Err(unavailable());
    }
    Ok(())
}

fn grant(actor: &AgentActor) -> Result<&WorkAuthority, Error> {
    match &actor.command.authority {
        CommandField::Value(authority) => Ok(authority),
        _ => Err(unavailable()),
    }
}

fn scoped_now(requested: i64, committed: i64) -> Result<i64, Error> {
    if requested != committed {
        return Err(unavailable());
    }
    Ok(committed)
}

fn rows(value: Value) -> Vec<Value> {
    match value {
        Value::Array(items) => items,
        _ => vec![],
    }
}

/// One bounded read unit. Every read is bound to the actor's Company and user;
/// the caller supplies the connection and the committed clock.
pub struct PgAgentWorkspaceRead<'c> {
    connection: &'c mut PgConnection,
    actor: &'c AgentActor,
    now: i64,
}

impl<'c> PgAgentWorkspaceRead<'c> {
    pub fn new(connection: &'c mut PgConnection, actor: &'c AgentActor, now: i64) -> Self {
        Self {
            connection,
            actor,
            now,
        }
    }

    async fn require_current(&mut self, company: &str, manage: bool) -> Result<(), Error> {
        let authority = grant(self.actor)?;
        let current: bool = sqlx::query_scalar::<_, bool>(ACTOR)
            .bind(self.actor.assignment_id())
            .bind(self.actor.user_id())
            .bind(company)
            .bind(self.now)
            .bind(authority.assignment_version)
            .bind(&authority.session_id)
            .bind(authority.revision)
            .bind(self.actor.command.role.as_str())
            .bind("records.read")
            .bind(manage)
            .bind("ai.manage")
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        if current {
            Ok(())
        } else {
            Err(unavailable())
        }
    }
}

impl AgentWorkspaceReadPorts for PgAgentWorkspaceRead<'_> {
    type Error = Error;

    fn actor(&self) -> &AgentActor {
        self.actor
    }
    fn now(&self) -> i64 {
        self.now
    }

    fn agents<'a>(&'a mut self, company: &'a str) -> WorkspaceReadFuture<'a, Vec<Value>, Error> {
        Box::pin(async move {
            authorized(self.actor, company)?;
            self.require_current(company, false).await?;
            let value = sqlx::query(AGENTS)
                .bind(company)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .try_get::<Value, _>(0)
                .map_err(|_| unavailable())?;
            Ok(rows(value))
        })
    }

    fn versions<'a>(&'a mut self, company: &'a str) -> WorkspaceReadFuture<'a, Vec<Value>, Error> {
        Box::pin(async move {
            authorized(self.actor, company)?;
            self.require_current(company, false).await?;
            let value = sqlx::query(VERSIONS)
                .bind(company)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .try_get::<Value, _>(0)
                .map_err(|_| unavailable())?;
            Ok(rows(value))
        })
    }

    fn pools<'a>(&'a mut self, company: &'a str) -> WorkspaceReadFuture<'a, Vec<Value>, Error> {
        Box::pin(async move {
            authorized(self.actor, company)?;
            self.require_current(company, false).await?;
            let value = sqlx::query(POOLS)
                .bind(company)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .try_get::<Value, _>(0)
                .map_err(|_| unavailable())?;
            Ok(rows(value))
        })
    }

    fn assignments<'a>(
        &'a mut self,
        company: &'a str,
    ) -> WorkspaceReadFuture<'a, Vec<Value>, Error> {
        Box::pin(async move {
            authorized(self.actor, company)?;
            self.require_current(company, false).await?;
            let value = sqlx::query(ASSIGNMENTS)
                .bind(company)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .try_get::<Value, _>(0)
                .map_err(|_| unavailable())?;
            Ok(rows(value))
        })
    }

    fn invocations<'a>(
        &'a mut self,
        company: &'a str,
    ) -> WorkspaceReadFuture<'a, Vec<Value>, Error> {
        Box::pin(async move {
            authorized(self.actor, company)?;
            self.require_current(company, false).await?;
            let value = sqlx::query(INVOCATIONS)
                .bind(company)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .try_get::<Value, _>(0)
                .map_err(|_| unavailable())?;
            Ok(rows(value))
        })
    }

    fn people<'a>(
        &'a mut self,
        company: &'a str,
        now: i64,
    ) -> WorkspaceReadFuture<'a, Vec<Value>, Error> {
        Box::pin(async move {
            authorized(self.actor, company)?;
            let now = scoped_now(now, self.now)?;
            self.require_current(company, false).await?;
            let value = sqlx::query(PEOPLE)
                .bind(company)
                .bind(now)
                .bind(now)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .try_get::<Value, _>(0)
                .map_err(|_| unavailable())?;
            Ok(rows(value))
        })
    }

    fn members<'a>(&'a mut self, company: &'a str) -> WorkspaceReadFuture<'a, Vec<Value>, Error> {
        Box::pin(async move {
            authorized(self.actor, company)?;
            self.require_current(company, false).await?;
            let value = sqlx::query(MEMBERS)
                .bind(company)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .try_get::<Value, _>(0)
                .map_err(|_| unavailable())?;
            Ok(rows(value))
        })
    }

    fn pool_history<'a>(
        &'a mut self,
        company: &'a str,
    ) -> WorkspaceReadFuture<'a, Vec<Value>, Error> {
        Box::pin(async move {
            authorized(self.actor, company)?;
            self.require_current(company, false).await?;
            let value = sqlx::query(POOL_HISTORY)
                .bind(company)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .try_get::<Value, _>(0)
                .map_err(|_| unavailable())?;
            Ok(rows(value))
        })
    }

    fn sessions<'a>(
        &'a mut self,
        company: &'a str,
        user: &'a str,
        manage: bool,
    ) -> WorkspaceReadFuture<'a, Vec<Value>, Error> {
        Box::pin(async move {
            authorized_user(self.actor, company, user, manage)?;
            self.require_current(company, manage).await?;
            let value = sqlx::query(SESSIONS)
                .bind(company)
                .bind(user)
                .bind(manage)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .try_get::<Value, _>(0)
                .map_err(|_| unavailable())?;
            Ok(rows(value))
        })
    }

    fn invocation<'a>(
        &'a mut self,
        company: &'a str,
        id: &'a str,
    ) -> WorkspaceReadFuture<'a, Option<Value>, Error> {
        Box::pin(async move {
            authorized(self.actor, company)?;
            self.require_current(company, false).await?;
            sqlx::query(INVOCATION)
                .bind(company)
                .bind(id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .map(|row| row.try_get::<Value, _>(0))
                .transpose()
                .map_err(|_| unavailable())
        })
    }

    fn session<'a>(
        &'a mut self,
        company: &'a str,
        id: &'a str,
        user: &'a str,
        manage: bool,
    ) -> WorkspaceReadFuture<'a, Option<Value>, Error> {
        Box::pin(async move {
            authorized_user(self.actor, company, user, manage)?;
            self.require_current(company, manage).await?;
            sqlx::query(SESSION)
                .bind(company)
                .bind(id)
                .bind(user)
                .bind(manage)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .map(|row| row.try_get::<Value, _>(0))
                .transpose()
                .map_err(|_| unavailable())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};
    use erpx_workflow_server::public::commands::{
        CommandActor, CommandField, CommandJson, WorkAuthority,
    };

    fn actor(modules: Vec<String>, permissions: Vec<String>) -> AgentActor {
        AgentActor::new(
            "holding",
            CommandActor {
                user_id: UserId::new("user").unwrap(),
                assignment_id: AssignmentId::new("assignment").unwrap(),
                role: "holding_owner".into(),
                company_id: CompanyId::new("company").unwrap(),
                branch_id: CommandField::Omitted,
                department_id: CommandField::Omitted,
                authority: CommandField::Value(WorkAuthority {
                    session_id: "session".into(),
                    revision: 1,
                    assignment_version: 1,
                }),
                iam: CommandField::Value(
                    CommandJson::parse(
                        r#"{"roleRevision":1,"identityVersion":1,"permissions":[],"grantablePermissions":[],"principalId":"principal","personId":null,"personUserIds":[],"freshUntil":null}"#,
                    )
                    .unwrap(),
                ),
                assignment_scope_kind: "holding".into(),
                assignment_scope_node_id: None,
            },
            modules,
            permissions,
        )
    }

    fn at(query: &str, needle: &str) -> usize {
        query.find(needle).expect(needle)
    }

    #[test]
    fn authorization_precedes_limit_dedup_and_aggregation() {
        for query in [
            AGENTS,
            VERSIONS,
            POOLS,
            ASSIGNMENTS,
            INVOCATIONS,
            PEOPLE,
            MEMBERS,
            POOL_HISTORY,
            SESSIONS,
            INVOCATION,
            SESSION,
        ] {
            assert!(query.contains("company_id=$1"), "{query}");
            assert!(!query.contains(';'), "{query}");
            assert!(!query.to_lowercase().contains("count("), "{query}");
            assert!(!query.to_uppercase().contains("OFFSET"), "{query}");
        }
        assert!(at(INVOCATIONS, "company_id=$1") < at(INVOCATIONS, "LIMIT 50"));
        assert!(!INVOCATIONS.contains("SELECT *"), "{INVOCATIONS}");
        for field in [
            "session_id",
            "authority_snapshot_json",
            "provider_snapshot_json",
            "governance_snapshot_json",
        ] {
            assert!(!INVOCATIONS.contains(field), "{INVOCATIONS}");
            assert!(!INVOCATION.contains(field), "{INVOCATION}");
        }
        for field in [
            "turn_id",
            "company_id",
            "user_id",
            "agent_version_id",
            "question_digest",
            "sources_digest",
            "outcome",
            "input_tokens",
            "output_tokens",
            "error",
            "created_at",
        ] {
            assert!(INVOCATIONS.contains(field), "{INVOCATIONS}");
            assert!(INVOCATION.contains(field), "{INVOCATION}");
        }
        assert!(at(INVOCATIONS, "question_digest") < at(INVOCATIONS, "LIMIT 50"));
        assert!(at(SESSIONS, "(s.user_id=$2 OR $3)") < at(SESSIONS, "LIMIT 100"));
        assert!(at(SESSION, "(s.user_id=$3 OR $4)") < at(SESSION, "LIMIT 1"));
        assert!(at(INVOCATION, "company_id=$1") < at(INVOCATION, "LIMIT 1"));
        assert!(at(INVOCATION, "id=$2") < at(INVOCATION, "LIMIT 1"));
        assert!(at(PEOPLE, "company_id=$1") < at(PEOPLE, "iam_assignment_active(x.id,$2)"));
        assert!(
            at(PEOPLE, "company_id=$1")
                < at(PEOPLE, "iam_principal_active(x.user_id,x.company_id,$3)")
        );
        assert!(at(PEOPLE, "DISTINCT") < at(PEOPLE, "ORDER BY 2"));
        assert!(
            at(PEOPLE, "iam_assignment_active(x.id,$2)") < at(PEOPLE, "ORDER BY 2")
        );
        assert!(
            at(PEOPLE, "iam_principal_active(x.user_id,x.company_id,$3)")
                < at(PEOPLE, "ORDER BY 2")
        );
        assert!(at(SESSIONS, "s.company_id=$1") < at(SESSIONS, "LIMIT 100"));
        assert!(at(ASSIGNMENTS, "x.company_id=$1") < at(ASSIGNMENTS, "a.company_id=$1"));
        assert!(at(PEOPLE, "p.company_id=x.company_id") < at(PEOPLE, "ORDER BY 2"));
    }

    #[test]
    fn tenant_and_record_policy_precede_deterministic_pagination() {
        assert!(at(INVOCATIONS, "company_id=$1") < at(INVOCATIONS, "ORDER BY e.created_at DESC,e.id ASC"));
        assert!(at(INVOCATIONS, "ORDER BY e.created_at DESC,e.id ASC") < at(INVOCATIONS, "LIMIT 50"));
        assert!(INVOCATIONS.contains("ORDER BY t.created_at DESC,t.id ASC"), "{INVOCATIONS}");
        assert!(at(SESSIONS, "s.company_id=$1") < at(SESSIONS, "(s.user_id=$2 OR $3)"));
        assert!(at(SESSIONS, "(s.user_id=$2 OR $3)") < at(SESSIONS, "ORDER BY c.updated_at DESC,s.id ASC"));
        assert!(at(SESSIONS, "ORDER BY c.updated_at DESC,s.id ASC") < at(SESSIONS, "LIMIT 100"));
        assert!(SESSIONS.contains("ORDER BY t.updated_at DESC,t.id ASC"), "{SESSIONS}");
        assert!(at(INVOCATION, "company_id=$1") < at(INVOCATION, "id=$2"));
        assert!(at(INVOCATION, "id=$2") < at(INVOCATION, "LIMIT 1"));
        assert!(at(SESSION, "s.company_id=$1") < at(SESSION, "s.id=$2"));
        assert!(at(SESSION, "s.id=$2") < at(SESSION, "(s.user_id=$3 OR $4)"));
        assert!(at(SESSION, "(s.user_id=$3 OR $4)") < at(SESSION, "LIMIT 1"));
        for query in [VERSIONS, MEMBERS, POOL_HISTORY] {
            assert!(query.contains("company_id=$1) t"), "{query}");
        }
        assert!(ASSIGNMENTS.contains("a.company_id=$1) t"), "{ASSIGNMENTS}");
    }

    #[test]
    fn paginated_and_record_rows_carry_tenant_identity() {
        for query in [SESSIONS, SESSION] {
            assert!(query.contains("s.id,s.company_id,s.user_id"), "{query}");
            assert!(at(query, "s.company_id,") < at(query, "s.company_id=$1"), "{query}");
        }
        assert!(at(SESSIONS, "s.company_id,") < at(SESSIONS, "LIMIT 100"), "{SESSIONS}");
        assert!(at(SESSION, "s.company_id,") < at(SESSION, "s.id=$2"), "{SESSION}");
        assert!(INVOCATIONS.contains("e.company_id,e.user_id"), "{INVOCATIONS}");
        assert!(INVOCATION.contains("e.company_id,e.user_id"), "{INVOCATION}");
    }

    #[test]
    fn company_filter_precedes_aggregation_when_keys_collide() {
        for (query, predicate) in [
            (AGENTS, "company_id=$1"),
            (VERSIONS, "a.company_id=$1"),
            (POOLS, "company_id=$1"),
            (ASSIGNMENTS, "x.company_id=$1"),
            (ASSIGNMENTS, "a.company_id=$1"),
            (INVOCATIONS, "company_id=$1"),
            (PEOPLE, "x.company_id=$1"),
            (PEOPLE, "p.company_id=x.company_id"),
            (MEMBERS, "p.company_id=$1"),
            (POOL_HISTORY, "p.company_id=$1"),
            (SESSIONS, "s.company_id=$1"),
        ] {
            assert!(query.contains("jsonb_agg(row_to_json(t)"), "{query}");
            let derived_end = query.rfind(") t").expect(") t");
            assert!(at(query, predicate) < derived_end, "{query}");
        }
    }

    #[test]
    fn relation_joins_bind_child_to_tenant_scoped_parent() {
        for (query, join) in [
            (VERSIONS, "JOIN agent_catalog a ON a.id=v.agent_id"),
            (ASSIGNMENTS, "JOIN agent_versions v ON v.id=x.agent_version_id"),
            (ASSIGNMENTS, "JOIN agent_catalog a ON a.id=v.agent_id"),
            (MEMBERS, "JOIN agent_pools p ON p.id=m.pool_id"),
            (POOL_HISTORY, "JOIN agent_pools p ON p.id=r.pool_id"),
            (SESSIONS, "JOIN ai_private_session_controls c ON c.session_id=s.id"),
            (SESSION, "JOIN ai_private_session_controls c ON c.session_id=s.id"),
        ] {
            assert!(query.contains(join), "{query}");
            assert!(at(query, join) < at(query, "company_id=$1"), "{query}");
        }
        assert!(PEOPLE.contains("LEFT JOIN hr_people p ON p.company_id=x.company_id AND p.user_id=x.user_id"), "{PEOPLE}");
        assert!(at(PEOPLE, "p.company_id=x.company_id") < at(PEOPLE, "WHERE x.company_id=$1"));
    }

    #[test]
    fn wildcard_projections_are_denied_before_loading() {
        for query in [
            AGENTS,
            VERSIONS,
            POOLS,
            ASSIGNMENTS,
            INVOCATIONS,
            PEOPLE,
            MEMBERS,
            POOL_HISTORY,
            SESSIONS,
            INVOCATION,
            SESSION,
        ] {
            assert!(!query.contains('*'), "{query}");
            for field in [
                "authority_snapshot_json",
                "provider_snapshot_json",
                "governance_snapshot_json",
            ] {
                assert!(!query.contains(field), "{query}");
            }
        }
        for field in ["purpose", "reviewed_by"] {
            assert!(AGENTS.contains(field), "{AGENTS}");
        }
        for field in ["v.prompt", "v.allowed_sources_json", "v.prohibited_actions_json"] {
            assert!(VERSIONS.contains(field), "{VERSIONS}");
        }
        assert!(ASSIGNMENTS.contains("x.scope_path"), "{ASSIGNMENTS}");
        assert!(ASSIGNMENTS.contains("x.revoked_by"), "{ASSIGNMENTS}");
        assert!(MEMBERS.contains("m.revoked_at"), "{MEMBERS}");
        assert!(POOL_HISTORY.contains("r.members_json"), "{POOL_HISTORY}");
        for query in [SESSIONS, SESSION] {
            for field in [
                "c.status",
                "c.expires_at",
                "c.legal_hold",
                "c.hold_reason",
                "c.last_used_at",
                "c.updated_at",
            ] {
                assert!(query.contains(field), "{query}");
            }
            assert!(!query.contains("c.session_id,"), "{query}");
            assert!(!query.contains("scope_key"), "{query}");
            assert!(!query.contains("agent_assignment_id"), "{query}");
        }
    }

    #[test]
    fn mismatched_scope_is_rejected_without_a_query_error_shape() {
        let base = actor(vec!["agent".into()], vec![]);
        assert!(authorized(&base, "company").is_ok());
        assert_eq!(authorized(&base, "other").unwrap_err(), unavailable());
        assert_eq!(authorized(&base, "").unwrap_err(), unavailable());
        let no_module = actor(vec![], vec![]);
        assert_eq!(authorized(&no_module, "company").unwrap_err(), unavailable());
        assert!(authorized_user(&base, "company", "user", false).is_ok());
        assert_eq!(
            authorized_user(&base, "company", "other", false).unwrap_err(),
            unavailable()
        );
        assert_eq!(
            authorized_user(&base, "company", "user", true).unwrap_err(),
            unavailable()
        );
        let manager = actor(vec!["agent".into()], vec!["ai.manage".into()]);
        assert!(authorized_user(&manager, "company", "user", true).is_ok());
    }

    #[test]
    fn people_clock_must_match_committed_clock() {
        assert_eq!(scoped_now(7, 7), Ok(7));
        assert_eq!(scoped_now(6, 7).unwrap_err(), unavailable());
        assert_eq!(scoped_now(8, 7).unwrap_err(), unavailable());
    }

    #[test]
    fn stale_actor_guard_binds_assignment_user_company_and_clock() {
        assert!(ACTOR.contains("FROM assignments g"), "{ACTOR}");
        assert!(ACTOR.contains("g.id=$1"), "{ACTOR}");
        assert!(ACTOR.contains("g.user_id=$2"), "{ACTOR}");
        assert!(ACTOR.contains("g.company_id=$3"), "{ACTOR}");
        assert!(ACTOR.contains("iam_assignment_active(g.id,$4)"), "{ACTOR}");
        assert!(
            ACTOR.contains("iam_principal_active(g.user_id,g.company_id,$4)"),
            "{ACTOR}"
        );
        assert!(!ACTOR.contains('*'), "{ACTOR}");
        assert!(!ACTOR.contains(';'), "{ACTOR}");
        assert!(
            at(ACTOR, "g.company_id=$3") < at(ACTOR, "iam_assignment_active(g.id,$4)")
        );
        assert!(
            at(ACTOR, "iam_assignment_active(g.id,$4)")
                < at(ACTOR, "iam_principal_active(g.user_id,g.company_id,$4)")
        );
        assert!(ACTOR.contains("g.version=$5"), "{ACTOR}");
        assert!(ACTOR.contains("FROM active_work_contexts w"), "{ACTOR}");
        assert!(ACTOR.contains("w.session_id=$6"), "{ACTOR}");
        assert!(ACTOR.contains("w.company_id=$3"), "{ACTOR}");
        assert!(ACTOR.contains("w.user_id=$2"), "{ACTOR}");
        assert!(ACTOR.contains("w.assignment_id=g.id"), "{ACTOR}");
        assert!(ACTOR.contains("w.revision=$7"), "{ACTOR}");
        assert!(
            ACTOR.contains("w.assignment_version=g.version"),
            "{ACTOR}"
        );
        assert!(ACTOR.contains("w.expires_at>$4"), "{ACTOR}");
        assert!(at(ACTOR, "g.company_id=$3") < at(ACTOR, "g.version=$5"));
        assert!(at(ACTOR, "g.version=$5") < at(ACTOR, "iam_assignment_active(g.id,$4)"));
        assert!(
            at(ACTOR, "iam_principal_active(g.user_id,g.company_id,$4)")
                < at(ACTOR, "FROM active_work_contexts w")
        );
        assert!(
            at(ACTOR, "w.revision=$7")
                < at(ACTOR, "w.assignment_version=g.version")
        );
        assert!(
            at(ACTOR, "w.assignment_version=g.version")
                < at(ACTOR, "w.expires_at>$4")
        );
        assert!(ACTOR.contains("g.role=$8"), "{ACTOR}");
        assert!(
            ACTOR.contains("iam_role_allows(g.role,g.company_id,$9)"),
            "{ACTOR}"
        );
        assert!(
            ACTOR.contains("(NOT $10 OR iam_role_allows(g.role,g.company_id,$11))"),
            "{ACTOR}"
        );
        assert!(
            at(ACTOR, "iam_principal_active(g.user_id,g.company_id,$4)")
                < at(ACTOR, "g.role=$8")
        );
        assert!(
            at(ACTOR, "g.role=$8")
                < at(ACTOR, "iam_role_allows(g.role,g.company_id,$9)")
        );
        assert!(
            at(ACTOR, "iam_role_allows(g.role,g.company_id,$11)")
                < at(ACTOR, "FROM active_work_contexts w")
        );
    }

    #[test]
    fn role_grant_reload_binds_actor_role_and_manage_permission() {
        let base = actor(vec!["agent".into()], vec!["records.read".into()]);
        assert_eq!(base.command.role, "holding_owner");
        assert!(ACTOR.contains("g.role=$8"), "{ACTOR}");
        assert!(
            ACTOR.contains("(NOT $10 OR iam_role_allows(g.role,g.company_id,$11))"),
            "{ACTOR}"
        );
        for query in [SESSIONS, SESSION] {
            assert!(
                query.contains("(s.user_id=$2 OR $3)") || query.contains("(s.user_id=$3 OR $4)"),
                "{query}"
            );
            assert!(!query.contains('*'), "{query}");
        }
    }

    #[test]
    fn persisted_grant_must_be_present_to_bind_revision_boundary() {
        let base = actor(vec!["agent".into()], vec![]);
        let bound = grant(&base).expect("grant");
        assert_eq!(bound.session_id, "session");
        assert_eq!(bound.revision, 1);
        assert_eq!(bound.assignment_version, 1);
        let mut rolled = base.clone();
        if let CommandField::Value(authority) = &mut rolled.command.authority {
            authority.revision = 2;
            authority.assignment_version = 2;
        }
        let rolled = grant(&rolled).expect("grant");
        assert_eq!(rolled.revision, 2);
        assert_eq!(rolled.assignment_version, 2);
        for authority in [CommandField::Omitted, CommandField::Null] {
            let mut unbound = base.clone();
            unbound.command.authority = authority;
            assert_eq!(grant(&unbound).unwrap_err(), unavailable());
        }
    }

    #[test]
    fn invocation_version_tenant_binding_precedes_limits() {
        for (query, limit) in [(INVOCATIONS, "LIMIT 50"), (INVOCATION, "LIMIT 1")] {
            assert!(query.contains("LEFT JOIN agent_versions v ON v.id=e.agent_version_id"), "{query}");
            assert!(query.contains("LEFT JOIN agent_catalog a ON a.id=v.agent_id"), "{query}");
            assert!(query.contains("(e.agent_version_id IS NULL OR a.company_id=$1)"), "{query}");
            assert!(at(query, "e.company_id=$1") < at(query, limit), "{query}");
            assert!(at(query, "(e.agent_version_id IS NULL OR a.company_id=$1)") < at(query, limit), "{query}");
            assert!(!query.contains('*'), "{query}");
        }
        assert!(at(INVOCATION, "(e.agent_version_id IS NULL OR a.company_id=$1)") < at(INVOCATION, "e.id=$2"));
    }

    #[test]
    fn authorized_rows_precede_pagination_and_archived_relations() {
        for query in [AGENTS, VERSIONS, ASSIGNMENTS, POOL_HISTORY] {
            assert!(
                query.contains("DESC,t.id ASC"),
                "{query}"
            );
        }
        assert!(PEOPLE.contains("ORDER BY t.name,t.id"), "{PEOPLE}");
        assert!(MEMBERS.contains("ORDER BY t.pool_id,t.user_id"), "{MEMBERS}");
        assert!(POOLS.contains("ORDER BY t.name)"), "{POOLS}");
        let people_agg = PEOPLE.rfind(") t").expect(") t");
        for predicate in [
            "p.merged_into_id IS NULL",
            "x.company_id=$1",
            "iam_assignment_active(x.id,$2)",
            "iam_principal_active(x.user_id,x.company_id,$3)",
        ] {
            assert!(at(PEOPLE, predicate) < people_agg, "{PEOPLE}");
        }
        assert!(at(INVOCATIONS, "company_id=$1") < at(INVOCATIONS, "LIMIT 50"));
        assert!(at(SESSIONS, "s.company_id=$1") < at(SESSIONS, "LIMIT 100"));
        assert!(at(SESSIONS, "(s.user_id=$2 OR $3)") < at(SESSIONS, "LIMIT 100"));
        assert!(at(INVOCATION, "company_id=$1") < at(INVOCATION, "LIMIT 1"));
        assert!(at(SESSION, "s.company_id=$1") < at(SESSION, "LIMIT 1"));
        assert!(at(SESSION, "(s.user_id=$3 OR $4)") < at(SESSION, "LIMIT 1"));
        for query in [AGENTS, POOLS] {
            assert!(!query.contains("status="), "{query}");
        }
        assert!(!VERSIONS.contains("a.status="), "{VERSIONS}");
        assert!(!ASSIGNMENTS.contains("v.status="), "{ASSIGNMENTS}");
        assert!(!ASSIGNMENTS.contains("a.status="), "{ASSIGNMENTS}");
        assert!(!MEMBERS.contains("p.status="), "{MEMBERS}");
        assert!(!MEMBERS.contains("revoked_at IS NULL"), "{MEMBERS}");
        assert!(!POOL_HISTORY.contains("p.status="), "{POOL_HISTORY}");
    }
}
