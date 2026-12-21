//! PostgreSQL adapter for the native Agent workspace/evidence reads. Rows are
//! rendered by PostgreSQL itself with `row_to_json`, so column names and JSON
//! types stay identical to the retained reader; the application layer applies
//! privacy and performs the final validation. No write authority is present.
use crate::application::governance::AgentActor;
use crate::application::workspace_read::{AgentWorkspaceReadPorts, WorkspaceReadFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};

type Error = BusinessError;

const AGENTS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.updated_at DESC), '[]'::jsonb) FROM (SELECT * FROM agent_catalog WHERE company_id=$1) t";
const VERSIONS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.created_at DESC), '[]'::jsonb) FROM (SELECT v.*,a.name agent_name FROM agent_versions v JOIN agent_catalog a ON a.id=v.agent_id WHERE a.company_id=$1) t";
const POOLS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.name), '[]'::jsonb) FROM (SELECT * FROM agent_pools WHERE company_id=$1) t";
const ASSIGNMENTS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.updated_at DESC), '[]'::jsonb) FROM (SELECT x.*,v.version_number,a.name agent_name FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id JOIN agent_catalog a ON a.id=v.agent_id WHERE x.company_id=$1 AND a.company_id=$1) t";
const INVOCATIONS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.created_at DESC), '[]'::jsonb) FROM (SELECT id,turn_id,company_id,user_id,agent_version_id,question_digest,sources_digest,outcome,input_tokens,output_tokens,error,created_at FROM ai_invocation_evidence WHERE company_id=$1 ORDER BY created_at DESC LIMIT 50) t";
const PEOPLE: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.name), '[]'::jsonb) FROM (SELECT DISTINCT x.user_id id,COALESCE(p.legal_name,x.user_id) name FROM assignments x LEFT JOIN hr_people p ON p.company_id=x.company_id AND p.user_id=x.user_id AND p.merged_into_id IS NULL WHERE x.company_id=$1 AND iam_assignment_active(x.id,$2) AND iam_principal_active(x.user_id,x.company_id,$3) ORDER BY 2) t";
const MEMBERS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.pool_id,t.user_id), '[]'::jsonb) FROM (SELECT m.* FROM agent_pool_members m JOIN agent_pools p ON p.id=m.pool_id WHERE p.company_id=$1) t";
const POOL_HISTORY: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.created_at DESC), '[]'::jsonb) FROM (SELECT r.* FROM agent_pool_revisions r JOIN agent_pools p ON p.id=r.pool_id WHERE p.company_id=$1) t";
const SESSIONS: &str = "SELECT COALESCE(jsonb_agg(row_to_json(t) ORDER BY t.updated_at DESC), '[]'::jsonb) FROM (SELECT s.id,s.user_id,s.assignment_id,s.conversation_key,s.generation,s.created_at,c.* FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.company_id=$1 AND (s.user_id=$2 OR $3) ORDER BY c.updated_at DESC LIMIT 100) t";
const INVOCATION: &str = "SELECT row_to_json(t) FROM (SELECT id,turn_id,company_id,user_id,agent_version_id,question_digest,sources_digest,outcome,input_tokens,output_tokens,error,created_at FROM ai_invocation_evidence WHERE company_id=$1 AND id=$2) t LIMIT 1";
const SESSION: &str = "SELECT row_to_json(t) FROM (SELECT s.id,s.user_id,s.assignment_id,s.conversation_key,s.generation,s.created_at,c.* FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.company_id=$1 AND s.id=$2 AND (s.user_id=$3 OR $4)) t LIMIT 1";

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
        assert!(at(ASSIGNMENTS, "x.company_id=$1") < at(ASSIGNMENTS, "a.company_id=$1"));
        assert!(at(PEOPLE, "p.company_id=x.company_id") < at(PEOPLE, "ORDER BY 2"));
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
}
