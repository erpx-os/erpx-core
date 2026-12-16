//! Native Workflow-owned work-context guard statements for Operations guided intake.
//!
//! Exact port of `workContextGuards(db, actor, key)` in the retained
//! `modules/workflow/server/src/adapters/command-guards.ts`, which forwards to
//! `createWorkflowCommandGuards(assertion).workflowWorkContextGuards(db, actor, id)`.
//! The four staged statements and their bind order are unchanged: two row locks
//! and two `command_assertions` rows carrying the assignment/IAM revision
//! predicates.
//!
//! Every statement is staged for the caller's `&mut PgConnection`; this adapter
//! never opens a pool, commits, retries or executes anything itself. Operations
//! batches the returned owner statements on its own serializable unit in the
//! returned order. SQL text belongs to this crate only.

use crate::{
    application::commands::{CommandActor, CommandField, WorkAuthority},
    domain::workflow_wave3::{WF_NATIVE_COMMAND_ASSERTIONS_3, WorkflowWave3Statement, plan},
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::PgConnection;

/// Exact retained row-lock on the selected active work context.
const WORK_CONTEXT_LOCK_SQL: &str =
    "SELECT session_id FROM active_work_contexts WHERE session_id=? AND company_id=? FOR UPDATE";
/// Exact retained work-context assertion condition (`activeWorkContextProbeSql` + tail).
const WORK_CONTEXT_CONDITION: &str = "EXISTS(SELECT 1 FROM active_work_contexts WHERE session_id=? AND company_id=? AND user_id=? AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
/// Exact retained row-lock on the assignment.
const ASSIGNMENT_LOCK_SQL: &str = "SELECT id FROM assignments WHERE id=? FOR SHARE";

/// Exact retained `assignment-version` assertion condition, including original
/// whitespace and the owner projection fragments for `c`, `n` and `b`.
const ASSIGNMENT_VERSION_CONDITION: &str = concat!(
    "EXISTS(SELECT 1 FROM assignments a WHERE a.id=? AND a.version=? AND a.user_id=? AND a.role=? AND a.company_id=?\n",
    "         AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n",
    "         AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?))\n",
    "         AND EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) c WHERE c.id=a.company_id AND c.status='active')\n",
    "         AND (a.scope_kind='holding' OR EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=a.scope_node_id AND n.company_id=a.company_id AND n.status='active'\n",
    "           AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) b WHERE b.id=n.branch_id AND b.company_id=a.company_id AND b.status='active')))))"
);

fn present<T>(field: &CommandField<T>) -> Option<&T> {
    match field {
        CommandField::Value(value) => Some(value),
        CommandField::Omitted | CommandField::Null => None,
    }
}

fn actor_string(field: &CommandField<String>) -> Value {
    match field {
        CommandField::Value(text) => Value::String(text.clone()),
        CommandField::Omitted | CommandField::Null => Value::Null,
    }
}

fn number(value: i64) -> Value {
    Value::Number(serde_json::Number::from(value))
}

/// Build one `command_assertions` statement through the owner's native planner,
/// identical to `assertion(db, id, step, condition, args)` in the retained owner.
fn assertion(
    key: &str,
    step: &'static str,
    condition: &str,
    args: Vec<Value>,
) -> Result<WorkflowWave3Statement, BusinessError> {
    let mut values = Vec::with_capacity(args.len() + 2);
    values.push(Value::String(key.to_owned()));
    values.push(Value::String(step.to_owned()));
    values.extend(args);
    values.push(Value::String(condition.to_owned()));
    plan(WF_NATIVE_COMMAND_ASSERTIONS_3, values)
}

/// Pure planner behind the connection-scoped port. Keeping it connection-free
/// lets owner tests pin the exact retained SQL and bind order.
fn plan_work_context_guards(
    actor: &CommandActor,
    key: &str,
) -> Result<Vec<WorkflowWave3Statement>, BusinessError> {
    let Some(authority) = present(&actor.authority) else {
        return Ok(Vec::new());
    };
    let WorkAuthority {
        session_id,
        revision,
        assignment_version,
    } = authority;
    let session = Value::String(session_id.clone());
    let company = Value::String(actor.company_id.as_str().to_owned());
    let user = Value::String(actor.user_id.as_str().to_owned());
    let assignment = Value::String(actor.assignment_id.as_str().to_owned());
    Ok(vec![
        WorkflowWave3Statement {
            sql: WORK_CONTEXT_LOCK_SQL.to_owned(),
            values: vec![session.clone(), company.clone()],
        },
        assertion(
            key,
            "work-context",
            WORK_CONTEXT_CONDITION,
            vec![
                session,
                company.clone(),
                user.clone(),
                assignment.clone(),
                number(*revision),
                number(*assignment_version),
            ],
        )?,
        WorkflowWave3Statement {
            sql: ASSIGNMENT_LOCK_SQL.to_owned(),
            values: vec![assignment.clone()],
        },
        assertion(
            key,
            "assignment-version",
            ASSIGNMENT_VERSION_CONDITION,
            vec![
                assignment,
                number(*assignment_version),
                user,
                Value::String(actor.role.clone()),
                company,
                actor_string(&actor.branch_id),
                actor_string(&actor.department_id),
            ],
        )?,
    ])
}

/// Work-context guard statements for one guided-intake authority check.
///
/// `connection` is the caller's already-open unit; nothing is executed here.
/// An actor without a selected authority stages no statements, exactly like the
/// retained `actor.authority ? [...] : []` branch.
pub fn work_context_guards(
    connection: &mut PgConnection,
    actor: &CommandActor,
    key: &str,
) -> Result<Vec<WorkflowWave3Statement>, BusinessError> {
    let _ = connection;
    plan_work_context_guards(actor, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> CommandActor {
        CommandActor {
            user_id: erpx_platform_shared_server::public::UserId::new("user").unwrap(),
            assignment_id: erpx_platform_shared_server::public::AssignmentId::new("assignment")
                .unwrap(),
            role: "staff".into(),
            company_id: erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
            branch_id: CommandField::Value("branch".into()),
            department_id: CommandField::Null,
            authority: CommandField::Value(WorkAuthority {
                session_id: "session".into(),
                revision: 2,
                assignment_version: 3,
            }),
            iam: CommandField::Omitted,
            assignment_scope_kind: "branch".into(),
            assignment_scope_node_id: Some("branch".into()),
        }
    }

    /// The lock statements and the two assertion conditions must stay the
    /// retained owner text: owner SQL fragments only, no caller SQL.
    #[test]
    fn retained_guard_fragments_are_pinned() {
        assert_eq!(
            WORK_CONTEXT_LOCK_SQL,
            "SELECT session_id FROM active_work_contexts WHERE session_id=? AND company_id=? FOR UPDATE"
        );
        assert_eq!(
            ASSIGNMENT_LOCK_SQL,
            "SELECT id FROM assignments WHERE id=? FOR SHARE"
        );
        assert_eq!(
            WORK_CONTEXT_CONDITION,
            "EXISTS(SELECT 1 FROM active_work_contexts WHERE session_id=? AND company_id=? AND user_id=? AND assignment_id=? AND revision=? AND assignment_version=? AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"
        );
        for alias in ["c", "n", "b"] {
            assert!(ASSIGNMENT_VERSION_CONDITION.contains(&format!(
                "FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) {alias}"
            )));
        }
        assert_eq!(WORK_CONTEXT_CONDITION.matches('?').count(), 6);
        assert_eq!(ASSIGNMENT_VERSION_CONDITION.matches('?').count(), 7);
    }

    /// Four statements in retained order: context lock, context assertion,
    /// assignment lock, assignment-version assertion. Assertions are built by
    /// the owner's native planner, so their template and arity match exactly.
    #[test]
    fn guard_statements_stage_the_retained_order_and_binds() {
        let statements = plan_work_context_guards(&actor(), "key-guard").unwrap();
        assert_eq!(statements.len(), 4);
        assert_eq!(statements[0].sql, WORK_CONTEXT_LOCK_SQL);
        assert_eq!(
            statements[0].values,
            vec![
                Value::String("session".into()),
                Value::String("company".into()),
            ]
        );
        assert_eq!(
            statements[1].sql,
            format!(
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
                WORK_CONTEXT_CONDITION
            )
        );
        assert_eq!(statements[1].values.len(), 8);
        assert_eq!(statements[1].values[0], Value::String("key-guard".into()));
        assert_eq!(
            statements[1].values[1],
            Value::String("work-context".into())
        );
        assert_eq!(statements[1].values[4], Value::String("user".into()));
        assert_eq!(statements[1].values[5], Value::String("assignment".into()));
        assert_eq!(statements[1].values[6], number(2));
        assert_eq!(statements[1].values[7], number(3));
        assert_eq!(statements[2].sql, ASSIGNMENT_LOCK_SQL);
        assert_eq!(
            statements[2].values,
            vec![Value::String("assignment".into())]
        );
        assert_eq!(
            statements[3].sql,
            format!(
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
                ASSIGNMENT_VERSION_CONDITION
            )
        );
        assert_eq!(statements[3].values.len(), 9);
        assert_eq!(
            statements[3].values[1],
            Value::String("assignment-version".into())
        );
        assert_eq!(statements[3].values[7], Value::String("branch".into()));
        assert_eq!(statements[3].values[8], Value::Null);
        for statement in &statements {
            assert_eq!(
                statement.sql.matches('?').count(),
                statement.values.len(),
                "placeholder count must match bind count"
            );
        }
        assert!(crate::domain::workflow_wave3::supported(
            WF_NATIVE_COMMAND_ASSERTIONS_3
        ));
    }

    /// A missing selected authority stages no guards, matching retained `[]`.
    #[test]
    fn missing_authority_stages_nothing() {
        let mut actor = actor();
        actor.authority = CommandField::Null;
        assert!(plan_work_context_guards(&actor, "key").unwrap().is_empty());
        actor.authority = CommandField::Omitted;
        assert!(plan_work_context_guards(&actor, "key").unwrap().is_empty());
    }
}
