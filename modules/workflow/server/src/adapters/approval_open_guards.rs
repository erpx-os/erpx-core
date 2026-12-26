//! Workflow-owned guard/notification staging for approval opens:
//! exact Rust port of the statement staging inside retained TS
//! `openApproval` (`application/approvals.ts:223-255`), over the
//! caller's already-open connection.
//!
//! Retained staging order (composition executes in this order
//! around the landed `open_owner_approval`/`open_staff_approval`
//! writes, all in one unit):
//! 1. route-snapshot checks (`guard9`, steps `route-snapshot-{i}`)
//!    from the route computation's descriptors;
//! 2. per step, in step order: staff guard (`route-staff-{i}`),
//!    then — only for `hr_admin`/`holding_owner` steps — the role
//!    guard (`route-role-{i}`), or the appointed-HR guard when the
//!    step snapshot carries `appointmentKind:"hr"` with a string
//!    `appointedPersonId`;
//! 3. first-step notifications (candidates of step 0, else its
//!    approver) with the retained phase messages.
//!
//! Guard **conditions** live in owner registries (identity scoped
//! role, identity/people staff, organization appointed-seat), so
//! composition binds them through [`ApprovalOpenGuardPort`]; the
//! default impl fails loud and never fabricates a condition. The
//! planner itself is pure (no reads) and renders through the
//! owner's native assertion planner (`WF_NATIVE_COMMAND_ASSERTIONS_3`),
//! exactly like `command_guards`. Statements are staged, never
//! executed, by the planners; [`execute_approval_open_statements`]
//! runs them on the caller's connection for composition that
//! executes in-unit (the `command_assertions` trigger raises
//! 23514 on a denied guard, the retained denial mechanism).
//!
//! Notification inserts follow the landed Operations shape
//! (`staff_notifications` with caller-supplied ids — TS mints the
//! id per notification via `identifiers.next()`); the
//! Collaboration-owned system-notification plan remains the
//! composition alternative when bound there.
use crate::adapters::staff_approval::StaffApprovalStep;
use crate::domain::workflow_wave3::{WorkflowWave3Statement, assertion_statement};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::PgConnection;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// One route-computation guard descriptor (`guard9` check):
/// condition SQL with `?` binds plus its ordered args.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteGuardCheck {
    pub query: String,
    pub args: Vec<Value>,
}

/// Inputs the retained `openApproval` staging reads.
#[derive(Clone, Debug)]
pub struct ApprovalOpenGuardFacts<'a> {
    pub key: &'a str,
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub kind: &'a str,
    pub record_id: &'a str,
    pub phase: &'a str,
    pub record_version: i64,
    pub now: i64,
    pub checks: &'a [RouteGuardCheck],
    pub steps: &'a [StaffApprovalStep],
}

/// Guard condition texts fetched from the owner registries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalGuardConditions {
    /// guard4 condition (`?` binds: user, company, user, company, now, now).
    pub staff: String,
    /// guard26 condition (binds: approver, company, permission,
    /// now, now, authority, branch, department).
    pub role: String,
    /// guard12 condition (binds: company, appointedPersonId, userId);
    /// required only when an hr_admin step takes the appointed arm.
    pub appointed: Option<String>,
}

/// Owner-registry condition port bound by composition. Defaults
/// fail loud so an unbound guard can never pass or fabricate SQL.
pub trait ApprovalOpenGuardPort: Sync {
    fn guard_conditions<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, ApprovalGuardConditions, BusinessError> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "APPROVAL_OPEN_GUARD_UNAVAILABLE",
                "The approval open guard conditions are unavailable.",
            )
            .into())
        })
    }
}

impl ApprovalOpenGuardPort for () {}

const STAFF_CONDITION: &str = r#"(SELECT COUNT(*) FROM (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id
    WHERE iam_same_person(p.user_id,?,p.company_id) AND p.company_id=? AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active'
    AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))=1
    AND EXISTS(SELECT 1 FROM assignments WHERE iam_same_person(user_id,?,company_id) AND company_id=? AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>?)"#;

const ROLE_CONDITION: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE user_id=? AND company_id=? AND iam_role_allows(role,company_id,'workflow.'||?) AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=? AND valid_until>? AND
    (scope_kind='holding' OR (?='hr_admin' AND ((scope_kind='branch' AND scope_node_id=?) OR (scope_kind='department' AND scope_node_id=?)))) )"#;

const APPOINTED_CONDITION: &str = r#"EXISTS(SELECT 1 FROM authority_seats seat JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) person ON person.id=seat.person_id AND person.company_id=seat.company_id WHERE seat.company_id=? AND seat.kind='hr' AND seat.scope_id=seat.company_id AND seat.person_id=? AND iam_same_person(person.user_id,?,person.company_id) AND person.status='active' AND seat.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;

pub fn approval_open_guard_conditions(
    company_id: &str,
) -> Result<ApprovalGuardConditions, BusinessError> {
    if company_id.trim().is_empty() || company_id.chars().count() > 200 {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "APPROVAL_OPEN_GUARD_UNAVAILABLE",
            "The approval open guard conditions are unavailable.",
        ));
    }
    Ok(ApprovalGuardConditions {
        staff: STAFF_CONDITION.to_owned(),
        role: ROLE_CONDITION.to_owned(),
        appointed: Some(APPOINTED_CONDITION.to_owned()),
    })
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PgApprovalOpenGuards;

impl ApprovalOpenGuardPort for PgApprovalOpenGuards {
    fn guard_conditions<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, ApprovalGuardConditions, BusinessError> {
        Box::pin(async move {
            approval_open_guard_conditions(company_id).map_err(PgTransactionError::Business)
        })
    }
}

fn input_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("APPROVAL_OPEN_GUARD_INPUT_INVALID", message)
}

fn validate_facts(facts: &ApprovalOpenGuardFacts<'_>) -> Result<(), BusinessError> {
    if facts.company_id.trim().is_empty() || facts.company_id.chars().count() > 200 {
        return Err(input_invalid("The approval company is invalid."));
    }
    if facts.record_id.is_empty() {
        return Err(input_invalid("The approval record is invalid."));
    }
    match facts.kind {
        "expense" | "leave" | "leave_cancellation" | "overtime" => {
            if !matches!(facts.phase, "request" | "start" | "completion") {
                return Err(BusinessError::invalid(
                    "OWNER_APPROVAL_PHASE_INVALID",
                    "Use a request, start or completion approval phase.",
                ));
            }
        }
        "task" => {
            if !matches!(facts.phase, "start" | "completion") {
                return Err(BusinessError::invalid(
                    "TASK_APPROVAL_PHASE_INVALID",
                    "Use a start or completion task approval phase.",
                ));
            }
        }
        "legal" => {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "LEGAL_OWNER_REQUIRED",
                "Use the Legal approval endpoint with record access checks.",
            ));
        }
        _ => {
            return Err(BusinessError::invalid(
                "OWNER_APPROVAL_KIND_INVALID",
                "Use an expense, leave, leave_cancellation or overtime approval.",
            ));
        }
    }
    Ok(())
}

fn number(value: i64) -> Value {
    Value::Number(value.into())
}

fn optional(value: Option<&str>) -> Value {
    match value {
        Some(text) => Value::String(text.to_owned()),
        None => Value::Null,
    }
}

fn assertion(
    key: &str,
    step: String,
    condition: &str,
    args: Vec<Value>,
) -> Result<WorkflowWave3Statement, BusinessError> {
    assertion_statement(key, &step, condition, args)
}

/// Retained role permission mapping (`roleGuard`): department and
/// named reviewers exercise the people-manager permission.
fn guard_permission(authority: &str) -> &str {
    if authority == "department" || authority == "named" {
        "people_manager"
    } else {
        authority
    }
}

/// The appointed-HR arm precondition from the retained snapshot
/// shape: `appointmentKind === "hr"` with a string
/// `appointedPersonId` (returns the appointed person id).
fn appointed_person(snapshot_json: Option<&str>) -> Option<String> {
    let value: Value = serde_json::from_str(snapshot_json?).ok()?;
    let object = value.as_object()?;
    if object.get("appointmentKind").and_then(Value::as_str) != Some("hr") {
        return None;
    }
    object
        .get("appointedPersonId")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Pure planner: route checks, then per-step staff/role guards in
/// retained order. No reads, no execution.
pub fn plan_open_approval_guards(
    facts: &ApprovalOpenGuardFacts<'_>,
    conditions: ApprovalGuardConditions,
) -> Result<Vec<WorkflowWave3Statement>, BusinessError> {
    validate_facts(facts)?;
    let mut statements = Vec::new();
    for (index, check) in facts.checks.iter().enumerate() {
        statements.push(assertion(
            facts.key,
            format!("route-snapshot-{index}"),
            &check.query,
            check.args.clone(),
        )?);
    }
    for (ordinal, step) in facts.steps.iter().enumerate() {
        statements.push(assertion(
            facts.key,
            format!("route-staff-{ordinal}"),
            &conditions.staff,
            vec![
                Value::String(step.user_id.clone()),
                Value::String(facts.company_id.to_owned()),
                Value::String(step.user_id.clone()),
                Value::String(facts.company_id.to_owned()),
                number(facts.now),
                number(facts.now),
            ],
        )?);
        if step.authority == "hr_admin" || step.authority == "holding_owner" {
            if step.authority == "hr_admin"
                && let Some(appointed) = appointed_person(step.snapshot_json.as_deref())
            {
                let condition = conditions.appointed.as_deref().ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::Unavailable,
                        "APPROVAL_OPEN_GUARD_UNAVAILABLE",
                        "The appointed-HR guard condition is unavailable.",
                    )
                })?;
                statements.push(assertion(
                    facts.key,
                    format!("route-role-{ordinal}"),
                    condition,
                    vec![
                        Value::String(facts.company_id.to_owned()),
                        Value::String(appointed),
                        Value::String(step.user_id.clone()),
                    ],
                )?);
                continue;
            }
            statements.push(assertion(
                facts.key,
                format!("route-role-{ordinal}"),
                &conditions.role,
                vec![
                    Value::String(step.user_id.clone()),
                    Value::String(facts.company_id.to_owned()),
                    Value::String(guard_permission(&step.authority).to_owned()),
                    number(facts.now),
                    number(facts.now),
                    Value::String(step.authority.clone()),
                    optional(facts.branch_id),
                    optional(facts.department_id),
                ],
            )?);
        }
    }
    Ok(statements)
}

/// Fetch conditions through the bound port and plan the guards.
pub async fn stage_open_approval_guards<P: ApprovalOpenGuardPort>(
    connection: &mut PgConnection,
    port: &P,
    facts: &ApprovalOpenGuardFacts<'_>,
) -> TxResult<Vec<WorkflowWave3Statement>> {
    let conditions = port.guard_conditions(connection, facts.company_id).await?;
    Ok(plan_open_approval_guards(facts, conditions)?)
}

/// First-step notification statements in the retained shape:
/// recipients are the first step's candidates (its approver when
/// none), message by phase, ids supplied by the caller (TS
/// `identifiers.next()` per notification). No steps stages none.
pub fn plan_open_approval_notifications(
    facts: &ApprovalOpenGuardFacts<'_>,
    notification_ids: &[String],
) -> Result<Vec<WorkflowWave3Statement>, BusinessError> {
    validate_facts(facts)?;
    let Some(first) = facts.steps.first() else {
        return Ok(Vec::new());
    };
    let recipients: Vec<&str> = if first.candidate_user_ids.is_empty() {
        vec![first.user_id.as_str()]
    } else {
        first
            .candidate_user_ids
            .iter()
            .map(String::as_str)
            .collect()
    };
    if notification_ids.len() != recipients.len() {
        return Err(input_invalid(
            "Notification identifiers must align with the first-step recipients.",
        ));
    }
    let message = match facts.phase {
        "start" => "Start approval needs your decision",
        "completion" => "Completion approval needs your decision",
        _ => "Request approval needs your decision",
    };
    Ok(recipients
        .into_iter()
        .zip(notification_ids)
        .map(|(user_id, id)| WorkflowWave3Statement {
            sql: "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT DO NOTHING".to_owned(),
            values: vec![
                Value::String(id.clone()),
                Value::String(facts.company_id.to_owned()),
                Value::String(user_id.to_owned()),
                Value::String(facts.kind.to_owned()),
                Value::String(facts.record_id.to_owned()),
                number(facts.record_version),
                Value::String(message.to_owned()),
                number(facts.now),
            ],
        })
        .collect())
}

/// Retained staged-guard denial (`WORK_CONTEXT_CHANGED`, TS
/// command executor mapping for sqlstate 23514).
pub fn guard_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your access changed. Reload and review before retrying.",
    )
}

/// Map one staged-execution failure to the retained taxonomy:
/// check-violation denials become `WORK_CONTEXT_CHANGED` (stale
/// versions and failed authority guards share the one code, as in
/// TS); other persistence failures fail closed unavailable;
/// business errors pass through unchanged.
pub fn map_guard_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Persistence(persistence)
            if persistence.sql_state() == Some("23514") =>
        {
            guard_denied()
        }
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "WORKFLOW_APPROVAL_UNAVAILABLE",
            "The workflow approval is unavailable.",
        ),
        PgTransactionError::Business(error) => error,
    }
}

/// Execute staged guard statements with the retained denial
/// taxonomy (see [`map_guard_error`]). Composition's in-unit
/// executor for open/decision guard staging.
pub async fn execute_approval_open_guards(
    connection: &mut PgConnection,
    statements: &[WorkflowWave3Statement],
) -> Result<(), BusinessError> {
    execute_approval_open_statements(connection, statements)
        .await
        .map_err(map_guard_error)
}

/// Stage (fetch conditions + plan) and execute open guards in one
/// call, in retained order (route checks first).
pub async fn stage_and_execute_open_guards<P: ApprovalOpenGuardPort>(
    connection: &mut PgConnection,
    port: &P,
    facts: &ApprovalOpenGuardFacts<'_>,
) -> Result<Vec<WorkflowWave3Statement>, BusinessError> {
    let statements = stage_open_approval_guards(connection, port, facts)
        .await
        .map_err(map_guard_error)?;
    execute_approval_open_guards(connection, &statements).await?;
    Ok(statements)
}

/// Execute staged statements on the caller's connection in order,
/// renumbering `?` binds to `$n` (the composition executor shape).
/// A denied guard surfaces as the `command_assertions` trigger
/// error (23514), exactly as in-unit in the retained system.
pub async fn execute_approval_open_statements(
    connection: &mut PgConnection,
    statements: &[WorkflowWave3Statement],
) -> TxResult<()> {
    for statement in statements {
        let mut index = 0usize;
        let sql = statement
            .sql
            .chars()
            .map(|ch| {
                if ch == '?' {
                    index += 1;
                    format!("${index}")
                } else {
                    ch.to_string()
                }
            })
            .collect::<String>();
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
        for value in &statement.values {
            query = match value {
                Value::String(text) => query.bind(text.clone()),
                Value::Number(number) => {
                    let integer = number
                        .as_i64()
                        .or_else(|| number.as_u64().and_then(|unsigned| i64::try_from(unsigned).ok()))
                        .ok_or_else(|| {
                            PgTransactionError::Business(BusinessError::invalid(
                                "APPROVAL_OPEN_GUARD_INPUT_INVALID",
                                "Guard binds must be exact integers.",
                            ))
                        })?;
                    query.bind(integer)
                }
                Value::Bool(flag) => query.bind(*flag),
                Value::Null => query.bind(Option::<String>::None),
                Value::Array(_) | Value::Object(_) => {
                    return Err(PgTransactionError::Business(BusinessError::invalid(
                        "APPROVAL_OPEN_GUARD_INPUT_INVALID",
                        "Guard binds must be scalars.",
                    )));
                }
            };
        }
        query
            .execute(&mut *connection)
            .await
            .map_err(PgTransactionError::from)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conditions() -> ApprovalGuardConditions {
        ApprovalGuardConditions {
            staff: "EXISTS(SELECT 1 FROM hr_people WHERE user_id=? AND company_id=?) AND ?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::bigint IS NOT NULL AND ?::bigint IS NOT NULL".into(),
            role: "?::text IS NOT NULL AND ?::text IS NOT NULL AND ? IN ('people_manager','hr_admin','holding_owner') AND ?::bigint IS NOT NULL AND ?::bigint IS NOT NULL AND ?::text IS NOT NULL AND (?::text IS NULL OR TRUE) AND (?::text IS NULL OR TRUE)".into(),
            appointed: Some(
                "?::text IS NOT NULL AND ?::text IS NOT NULL AND ?::text IS NOT NULL".into(),
            ),
        }
    }

    fn step(
        authority: &str,
        user: &str,
        candidates: &[&str],
        snapshot: Option<&str>,
    ) -> StaffApprovalStep {
        StaffApprovalStep {
            user_id: user.into(),
            authority: authority.into(),
            candidate_user_ids: candidates.iter().map(|id| (*id).to_owned()).collect(),
            required_role: None,
            stage: None,
            snapshot_json: snapshot.map(str::to_owned),
        }
    }

    fn facts<'a>(
        steps: &'a [StaffApprovalStep],
        checks: &'a [RouteGuardCheck],
    ) -> ApprovalOpenGuardFacts<'a> {
        ApprovalOpenGuardFacts {
            key: "key-1",
            company_id: "company",
            branch_id: Some("branch-1"),
            department_id: None,
            kind: "expense",
            record_id: "exp-1",
            phase: "request",
            record_version: 7,
            now: 100,
            checks,
            steps,
        }
    }

    fn step_label(statement: &WorkflowWave3Statement) -> &str {
        statement.values[1].as_str().unwrap()
    }

    #[test]
    fn guard_plan_stages_retained_order_labels_and_binds() {
        let steps = vec![
            step("named", "alice", &["alice"], None),
            step("hr_admin", "bob", &["bob"], None),
            step(
                "hr_admin",
                "carol",
                &["carol"],
                Some("{\"appointmentKind\":\"hr\",\"appointedPersonId\":\"person-carol\"}"),
            ),
            step("holding_owner", "dave", &["dave"], None),
        ];
        let checks = vec![RouteGuardCheck {
            query: "EXISTS(SELECT 1 FROM hr_people WHERE user_id=?)".into(),
            args: vec![Value::String("engagement-1".into())],
        }];
        let statements = plan_open_approval_guards(&facts(&steps, &checks), conditions()).unwrap();
        let labels: Vec<&str> = statements.iter().map(step_label).collect();
        assert_eq!(
            labels,
            [
                "route-snapshot-0",
                "route-staff-0",
                "route-staff-1",
                "route-role-1",
                "route-staff-2",
                "route-role-2",
                "route-staff-3",
                "route-role-3",
            ]
        );
        // Staff binds: [user, company, user, company, now, now] after key/step/condition-tail.
        let staff = &statements[1];
        assert!(staff.sql.contains("hr_people"));
        assert_eq!(staff.values[2], Value::String("alice".into()));
        assert_eq!(staff.values[3], Value::String("company".into()));
        assert_eq!(staff.values[6], number(100));
        // Role binds map named/department permissions through people_manager.
        let role = &statements[3];
        assert!(role.sql.contains("people_manager"));
        assert_eq!(role.values[2], Value::String("bob".into()));
        assert_eq!(role.values[4], Value::String("hr_admin".into()));
        assert_eq!(role.values[7], Value::String("hr_admin".into()));
        assert_eq!(role.values[8], Value::String("branch-1".into()));
        assert_eq!(role.values[9], Value::Null);
        // Appointed arm: guard12 binds [company, appointedPersonId, userId].
        let appointed = &statements[5];
        assert!(appointed.sql.contains("CASE WHEN"));
        assert_eq!(appointed.values[2], Value::String("company".into()));
        assert_eq!(appointed.values[3], Value::String("person-carol".into()));
        assert_eq!(appointed.values[4], Value::String("carol".into()));
        // Permission mapping helper.
        assert_eq!(guard_permission("named"), "people_manager");
        assert_eq!(guard_permission("department"), "people_manager");
        assert_eq!(guard_permission("hr_admin"), "hr_admin");
    }

    #[test]
    fn appointed_arm_requires_bound_condition() {
        let steps = vec![step(
            "hr_admin",
            "carol",
            &["carol"],
            Some("{\"appointmentKind\":\"hr\",\"appointedPersonId\":\"person-carol\"}"),
        )];
        let mut missing = conditions();
        missing.appointed = None;
        let error = plan_open_approval_guards(&facts(&steps, &[]), missing).unwrap_err();
        assert_eq!(error.code, "APPROVAL_OPEN_GUARD_UNAVAILABLE");
        // Non-hr snapshots fall back to the role guard.
        let steps = vec![step(
            "hr_admin",
            "carol",
            &["carol"],
            Some("{\"appointmentKind\":\"seat\"}"),
        )];
        let statements = plan_open_approval_guards(&facts(&steps, &[]), conditions()).unwrap();
        assert_eq!(statements.len(), 2);
        assert!(statements[1].sql.contains("people_manager"));
    }

    #[test]
    fn notification_plan_recipients_messages_and_id_alignment() {
        let steps = vec![step("named", "alice", &["alice", "bob"], None)];
        let statements =
            plan_open_approval_notifications(&facts(&steps, &[]), &["n-1".into(), "n-2".into()])
                .unwrap();
        assert_eq!(statements.len(), 2);
        assert_eq!(statements[0].values[2], Value::String("alice".into()));
        assert_eq!(statements[1].values[2], Value::String("bob".into()));
        assert_eq!(
            statements[0].values[6],
            Value::String("Request approval needs your decision".into())
        );
        assert_eq!(statements[0].values[5], number(7));
        // Fallback to the approver when no candidates are declared.
        let bare = vec![step("named", "alice", &[], None)];
        let statements =
            plan_open_approval_notifications(&facts(&bare, &[]), &["n-1".into()]).unwrap();
        assert_eq!(statements.len(), 1);
        // No steps stages nothing; misaligned ids refuse.
        assert!(
            plan_open_approval_notifications(&facts(&[], &[]), &[])
                .unwrap()
                .is_empty()
        );
        let error =
            plan_open_approval_notifications(&facts(&steps, &[]), &["only".into()]).unwrap_err();
        assert_eq!(error.code, "APPROVAL_OPEN_GUARD_INPUT_INVALID");
    }

    #[test]
    fn guard_denial_taxonomy_matches_ts_executor() {
        let denied = guard_denied();
        assert_eq!(denied.kind, FailureKind::Conflict);
        assert_eq!(denied.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(
            denied.message,
            "Your access changed. Reload and review before retrying."
        );
        // Business errors pass through unchanged; non-23514
        // persistence fails closed unavailable.
        let business = BusinessError::new(FailureKind::Forbidden, "X_DENIED", "No.");
        assert_eq!(
            map_guard_error(PgTransactionError::Business(business.clone())),
            business
        );
        let other = map_guard_error(PgTransactionError::Persistence(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "POSTGRES_OPERATION_FAILED",
            ),
        ));
        assert_eq!(other.kind, FailureKind::Unavailable);
        assert_eq!(other.code, "WORKFLOW_APPROVAL_UNAVAILABLE");
    }

    #[test]
    fn registry_conditions_match_owner_pins() {
        use sha2::{Digest, Sha256};
        let conditions = approval_open_guard_conditions("company").unwrap();
        let pin = |text: &str| format!("{:x}", Sha256::digest(text.as_bytes()));
        assert_eq!(conditions.staff.len(), 1318);
        assert_eq!(
            pin(&conditions.staff),
            "d5414674831275d080e180c5eaf298a56b8adfe61fbf0d0ee3bb1a4dcbac6848"
        );
        assert_eq!(conditions.staff.matches('?').count(), 6);
        assert_eq!(conditions.role.len(), 515);
        assert_eq!(
            pin(&conditions.role),
            "9aef7ac64c0d34e512d61b54622d1e718a89440b8231ef0456f93b31edfd9ba8"
        );
        assert_eq!(conditions.role.matches('?').count(), 8);
        let appointed = conditions.appointed.as_deref().unwrap();
        assert_eq!(appointed.len(), 596);
        assert_eq!(
            pin(appointed),
            "51bae8de4e340e435e831e877e1404939f507b314582dfac8713a7f3ada4f1c0"
        );
        assert_eq!(appointed.matches('?').count(), 3);
        fn assert_port<P: ApprovalOpenGuardPort>() {}
        assert_port::<PgApprovalOpenGuards>();
    }

    #[test]
    fn registry_conditions_refuse_unscoped_company() {
        for company in ["", "   "] {
            let error = approval_open_guard_conditions(company).unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.code, "APPROVAL_OPEN_GUARD_UNAVAILABLE");
        }
        let long = "c".repeat(201);
        assert_eq!(
            approval_open_guard_conditions(&long).unwrap_err().code,
            "APPROVAL_OPEN_GUARD_UNAVAILABLE"
        );
        assert!(approval_open_guard_conditions(&"c".repeat(200)).is_ok());
    }

    #[test]
    fn registry_conditions_stage_company_fenced_guards() {
        let steps = vec![
            step("named", "alice", &["alice"], None),
            step("hr_admin", "bob", &["bob"], None),
            step(
                "hr_admin",
                "carol",
                &["carol"],
                Some("{\"appointmentKind\":\"hr\",\"appointedPersonId\":\"person-carol\"}"),
            ),
            step("holding_owner", "dave", &["dave"], None),
        ];
        let conditions = approval_open_guard_conditions("company").unwrap();
        let statements = plan_open_approval_guards(&facts(&steps, &[]), conditions).unwrap();
        assert_eq!(statements.len(), 7);
        for statement in &statements {
            assert_eq!(statement.sql.matches('?').count(), statement.values.len());
        }
        assert!(statements[0].sql.contains("p.company_id=?"));
        assert_eq!(statements[0].values[3], Value::String("company".into()));
        assert_eq!(statements[0].values[5], Value::String("company".into()));
        assert!(statements[2].sql.contains("company_id=?"));
        assert_eq!(statements[2].values[3], Value::String("company".into()));
        assert!(statements[4].sql.contains("seat.company_id=?"));
        assert_eq!(statements[4].values[2], Value::String("company".into()));
    }

    #[test]
    fn guard_plan_refuses_foreign_company_and_unsupported_target() {
        let steps = vec![step("named", "alice", &["alice"], None)];
        let base = facts(&steps, &[]);
        for company in ["", "   "] {
            let mut bad = base.clone();
            bad.company_id = company;
            let error = plan_open_approval_guards(&bad, conditions()).unwrap_err();
            assert_eq!(error.code, "APPROVAL_OPEN_GUARD_INPUT_INVALID");
            assert_eq!(
                plan_open_approval_notifications(&bad, &["n-1".into()]).unwrap_err().code,
                "APPROVAL_OPEN_GUARD_INPUT_INVALID"
            );
        }
        let long = "c".repeat(201);
        let mut bad = base.clone();
        bad.company_id = &long;
        assert_eq!(
            plan_open_approval_guards(&bad, conditions()).unwrap_err().code,
            "APPROVAL_OPEN_GUARD_INPUT_INVALID"
        );
        let mut bad = base.clone();
        bad.record_id = "";
        assert_eq!(
            plan_open_approval_guards(&bad, conditions()).unwrap_err().code,
            "APPROVAL_OPEN_GUARD_INPUT_INVALID"
        );
        let mut bad = base.clone();
        bad.kind = "legal";
        let error = plan_open_approval_guards(&bad, conditions()).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "LEGAL_OWNER_REQUIRED");
        assert_eq!(
            plan_open_approval_notifications(&bad, &["n-1".into()]).unwrap_err().code,
            "LEGAL_OWNER_REQUIRED"
        );
        let mut bad = base.clone();
        bad.kind = "payroll";
        assert_eq!(
            plan_open_approval_guards(&bad, conditions()).unwrap_err().code,
            "OWNER_APPROVAL_KIND_INVALID"
        );
        let mut bad = base.clone();
        bad.kind = "task";
        assert_eq!(
            plan_open_approval_guards(&bad, conditions()).unwrap_err().code,
            "TASK_APPROVAL_PHASE_INVALID"
        );
        let mut bad = base.clone();
        bad.phase = "bogus";
        assert_eq!(
            plan_open_approval_guards(&bad, conditions()).unwrap_err().code,
            "OWNER_APPROVAL_PHASE_INVALID"
        );
        let mut good = base.clone();
        good.kind = "task";
        good.phase = "start";
        assert!(plan_open_approval_guards(&good, conditions()).is_ok());
        assert!(plan_open_approval_notifications(&good, &["n-1".into()]).is_ok());
    }
}
