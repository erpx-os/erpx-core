//! Native Identity-owned mutation fence for Operations guided intake.
//!
//! Exact port of `iamMutationGuards(db, actor, key)` in the retained
//! `modules/identity-access/server/src/adapters/iam-store.ts`. It stages the
//! `iam-current-authority` assertion and, when the caller carries an HR
//! appointment version, the `hr-appointment-current` assertion. Bind order and
//! every predicate (revoked session, queued assignment version, active
//! assignment, member/identity/connection state, emergency session, member
//! version, published role revision) are retained byte for byte.
//!
//! Statements are staged for the caller's `&mut PgConnection`; this adapter
//! never opens a pool, commits, retries or executes anything itself. Operations
//! batches the returned owner statements on its own serializable unit. SQL text
//! belongs to this owner crate only.

use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::PgConnection;

/// Exact retained `iam-current-authority` assertion condition. The revoked
/// session head uses `revokedSessionHeadSql(..., 'unaliased-session-first')`
/// and the member probe uses `iamMemberVersionProbeSql('cast')`.
const IAM_CURRENT_AUTHORITY_CONDITION: &str = "\n NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=?::text AND company_id=?::text AND user_id=?::text)\n AND (?::integer IS NULL OR EXISTS(SELECT 1 FROM assignments WHERE id=?::text AND version=?::bigint))\n AND iam_assignment_active(?::text,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n AND NOT EXISTS(SELECT 1 FROM iam_members m LEFT JOIN iam_identities i ON i.id=m.identity_id LEFT JOIN iam_connections c ON c.id=m.connection_id WHERE m.company_id=?::text AND m.user_id=?::text AND (m.status!='active' OR (?::integer IS NOT NULL AND m.version!=?::bigint) OR (m.login_policy='directory' AND (i.enabled IS DISTINCT FROM true OR c.status IS DISTINCT FROM 'active' OR i.observed_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint-300000))))\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=?::text AND user_id=?::text),0)=?::bigint)\n AND EXISTS(SELECT 1 FROM iam_roles WHERE id=?::text AND company_id IN ('*',?::text) AND status='active' AND (?::integer IS NULL OR published_revision=?::bigint))\n";

/// Exact retained `hr-appointment-current` assertion condition, including the
/// Organization/People Payroll owner projection fragments and `hrSeatExistsSql`.
const HR_APPOINTMENT_CONDITION: &str = " EXISTS(\n      SELECT 1 FROM (SELECT \"company_id\",\"kind\",\"scope_id\",\"version\",\"position_id\",\"person_id\",\"effective_at\" FROM authority_seats) s JOIN (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL\n      JOIN (SELECT \"id\", \"person_id\", \"company_id\", \"branch_id\", \"department_id\", \"worker_type\", \"employment_type\", \"status\", \"start_date\", \"end_date\", \"manager_person_id\", \"job_title\", \"currency\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"pay_group_id\", \"level_id\", \"position_id\", \"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active'\n      WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint\n      AND iam_same_person(p.user_id,?,s.company_id))";

/// The retained Workflow assertion protocol every owner guard stages through.
/// The owner's SQL literal is identical to the Workflow `wf_native_command_assertions_3`
/// planner output; it is restated here because the identity crate owns these
/// predicates and cannot import a sibling application crate.
const ASSERTION_SQL_TEMPLATE: &str = "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (%ASSERTION_CONDITION%) THEN 1 ELSE 0 END)";

/// One owner statement staged by the IAM mutation fence. `sql` retains the
/// original `?` positional placeholders; `values` is the exact bind order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IamGuardStatement {
    pub sql: String,
    pub values: Vec<Value>,
}

/// The current IAM facts the retained mutation fence revalidates. Absence of a
/// version means the retained `?? null` / `=== undefined` branch: the predicate
/// is skipped for HR appointment, and bound as null for the other versions.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct IamGuardFacts {
    pub queued_assignment_version: Option<i64>,
    pub identity_version: Option<i64>,
    pub emergency_until: Option<i64>,
    pub role_revision: Option<i64>,
    pub hr_appointment_version: Option<i64>,
}

/// Trusted actor facts for an IAM mutation fence. No permission is derived here:
/// the staged predicates revalidate every version inside the caller's unit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IamGuardActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    pub role: String,
    pub session_id: Option<String>,
    pub iam: Option<IamGuardFacts>,
}

fn number(value: i64) -> Value {
    Value::Number(serde_json::Number::from(value))
}

fn version(value: Option<i64>) -> Value {
    value.map(number).unwrap_or(Value::Null)
}

fn assertion(
    key: &str,
    step: &'static str,
    condition: &str,
    args: Vec<Value>,
) -> IamGuardStatement {
    let mut values = Vec::with_capacity(args.len() + 2);
    values.push(Value::String(key.to_owned()));
    values.push(Value::String(step.to_owned()));
    values.extend(args);
    let sql = ASSERTION_SQL_TEMPLATE.replace("%ASSERTION_CONDITION%", condition);
    debug_assert_eq!(sql.matches('?').count(), values.len());
    IamGuardStatement { sql, values }
}

/// Pure planner behind the connection-scoped port.
fn plan_iam_mutation_guards(actor: &IamGuardActor, key: &str) -> Vec<IamGuardStatement> {
    let iam = actor.iam.clone().unwrap_or_default();
    let company = Value::String(actor.company_id.clone());
    let user = Value::String(actor.user_id.clone());
    let assignment = Value::String(actor.assignment_id.clone());
    let mut statements = vec![assertion(
        key,
        "iam-current-authority",
        IAM_CURRENT_AUTHORITY_CONDITION,
        vec![
            actor
                .session_id
                .clone()
                .map(Value::String)
                .unwrap_or(Value::Null),
            company.clone(),
            user.clone(),
            version(iam.queued_assignment_version),
            assignment.clone(),
            version(iam.queued_assignment_version),
            assignment.clone(),
            company.clone(),
            user.clone(),
            version(iam.identity_version),
            version(iam.identity_version),
            version(iam.emergency_until),
            version(iam.emergency_until),
            version(iam.identity_version),
            company.clone(),
            user.clone(),
            version(iam.identity_version),
            Value::String(actor.role.clone()),
            company.clone(),
            version(iam.role_revision),
            version(iam.role_revision),
        ],
    )];
    if let Some(hr_version) = iam.hr_appointment_version {
        statements.push(assertion(
            key,
            "hr-appointment-current",
            HR_APPOINTMENT_CONDITION,
            vec![
                company,
                Value::String(actor.company_id.clone()),
                number(hr_version),
                user,
            ],
        ));
    }
    statements
}

/// IAM mutation fence statements for one guided-intake authority check.
///
/// `connection` is the caller's already-open unit; nothing is executed here.
pub fn iam_mutation_guards(
    connection: &mut PgConnection,
    actor: &IamGuardActor,
    key: &str,
) -> Result<Vec<IamGuardStatement>, BusinessError> {
    let _ = connection;
    Ok(plan_iam_mutation_guards(actor, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> IamGuardActor {
        IamGuardActor {
            user_id: "user".into(),
            company_id: "company".into(),
            assignment_id: "assignment".into(),
            role: "staff".into(),
            session_id: Some("session".into()),
            iam: Some(IamGuardFacts {
                queued_assignment_version: Some(7),
                identity_version: Some(9),
                emergency_until: Some(11),
                role_revision: Some(13),
                hr_appointment_version: Some(17),
            }),
        }
    }

    /// Predicate fragments must stay byte-identical to the retained TS helper
    /// renderings (`revokedSessionHeadSql`, `iamMemberVersionProbeSql`, the
    /// Organization/People Payroll projections and `hrSeatExistsSql`).
    #[test]
    fn retained_fence_fragments_are_pinned() {
        assert_eq!(IAM_CURRENT_AUTHORITY_CONDITION.matches('?').count(), 21);
        assert!(IAM_CURRENT_AUTHORITY_CONDITION.contains(
            "NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=?::text AND company_id=?::text AND user_id=?::text)"
        ));
        assert!(IAM_CURRENT_AUTHORITY_CONDITION.contains(
            "COALESCE((SELECT version FROM iam_members WHERE company_id=?::text AND user_id=?::text),0)=?::bigint"
        ));
        assert_eq!(HR_APPOINTMENT_CONDITION.matches('?').count(), 4);
        for fragment in [
            "FROM (SELECT \"company_id\",\"kind\",\"scope_id\",\"version\",\"position_id\",\"person_id\",\"effective_at\" FROM authority_seats) s",
            "JOIN (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p",
            "JOIN (SELECT \"id\", \"person_id\", \"company_id\", \"branch_id\", \"department_id\", \"worker_type\", \"employment_type\", \"status\", \"start_date\", \"end_date\", \"manager_person_id\", \"job_title\", \"currency\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"pay_group_id\", \"level_id\", \"position_id\", \"self_service_top_level\" FROM hr_engagements) e",
        ] {
            assert!(HR_APPOINTMENT_CONDITION.contains(fragment));
        }
        assert!(HR_APPOINTMENT_CONDITION.contains("iam_same_person(p.user_id,?,s.company_id)"));
    }

    /// The primary fence has 21 predicate binds plus key and step; the HR fence
    /// is added only when the caller carries an appointment version.
    #[test]
    fn mutation_fence_stages_retained_predicates_and_binds() {
        let statements = plan_iam_mutation_guards(&actor(), "key-iam");
        assert_eq!(statements.len(), 2);
        assert_eq!(
            statements[0].sql,
            format!(
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
                IAM_CURRENT_AUTHORITY_CONDITION
            )
        );
        assert_eq!(statements[0].values.len(), 23);
        assert_eq!(statements[0].values[0], Value::String("key-iam".into()));
        assert_eq!(
            statements[0].values[1],
            Value::String("iam-current-authority".into())
        );
        assert_eq!(statements[0].values[2], Value::String("session".into()));
        assert_eq!(statements[0].values[3], Value::String("company".into()));
        assert_eq!(statements[0].values[4], Value::String("user".into()));
        assert_eq!(statements[0].values[5], number(7));
        assert_eq!(statements[0].values[6], Value::String("assignment".into()));
        assert_eq!(statements[0].values[7], number(7));
        assert_eq!(statements[0].values[8], Value::String("assignment".into()));
        assert_eq!(statements[0].values[22], number(13));
        assert_eq!(
            statements[1].sql,
            format!(
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
                HR_APPOINTMENT_CONDITION
            )
        );
        assert_eq!(statements[1].values.len(), 6);
        assert_eq!(
            statements[1].values[1],
            Value::String("hr-appointment-current".into())
        );
        assert_eq!(statements[1].values[4], number(17));
        assert_eq!(statements[1].values[5], Value::String("user".into()));
        for statement in &statements {
            assert_eq!(
                statement.sql.matches('?').count(),
                statement.values.len(),
                "placeholder count must match bind count"
            );
        }
    }

    /// Absent IAM facts still bind nulls in the primary fence; absent HR
    /// appointment removes the second statement, matching `=== undefined`.
    #[test]
    fn absent_iam_facts_fence_has_no_hr_assertion() {
        let mut actor = actor();
        actor.iam = None;
        actor.session_id = None;
        let statements = plan_iam_mutation_guards(&actor, "key");
        assert_eq!(statements.len(), 1);
        assert_eq!(statements[0].values.len(), 23);
        assert_eq!(statements[0].values[2], Value::Null);
        assert_eq!(statements[0].values[5], Value::Null);
        actor.iam = Some(IamGuardFacts::default());
        let statements = plan_iam_mutation_guards(&actor, "key");
        assert_eq!(statements.len(), 1);
        assert_eq!(statements[0].values[5], Value::Null);
        assert_eq!(statements[0].values[11], Value::Null);
    }
}
