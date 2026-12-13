//! Owner-local Workforce records-surface read scope (records B19).
//!
//! Rust port of the records-surface branch of the retained
//! TypeScript `workforceSourceReadScope`
//! (`adapters/workforce-record-purchases.ts` lines 54-57, over
//! `source` / `queries` / `actual` at lines 28-51):
//! `(NOT(module_id='people_payroll' AND ({actual})) OR
//! EXISTS({visible}))` where `actual` is the per-kind source-exists
//! OR-chain over hr_time_entries / leave_requests /
//! overtime_requests and `visible` is the `workforce_source_clock`-
//! clocked per-kind UNION ALL of the retained `source()` reads:
//! current-assignment scope (`currentAssignmentReadScope` over the
//! `workforce_actor_scope` lateral) AND the per-kind policy (time:
//! the engagement person or submitter, or any of the
//! `people.time.manage` / `people.compensation.read` /
//! `people.compensation.payroll` current scopes; leave: creator or
//! decider, a `leave` / `leave_cancellation` approval participant,
//! or the `leave.evidence.read` current scope; overtime: creator or
//! an `overtime` participant) AND the `people.workforce` history
//! purchase predicate. The time/leave/overtime `can_act`
//! expressions (new-work vs settle-existing predicates) are part of
//! each retained source read and render verbatim. Purchases render
//! through the Commercial owner planner (`plan_dynamic`
//! `purchase.capability-predicate-eval`).
//!
//! Scope limits: this renders only the enforced-mode records
//! fragment. The retained non-enforced `TRUE` branch (TS line 55),
//! the staff/inbox branch with its roster scope (lines 58-60), and
//! `requireWorkforceWorkspaceRecordRead` / work filtering (lines
//! 62-105) stay with the caller / retained TS.
//!
//! The point gate behind `requireWorkforceWorkspaceRecordRead`
//! (TS `read(actor, kind, id, purchased=false)`, line 62) is
//! rendered by [`workforce_record_read_frag`]: the retained
//! `runtimePredicate` `${current}) AND (${policy}` over the
//! per-kind policy with the call's `src.args` values (time-only
//! `can_act` user binds, branch/department placement, current
//! scope, policy). Composition prepends `[id, company_id]`,
//! splices the predicate into the matching unpurchased fragment
//! template at its marker via `assembled_fragment_read`, and
//! retains the mode / actual-kind / purchase checks.
//!
//! Actor deviation from the payroll-scope actor shape: the retained
//! `currentAssignmentReadScope` reads IAM version pins and an
//! optional work authority (session/revision) and HR appointment
//! version beside the assignment triplet, scope and permissions, so
//! [`WorkforceRecordScopeActor`] carries those facts flattened
//! (`None` = TS `undefined`/`null` bind) and renders the authority
//! and HR-seat arms exactly when they are present.

use erpx_commercial_server::public::owner_read::{
    PURCHASE_CAPABILITY_PREDICATE_EVAL, plan_dynamic,
};
use serde_json::{Value, json};

const CLOCK_NOW_MS: &str =
    "(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)";
const CLOCK_SQL: &str = "floor(extract(epoch FROM clock_timestamp())*1000)::bigint";
const CLOCK_EXPR: &str = "workforce_source_clock.now_ms";
const RECORD_ID: &str = "workspace_records.id";
const RECORD_COMPANY: &str = "workspace_records.company_id";

/// Retained `WorkAuthority` facts (`sessionId`, `revision`,
/// `assignmentVersion`) the current-assignment scope binds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkforceRecordScopeAuthority {
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}

/// The actor facts the retained scope binds: the payroll-scope
/// fields (assignment triplet + scope + permissions) plus the IAM
/// version pins and optional work authority the retained
/// `currentAssignmentReadScope` reads, flattened (`None` renders
/// the TS `null` bind; `hr_appointment_version: None` is TS
/// `undefined` and skips the HR-seat arm). `company_id` is carried
/// for the composition binding; the rendered company expressions
/// stay `workspace_records.company_id` / `workforce_native.company_id`
/// and the `workforce_actor_scope` lateral company, exactly as
/// retained.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkforceRecordScopeActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub authority: Option<WorkforceRecordScopeAuthority>,
    pub queued_assignment_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub identity_version: Option<i64>,
    pub emergency_until: Option<i64>,
    pub hr_appointment_version: Option<i64>,
}

impl WorkforceRecordScopeActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Time,
    Leave,
    Overtime,
}

const KINDS: [Kind; 3] = [Kind::Time, Kind::Leave, Kind::Overtime];

impl Kind {
    fn table(self) -> &'static str {
        match self {
            Self::Time => "hr_time_entries",
            Self::Leave => "leave_requests",
            Self::Overtime => "overtime_requests",
        }
    }
}

/// Retained `actual(id)`: per-kind source-exists OR-chain over the
/// workforce tables in map insertion order.
fn actual_source() -> String {
    KINDS
        .iter()
        .map(|kind| {
            format!(
                "EXISTS(SELECT 1 FROM {} actual_workforce WHERE actual_workforce.id={RECORD_ID})",
                kind.table()
            )
        })
        .collect::<Vec<_>>()
        .join(" OR ")
}

/// `purchasedCapabilityPredicate("workforce_native.company_id",
/// "people.workforce", purpose, "workforce_source_clock.now_ms")`
/// rendered by the Commercial owner planner (byte-exact, no binds).
/// The hardcoded code-owned expressions always plan; the `FALSE`
/// fallback fails closed if the planner ever declines.
fn purchase_predicate(purpose: &str) -> String {
    let values = [
        json!("workforce_native.company_id"),
        json!("people.workforce"),
        json!(purpose),
        json!(CLOCK_EXPR),
    ];
    match plan_dynamic(PURCHASE_CAPABILITY_PREDICATE_EVAL, &values) {
        Some((sql, _)) => sql,
        None => "FALSE".to_owned(),
    }
}

/// Typed bind for an integer revision fact (`None` = SQL NULL),
/// preserving the retained TS `string | number | null` arg types.
fn int_value(value: Option<i64>) -> Value {
    value.map_or(Value::Null, |value| Value::Number(value.into()))
}

/// Option-text bind as a typed value (`None` = SQL NULL).
fn opt_value(value: &Option<String>) -> Value {
    value.clone().map_or(Value::Null, Value::String)
}

/// Text bind for the records-surface `(sql, binds)` shapes:
/// numbers render as decimal text, exactly as the retained
/// `Option<String>` binds did before the typed render existed.
fn bind_value(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        other => Some(other.to_string()),
    }
}

/// Retained `hrSeatExistsSql(seatsFrom, peopleJoin, engagementJoin)`
/// with its three owner projections spliced (authority-seats `s`,
/// active unmerged `hr_people p`, active `hr_engagements e`), exactly
/// as the registered native workforce reads render it.
const HR_SEAT_SQL: &str = "SELECT 1 FROM (SELECT \"company_id\",\"kind\",\"scope_id\",\"version\",\"position_id\",\"person_id\",\"effective_at\" FROM authority_seats) s JOIN (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT \"id\", \"person_id\", \"company_id\", \"branch_id\", \"department_id\", \"worker_type\", \"employment_type\", \"status\", \"start_date\", \"end_date\", \"manager_person_id\", \"job_title\", \"currency\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"pay_group_id\", \"level_id\", \"position_id\", \"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active'";

/// Retained `currentAssignmentReadScope(actor,
/// 'workforce_actor_scope', permission)` render
/// (identity-access `record-source-authority.ts` lines 22-32): the
/// current-assignment EXISTS with version/revision pins, the
/// revoked-session probe, the member-version probe and the emergency
/// window; the work-authority arm when an authority is present and
/// the HR-seat arm when an HR appointment version is present. A
/// mapped-but-unheld permission renders literal `FALSE` with no
/// binds. Binds keep the retained TS types: ids as strings,
/// revision facts as numbers, absent facts as NULL.
/// Crate-visible for the Expense records-search fence
/// (`expense_records_search::expense_current_sql`), which renders
/// the same no-permission scope over `workforce_actor_scope`.
pub(crate) fn current_assignment_values(
    actor: &WorkforceRecordScopeActor,
    permission: Option<&str>,
) -> (String, Vec<Value>) {
    if let Some(permission) = permission {
        if !actor.has_permission(permission) {
            return ("FALSE".to_owned(), Vec::new());
        }
    }
    let assignment_version = actor
        .authority
        .as_ref()
        .map(|authority| authority.assignment_version)
        .or(actor.queued_assignment_version);
    let mut binds: Vec<Value> = vec![
        Value::String(actor.assignment_id.clone()),
        Value::String(actor.user_id.clone()),
        Value::String(actor.role.clone()),
        int_value(assignment_version),
        int_value(assignment_version),
        int_value(actor.role_revision),
        int_value(actor.role_revision),
        actor.authority.as_ref().map_or(Value::Null, |authority| {
            Value::String(authority.session_id.clone())
        }),
        Value::String(actor.company_id.clone()),
        Value::String(actor.user_id.clone()),
        int_value(actor.identity_version),
        Value::String(actor.company_id.clone()),
        Value::String(actor.user_id.clone()),
        int_value(actor.identity_version),
        int_value(actor.emergency_until),
        int_value(actor.emergency_until),
    ];
    let permission_part = match permission {
        Some(permission) => {
            format!(" AND iam_role_allows(g.role,g.company_id,'{permission}')")
        }
        None => String::new(),
    };
    let mut where_sql = format!(
        "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,{CLOCK_SQL}) AND iam_principal_active(g.user_id,g.company_id,{CLOCK_SQL}) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)){permission_part})\n AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>{CLOCK_SQL})"
    );
    if let Some(authority) = &actor.authority {
        where_sql.push_str(&format!(
            " AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>{CLOCK_SQL})"
        ));
        binds.extend([
            Value::String(authority.session_id.clone()),
            Value::String(actor.company_id.clone()),
            Value::String(actor.user_id.clone()),
            Value::String(actor.assignment_id.clone()),
            int_value(Some(authority.revision)),
            int_value(Some(authority.assignment_version)),
        ]);
    }
    if let Some(hr_version) = actor.hr_appointment_version {
        where_sql.push_str(&format!(
            " AND EXISTS({HR_SEAT_SQL} WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<={CLOCK_SQL} AND iam_same_person(p.user_id,?,s.company_id))"
        ));
        binds.extend([
            Value::String(actor.company_id.clone()),
            Value::String(actor.company_id.clone()),
            int_value(Some(hr_version)),
            Value::String(actor.user_id.clone()),
        ]);
    }
    (where_sql, binds)
}

/// Text-bind form of [`current_assignment_values`] for the
/// records-surface shapes (`Vec<Option<String>>`, numbers as
/// decimal text). Crate-visible for the Expense records-search
/// fence, exactly as the pre-typed render was.
pub(crate) fn current_assignment(
    actor: &WorkforceRecordScopeActor,
    permission: Option<&str>,
) -> (String, Vec<Option<String>>) {
    let (where_sql, binds) = current_assignment_values(actor, permission);
    (where_sql, binds.iter().map(bind_value).collect())
}

/// Retained `participantSql(kind, 'workforce_native', '?', '?')`
/// (workflow `approval-participant-projection`): approval-instance
/// participant EXISTS with the approver-union projection and the
/// role-check arm bound to the actor assignment (`aa.id=?`, the
/// second bind per call site: user first, assignment second).
fn participant_sql(kind: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='{kind}' AND ai.record_id=workforce_native.id AND ai.company_id=workforce_native.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,?,ai.company_id)) AND (ast.state IN ('approved','rejected') OR ast.stage='department_approval' AND jsonb_exists(ast.route_snapshot_json::jsonb,'departmentPolicyVersion') OR ast.stage='hr_approval' AND ast.route_snapshot_json::jsonb->>'appointedPersonId' IS NOT NULL OR EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) aa WHERE aa.id=? AND iam_role_allows(aa.role,aa.company_id,'workflow.'||COALESCE(ast.required_role,CASE WHEN ast.authority IN ('named','department') THEN 'people_manager' ELSE ast.authority END)) AND aa.company_id=ai.company_id AND (aa.scope_kind='holding' OR aa.scope_kind='branch' AND aa.scope_node_id=ai.branch_id OR aa.scope_kind='department' AND aa.scope_node_id=ai.department_id))))"
    )
}

/// Retained per-kind `policy` fragment (TS lines 31-37):
/// time is the engagement person or submitter, or any of the
/// `people.time.manage` / `people.compensation.read` /
/// `people.compensation.payroll` current scopes; leave is creator
/// or decider, a `leave` / `leave_cancellation` approval
/// participant, or the `leave.evidence.read` current scope;
/// overtime is creator or an `overtime` participant. A
/// mapped-but-unheld permission renders its `FALSE` arm with no
/// binds, exactly as retained. Binds are typed (`Value`).
fn workforce_policy(actor: &WorkforceRecordScopeActor, kind: Kind) -> (String, Vec<Value>) {
    match kind {
        Kind::Time => {
            let mut binds = vec![
                Value::String(actor.user_id.clone()),
                Value::String(actor.user_id.clone()),
            ];
            let mut perm_wheres = Vec::new();
            for permission in [
                "people.time.manage",
                "people.compensation.read",
                "people.compensation.payroll",
            ] {
                let (where_sql, args) = current_assignment_values(actor, Some(permission));
                perm_wheres.push(format!("({where_sql})"));
                binds.extend(args);
            }
            (
                format!(
                    "(workforce_person.user_id=? OR workforce_native.submitted_by=? OR {})",
                    perm_wheres.join(" OR ")
                ),
                binds,
            )
        }
        Kind::Leave => {
            let (evidence_where, evidence_binds) =
                current_assignment_values(actor, Some("leave.evidence.read"));
            let mut binds = vec![
                Value::String(actor.user_id.clone()),
                Value::String(actor.user_id.clone()),
                Value::String(actor.user_id.clone()),
                Value::String(actor.assignment_id.clone()),
                Value::String(actor.user_id.clone()),
                Value::String(actor.assignment_id.clone()),
            ];
            binds.extend(evidence_binds);
            (
                format!(
                    "(workforce_native.created_by=? OR workforce_native.decided_by=? OR {} OR {} OR ({evidence_where}))",
                    participant_sql("leave"),
                    participant_sql("leave_cancellation")
                ),
                binds,
            )
        }
        Kind::Overtime => (
            format!(
                "(workforce_native.created_by=? OR {})",
                participant_sql("overtime")
            ),
            vec![
                Value::String(actor.user_id.clone()),
                Value::String(actor.user_id.clone()),
                Value::String(actor.assignment_id.clone()),
            ],
        ),
    }
}

/// Retained `source(actor, kind, RECORD_ID, RECORD_COMPANY, true)`
/// (TS lines 28-48): one clocked per-kind visible-source read (the
/// full retained projection incl. `can_act` and `image`) gated by
/// the branch/department placement, the current-assignment scope,
/// the per-kind policy and the people.workforce history predicate.
/// Bind order: time `can_act` binds first, then branch/department
/// placement, then current-assignment binds, then policy binds.
fn source_query(actor: &WorkforceRecordScopeActor, kind: Kind) -> (String, Vec<Option<String>>) {
    let scope_alias = if kind == Kind::Time {
        "workforce_engagement"
    } else {
        "workforce_native"
    };
    let (current_where, current_binds) = current_assignment(actor, None);
    let (policy_where, policy_values) = workforce_policy(actor, kind);
    let policy_binds: Vec<Option<String>> = policy_values.iter().map(bind_value).collect();
    let (can_act, can_binds) = match kind {
        Kind::Time => (
            format!(
                "CASE WHEN workforce_native.status='submitted' AND workforce_native.submitted_by<>? AND workforce_person.user_id<>? THEN {} ELSE {} END",
                purchase_predicate("settle-existing"),
                purchase_predicate("new-work")
            ),
            vec![Some(actor.user_id.clone()), Some(actor.user_id.clone())],
        ),
        Kind::Leave | Kind::Overtime => (
            format!(
                "CASE WHEN workforce_native.state IN ('draft','rejected') THEN {} ELSE {} END",
                purchase_predicate("new-work"),
                purchase_predicate("settle-existing")
            ),
            Vec::new(),
        ),
    };
    let state_expr = if kind == Kind::Time {
        "workforce_native.status"
    } else {
        "workforce_native.state"
    };
    let legacy_join = if kind == Kind::Leave {
        "LEFT JOIN employees legacy ON legacy.id=workforce_native.employee_id AND legacy.company_id=workforce_native.company_id"
    } else {
        ""
    };
    let person_expr = if kind == Kind::Leave {
        "COALESCE(workforce_native.person_id,workforce_engagement.person_id,legacy.person_id)"
    } else {
        "workforce_engagement.person_id"
    };
    let presence = if kind == Kind::Leave {
        "(workforce_native.engagement_id IS NULL OR workforce_engagement.id IS NOT NULL) AND (workforce_person.id IS NOT NULL OR legacy.id IS NOT NULL)"
    } else {
        "workforce_engagement.id IS NOT NULL AND workforce_person.id IS NOT NULL"
    };
    let sql = format!(
        "SELECT workforce_native.id,workforce_native.company_id,{scope_alias}.branch_id,{scope_alias}.department_id,{state_expr} state,{can_act} can_act,jsonb_build_object('source',to_jsonb(workforce_native),'engagement',to_jsonb(workforce_engagement),'person',jsonb_build_object('id',workforce_person.id,'companyId',workforce_person.company_id,'userId',workforce_person.user_id,'status',workforce_person.status,'mergedIntoId',workforce_person.merged_into_id))::text image\n FROM {} workforce_native {legacy_join}\n LEFT JOIN hr_engagements workforce_engagement ON workforce_engagement.id=workforce_native.engagement_id AND workforce_engagement.company_id=workforce_native.company_id\n LEFT JOIN hr_people workforce_person ON workforce_person.id={person_expr} AND workforce_person.company_id=workforce_native.company_id\n CROSS JOIN workforce_source_clock CROSS JOIN LATERAL(SELECT workforce_native.company_id,{scope_alias}.branch_id,{scope_alias}.department_id)workforce_actor_scope\n WHERE workforce_native.id={RECORD_ID} AND workforce_native.company_id={RECORD_COMPANY} AND {presence}\n AND (?::text IS NULL OR {scope_alias}.branch_id=?) AND (?::text IS NULL OR {scope_alias}.department_id=?) AND ({current_where}) AND ({policy_where}) AND {}",
        kind.table(),
        purchase_predicate("history")
    );
    let mut binds = can_binds;
    binds.extend([
        actor.branch_id.clone(),
        actor.branch_id.clone(),
        actor.department_id.clone(),
        actor.department_id.clone(),
    ]);
    binds.extend(current_binds);
    binds.extend(policy_binds);
    (sql, binds)
}

/// Retained `queries(actor, kinds, RECORD_ID, RECORD_COMPANY)`
/// (TS line 50): the materialized-clock CTE over the per-kind
/// UNION ALL, binds concatenated in kind order. The retained
/// template splices the clock with no space after `MATERIALIZED`.
fn visible(actor: &WorkforceRecordScopeActor) -> (String, Vec<Option<String>>) {
    let mut queries = Vec::new();
    let mut binds = Vec::new();
    for kind in KINDS {
        let (sql, args) = source_query(actor, kind);
        queries.push(sql);
        binds.extend(args);
    }
    (
        format!(
            "WITH workforce_source_clock AS MATERIALIZED{CLOCK_NOW_MS} {}",
            queries.join(" UNION ALL ")
        ),
        binds,
    )
}

/// Records-surface Workforce read-scope fragment for
/// `workspace_records` rows:
/// `(NOT(module_id='people_payroll' AND ({actual})) OR
/// EXISTS({visible}))`. Placeholder (`?`) order equals the returned
/// bind order: per kind (time, leave, overtime) the time `can_act`
/// binds (time only), branch/department placement, current-
/// assignment binds, then policy binds.
pub fn workforce_source_read_scope_records(
    actor: &WorkforceRecordScopeActor,
) -> (String, Vec<Option<String>>) {
    let (visible_sql, binds) = visible(actor);
    let sql = format!(
        "(NOT(module_id='people_payroll' AND ({})) OR EXISTS({visible_sql}))",
        actual_source()
    );
    (sql, binds)
}

fn parse_kind(kind: &str) -> Option<Kind> {
    match kind {
        "time" => Some(Kind::Time),
        "leave" => Some(Kind::Leave),
        "overtime" => Some(Kind::Overtime),
        _ => None,
    }
}

/// Unpurchased fragment-read kind for a workforce record kind
/// (`time` / `leave` / `overtime`), for splicing
/// [`workforce_record_read_frag`]'s predicate via
/// `assembled_fragment_read`. `None` for every other discriminator.
pub fn workforce_record_unpurchased_frag_kind(kind: &str) -> Option<&'static str> {
    use crate::adapters::native_read_sql::{
        RD_WORKFORCE_RECORD_LEAVE_UNPURCHASED_FRAG, RD_WORKFORCE_RECORD_OVERTIME_UNPURCHASED_FRAG,
        RD_WORKFORCE_RECORD_TIME_UNPURCHASED_FRAG,
    };
    Some(match parse_kind(kind)? {
        Kind::Time => RD_WORKFORCE_RECORD_TIME_UNPURCHASED_FRAG,
        Kind::Leave => RD_WORKFORCE_RECORD_LEAVE_UNPURCHASED_FRAG,
        Kind::Overtime => RD_WORKFORCE_RECORD_OVERTIME_UNPURCHASED_FRAG,
    })
}

/// Point-gate read fragment for `requireWorkforceWorkspaceRecordRead`
/// (TS `read(actor, kind, id, purchased=false)`,
/// `workforce-record-purchases.ts` line 62): renders the retained
/// `runtimePredicate` `${current.where}) AND (${policy.where}`
/// (current-assignment scope with no permission, AND the per-kind
/// policy) together with the call's `src.args` values in retained
/// order — time-only `can_act` user binds first, then
/// `[branch, branch, department, department]`, then current-scope
/// binds, then policy binds. Binds keep the retained TS types
/// (strings, numbers for revision facts, NULL for absent facts);
/// a mapped-but-unheld permission renders its `FALSE` arm with no
/// binds.
///
/// The returned values exclude the leading `[id, company_id]`
/// binds: composition prepends them (so the full envelope is
/// `[id, company_id, ...values]`, arity
/// `statement.bind_count + predicate.matches('?')`), splices the
/// raw predicate into the unpurchased template selected by
/// [`workforce_record_unpurchased_frag_kind`] at its
/// `__ERPX_PURCHASE_FRAGMENT__` marker via
/// `crate::adapters::native_read_sql::assembled_fragment_read`,
/// and retains the mode / actual-kind / purchase checks. An
/// unknown kind fails closed as `([], "FALSE")`.
pub fn workforce_record_read_frag(
    actor: &WorkforceRecordScopeActor,
    kind: &str,
) -> (Vec<Value>, String) {
    let Some(kind) = parse_kind(kind) else {
        return (Vec::new(), "FALSE".to_owned());
    };
    let (current_where, current_values) = current_assignment_values(actor, None);
    let (policy_where, policy_values) = workforce_policy(actor, kind);
    let mut values = Vec::new();
    if kind == Kind::Time {
        values.push(Value::String(actor.user_id.clone()));
        values.push(Value::String(actor.user_id.clone()));
    }
    values.push(opt_value(&actor.branch_id));
    values.push(opt_value(&actor.branch_id));
    values.push(opt_value(&actor.department_id));
    values.push(opt_value(&actor.department_id));
    values.extend(current_values);
    values.extend(policy_values);
    let runtime_predicate = format!("{current_where}) AND ({policy_where}");
    (values, runtime_predicate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(permissions: &[&str]) -> WorkforceRecordScopeActor {
        WorkforceRecordScopeActor {
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment-1".into(),
            user_id: "user-1".into(),
            role: "workforce_role".into(),
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
            authority: None,
            queued_assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
        }
    }

    const ALL_PERMS: &[&str] = &[
        "people.time.manage",
        "people.compensation.read",
        "people.compensation.payroll",
        "leave.evidence.read",
    ];

    fn rich() -> WorkforceRecordScopeActor {
        WorkforceRecordScopeActor {
            authority: Some(WorkforceRecordScopeAuthority {
                session_id: "session-1".into(),
                revision: 3,
                assignment_version: 7,
            }),
            queued_assignment_version: Some(5),
            role_revision: Some(11),
            identity_version: Some(13),
            emergency_until: Some(17),
            hr_appointment_version: Some(19),
            ..plain(&[])
        }
    }

    #[test]
    fn not_actual_shape_and_visible_clock() {
        let (sql, _) = workforce_source_read_scope_records(&plain(&[]));
        assert!(
            sql.starts_with("(NOT(module_id='people_payroll' AND (EXISTS(SELECT 1 FROM hr_time_entries actual_workforce WHERE actual_workforce.id=workspace_records.id) OR EXISTS(SELECT 1 FROM leave_requests actual_workforce WHERE actual_workforce.id=workspace_records.id) OR EXISTS(SELECT 1 FROM overtime_requests actual_workforce WHERE actual_workforce.id=workspace_records.id))) OR EXISTS(WITH workforce_source_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT workforce_native.id,workforce_native.company_id,workforce_engagement.branch_id,workforce_engagement.department_id,workforce_native.status state,CASE WHEN workforce_native.status='submitted' AND workforce_native.submitted_by<>? AND workforce_person.user_id<>? THEN "),
            "shape: {}",
            &sql[..sql.len().min(300)]
        );
        assert!(sql.ends_with("))"));
        for needle in [
            "can_act,jsonb_build_object('source',to_jsonb(workforce_native),'engagement',to_jsonb(workforce_engagement),'person',jsonb_build_object('id',workforce_person.id,'companyId',workforce_person.company_id,'userId',workforce_person.user_id,'status',workforce_person.status,'mergedIntoId',workforce_person.merged_into_id))::text image\n FROM hr_time_entries workforce_native \n LEFT JOIN hr_engagements workforce_engagement",
            "LEFT JOIN hr_people workforce_person ON workforce_person.id=workforce_engagement.person_id AND workforce_person.company_id=workforce_native.company_id\n CROSS JOIN workforce_source_clock CROSS JOIN LATERAL(SELECT workforce_native.company_id,workforce_engagement.branch_id,workforce_engagement.department_id)workforce_actor_scope\n WHERE workforce_native.id=workspace_records.id AND workforce_native.company_id=workspace_records.company_id AND workforce_engagement.id IS NOT NULL AND workforce_person.id IS NOT NULL\n AND (?::text IS NULL OR workforce_engagement.branch_id=?) AND (?::text IS NULL OR workforce_engagement.department_id=?) AND (",
            "(workforce_person.user_id=? OR workforce_native.submitted_by=? OR (FALSE) OR (FALSE) OR (FALSE))",
            "workforce_native.status state,CASE WHEN workforce_native.status='submitted'",
            "FROM leave_requests workforce_native LEFT JOIN employees legacy ON legacy.id=workforce_native.employee_id AND legacy.company_id=workforce_native.company_id\n LEFT JOIN hr_engagements workforce_engagement",
            "workforce_person.id=COALESCE(workforce_native.person_id,workforce_engagement.person_id,legacy.person_id)",
            "(workforce_native.engagement_id IS NULL OR workforce_engagement.id IS NOT NULL) AND (workforce_person.id IS NOT NULL OR legacy.id IS NOT NULL)",
            "workforce_native.state state,CASE WHEN workforce_native.state IN ('draft','rejected') THEN ",
            "(workforce_native.created_by=? OR workforce_native.decided_by=? OR ",
            "ai.record_type='leave' AND ai.record_id=workforce_native.id",
            "ai.record_type='leave_cancellation' AND ai.record_id=workforce_native.id",
            "ai.record_type='overtime' AND ai.record_id=workforce_native.id",
            "FROM overtime_requests workforce_native \n LEFT JOIN hr_engagements workforce_engagement",
            "CROSS JOIN LATERAL(SELECT workforce_native.company_id,workforce_native.branch_id,workforce_native.department_id)workforce_actor_scope",
            "company_package_history_rights",
            "workforce_source_clock.now_ms",
            "purchase.package_id='people-workforce'",
        ] {
            assert!(sql.contains(needle), "missing {needle}");
        }
        assert_eq!(sql.matches(" UNION ALL ").count(), 2);
        // The history predicate per kind carries the history-rights
        // union for both the people-workforce purchase and its
        // 'people' parent (2 per kind); all nine purchase renders
        // (can_act arms + history) name the people-workforce package
        // via the planner.
        assert_eq!(sql.matches("company_package_history_rights").count(), 6);
        assert_eq!(sql.matches("purchase.package_id='people-workforce'").count(), 9);
        assert_eq!(sql.matches("WITH workforce_source_clock").count(), 1);
    }

    #[test]
    fn placeholders_match_binds_for_each_branch() {
        // Plain current scope = 16 binds; authority adds 6, HR adds 4.
        // plain:      time 2+4+16+2=24, leave 4+16+6=26, overtime 4+16+3=23
        // full perms: time +3*16 perm scopes, leave +16 evidence scope
        // rich:       current 26 per kind, no permissions
        let mut authority_only = plain(&[]);
        authority_only.authority = Some(WorkforceRecordScopeAuthority {
            session_id: "session-1".into(),
            revision: 3,
            assignment_version: 7,
        });
        let mut hr_only = plain(&[]);
        hr_only.hr_appointment_version = Some(19);
        let cases: Vec<(WorkforceRecordScopeActor, usize)> = vec![
            (plain(&[]), 73),
            (plain(ALL_PERMS), 137),
            (rich(), 103),
            (authority_only, 91),
            (hr_only, 85),
        ];
        for (who, expected) in &cases {
            let (sql, binds) = workforce_source_read_scope_records(who);
            assert_eq!(
                sql.matches('?').count(),
                binds.len(),
                "branch perms={:?} authority={:?} hr={:?}",
                who.permissions,
                who.authority.is_some(),
                who.hr_appointment_version
            );
            assert_eq!(binds.len(), *expected, "perms={:?}", who.permissions);
        }
        // Permission literals appear only where the permission is held.
        let (sql, _) = workforce_source_read_scope_records(&plain(ALL_PERMS));
        for permission in ALL_PERMS {
            assert!(
                sql.contains(&format!(
                    "iam_role_allows(g.role,g.company_id,'{permission}')"
                )),
                "missing {permission}"
            );
        }
        let (sql, _) = workforce_source_read_scope_records(&plain(&[]));
        assert!(!sql.contains("iam_role_allows(g.role,g.company_id,'people.time.manage')"));
        assert!(!sql.contains("iam_role_allows(g.role,g.company_id,'leave.evidence.read')"));
        // The rich actor renders both optional current-scope arms.
        let (sql, _) = workforce_source_read_scope_records(&rich());
        assert!(sql.contains("FROM active_work_contexts c WHERE c.session_id=?"));
        assert!(sql.contains("FROM authority_seats) s JOIN"));
        assert!(sql.contains("s.kind='hr' AND s.scope_id=? AND s.version=?"));
        let (sql, _) = workforce_source_read_scope_records(&plain(&[]));
        assert!(!sql.contains("active_work_contexts"));
        assert!(!sql.contains("authority_seats"));
    }

    #[test]
    fn bind_order_is_kind_then_source_order() {
        let (sql, binds) = workforce_source_read_scope_records(&plain(&[]));
        // Time: can_act user binds first, then placement, then current.
        assert_eq!(binds[0], Some("user-1".to_owned()));
        assert_eq!(binds[1], Some("user-1".to_owned()));
        assert_eq!(binds[2], None);
        assert_eq!(binds[5], None);
        assert_eq!(binds[6], Some("assignment-1".to_owned()));
        assert_eq!(binds[7], Some("user-1".to_owned()));
        assert_eq!(binds[8], Some("workforce_role".to_owned()));
        assert_eq!(binds[9], None);
        assert_eq!(binds[14], Some("company".to_owned()));
        // Time policy: person user, submitted_by user.
        assert_eq!(binds[22], Some("user-1".to_owned()));
        assert_eq!(binds[23], Some("user-1".to_owned()));
        // Leave starts at 24: placement, current, then policy
        // created/decided/participant(user,assignment)x2.
        assert_eq!(binds[28], Some("assignment-1".to_owned()));
        assert_eq!(binds[44], Some("user-1".to_owned()));
        assert_eq!(binds[45], Some("user-1".to_owned()));
        assert_eq!(binds[46], Some("user-1".to_owned()));
        assert_eq!(binds[47], Some("assignment-1".to_owned()));
        assert_eq!(binds[49], Some("assignment-1".to_owned()));
        // Overtime starts at 50; policy creator/participant at the end.
        assert_eq!(binds[54], Some("assignment-1".to_owned()));
        assert_eq!(binds[70], Some("user-1".to_owned()));
        assert_eq!(binds[71], Some("user-1".to_owned()));
        assert_eq!(binds[72], Some("assignment-1".to_owned()));
        assert_eq!(binds.len(), 73);
        assert_eq!(sql.matches('?').count(), 73);
        // Rich actor: authority assignment_version (7) wins over the
        // queued pin (5) in the initial pair; tail binds follow.
        let (_, binds) = workforce_source_read_scope_records(&rich());
        assert_eq!(binds[9], Some("7".to_owned()));
        assert_eq!(binds[10], Some("7".to_owned()));
        assert_eq!(binds[11], Some("11".to_owned()));
        assert_eq!(binds[13], Some("session-1".to_owned()));
        assert_eq!(binds[16], Some("13".to_owned()));
        assert_eq!(binds[20], Some("17".to_owned()));
        assert_eq!(binds[22], Some("session-1".to_owned()));
        assert_eq!(binds[26], Some("3".to_owned()));
        assert_eq!(binds[27], Some("7".to_owned()));
        assert_eq!(binds[30], Some("19".to_owned()));
        assert_eq!(binds[31], Some("user-1".to_owned()));
        assert_eq!(binds.len(), 103);
    }

    fn num(value: i64) -> Value {
        Value::Number(value.into())
    }

    fn text(value: &str) -> Value {
        Value::String(value.to_owned())
    }

    #[test]
    fn read_frag_bind_counts_and_envelope_arity() {
        use crate::adapters::native_read_sql::{assembled_fragment_read, read_statement};
        // Plain current = 16 binds; rich current = 26 (authority +6, HR +4).
        // time:   can_act 2 + placement 4 + current + policy (2, +48 perms)
        // leave:  placement 4 + current + policy (6, +16 evidence)
        // overtime: placement 4 + current + policy 3
        let cases: Vec<(WorkforceRecordScopeActor, [&str; 3], [usize; 3])> = vec![
            (plain(&[]), ["time", "leave", "overtime"], [24, 26, 23]),
            (
                plain(ALL_PERMS),
                ["time", "leave", "overtime"],
                [72, 42, 23],
            ),
            (rich(), ["time", "leave", "overtime"], [34, 36, 33]),
        ];
        for (who, kinds, expected) in &cases {
            for (kind, want) in kinds.iter().zip(expected.iter()) {
                let (values, predicate) = workforce_record_read_frag(who, kind);
                assert_eq!(
                    values.len(),
                    *want,
                    "kind={kind} perms={:?}",
                    who.permissions
                );
                let stmt_kind = workforce_record_unpurchased_frag_kind(kind)
                    .unwrap_or_else(|| panic!("kind {kind} must map"));
                let statement = read_statement(stmt_kind).expect("template registered");
                // Full envelope [id, company_id, ...values] arity is the
                // native fragment-read check.
                assert_eq!(
                    values.len() + 2,
                    statement.bind_count + predicate.matches('?').count(),
                    "kind={kind}"
                );
                let assembled = assembled_fragment_read(stmt_kind, &predicate)
                    .expect("fragment kind registered")
                    .expect("predicate splices");
                assert!(assembled.contains(&predicate), "kind={kind}");
                assert!(!assembled.contains("__ERPX_PURCHASE_FRAGMENT__"));
            }
        }
    }

    #[test]
    fn read_frag_predicate_shape_current_and_policy() {
        let who = plain(ALL_PERMS);
        let needles: [(&str, &str); 3] = [
            (
                "time",
                ") AND ((workforce_person.user_id=? OR workforce_native.submitted_by=? OR ",
            ),
            (
                "leave",
                ") AND ((workforce_native.created_by=? OR workforce_native.decided_by=? OR ",
            ),
            ("overtime", ") AND ((workforce_native.created_by=? OR "),
        ];
        for (kind, needle) in needles {
            let (_, predicate) = workforce_record_read_frag(&who, kind);
            assert!(
                predicate.starts_with(
                    "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id"
                ),
                "kind={kind} current head"
            );
            assert!(predicate.contains(needle), "kind={kind} policy head");
            assert!(predicate.ends_with(')'), "kind={kind} policy tail");
            assert!(!predicate.contains(';'), "kind={kind} splice guard");
        }
        let (_, time) = workforce_record_read_frag(&who, "time");
        for permission in [
            "people.time.manage",
            "people.compensation.read",
            "people.compensation.payroll",
        ] {
            assert!(
                time.contains(&format!(
                    "iam_role_allows(g.role,g.company_id,'{permission}')"
                )),
                "missing {permission}"
            );
        }
        let (_, leave) = workforce_record_read_frag(&who, "leave");
        assert!(leave.contains("ai.record_type='leave' AND ai.record_id=workforce_native.id"));
        assert!(
            leave.contains(
                "ai.record_type='leave_cancellation' AND ai.record_id=workforce_native.id"
            )
        );
        assert!(leave.contains("iam_role_allows(g.role,g.company_id,'leave.evidence.read')"));
        let (_, overtime) = workforce_record_read_frag(&who, "overtime");
        assert!(
            overtime.contains("ai.record_type='overtime' AND ai.record_id=workforce_native.id")
        );
        // The no-permission current scope carries no role-allow literal.
        let (_, plain_time) = workforce_record_read_frag(&plain(&[]), "time");
        assert!(!plain_time.contains("iam_role_allows(g.role,g.company_id,'people.time.manage')"));
    }

    #[test]
    fn read_frag_permission_missing_false_arms() {
        let (_, time) = workforce_record_read_frag(&plain(&[]), "time");
        assert!(time.contains(
            "(workforce_person.user_id=? OR workforce_native.submitted_by=? OR (FALSE) OR (FALSE) OR (FALSE))"
        ));
        let (_, leave) = workforce_record_read_frag(&plain(&[]), "leave");
        assert!(
            leave.ends_with("OR (FALSE))"),
            "evidence FALSE arm: {leave}"
        );
        // One held permission renders its scope; the rest stay FALSE.
        let mut only_manage = plain(&[]);
        only_manage.permissions = vec!["people.time.manage".to_owned()];
        let (values, time) = workforce_record_read_frag(&only_manage, "time");
        assert_eq!(values.len(), 40);
        assert!(time.contains("iam_role_allows(g.role,g.company_id,'people.time.manage')"));
        assert_eq!(time.matches("(FALSE)").count(), 2);
        // Evidence held alone lifts the leave FALSE arm (+16 binds).
        let mut only_evidence = plain(&[]);
        only_evidence.permissions = vec!["leave.evidence.read".to_owned()];
        let (values, leave) = workforce_record_read_frag(&only_evidence, "leave");
        assert_eq!(values.len(), 42);
        assert!(leave.contains("iam_role_allows(g.role,g.company_id,'leave.evidence.read')"));
        assert!(!leave.ends_with("OR (FALSE))"));
    }

    #[test]
    fn read_frag_bind_order_and_types() {
        let mut placed = plain(&[]);
        placed.branch_id = Some("branch-1".to_owned());
        placed.department_id = Some("dept-1".to_owned());
        // Time: can_act user binds, placement, current, policy.
        let (values, _) = workforce_record_read_frag(&placed, "time");
        assert_eq!(values[0], text("user-1"));
        assert_eq!(values[1], text("user-1"));
        assert_eq!(values[2], text("branch-1"));
        assert_eq!(values[3], text("branch-1"));
        assert_eq!(values[4], text("dept-1"));
        assert_eq!(values[5], text("dept-1"));
        assert_eq!(values[6], text("assignment-1"));
        assert_eq!(values[7], text("user-1"));
        assert_eq!(values[8], text("workforce_role"));
        assert_eq!(values[9], Value::Null);
        assert_eq!(values[13], Value::Null);
        assert_eq!(values[14], text("company"));
        assert_eq!(values[22], text("user-1"));
        assert_eq!(values[23], text("user-1"));
        // Leave: placement, current, then policy
        // created/decided/participant(user,assignment)x2.
        let (values, _) = workforce_record_read_frag(&placed, "leave");
        assert_eq!(values[0], text("branch-1"));
        assert_eq!(values[4], text("assignment-1"));
        assert_eq!(values[20], text("user-1"));
        assert_eq!(values[21], text("user-1"));
        assert_eq!(values[22], text("user-1"));
        assert_eq!(values[23], text("assignment-1"));
        assert_eq!(values[24], text("user-1"));
        assert_eq!(values[25], text("assignment-1"));
        assert_eq!(values.len(), 26);
        // Overtime: policy creator/participant at the end.
        let (values, _) = workforce_record_read_frag(&placed, "overtime");
        assert_eq!(values[20], text("user-1"));
        assert_eq!(values[21], text("user-1"));
        assert_eq!(values[22], text("assignment-1"));
        assert_eq!(values.len(), 23);
        // Rich actor: revision facts bind as numbers, authority and
        // HR-seat tails follow the 16 base current binds.
        let (values, predicate) = workforce_record_read_frag(&rich(), "time");
        assert_eq!(values[9], num(7));
        assert_eq!(values[10], num(7));
        assert_eq!(values[11], num(11));
        assert_eq!(values[13], text("session-1"));
        assert_eq!(values[16], num(13));
        assert_eq!(values[20], num(17));
        assert_eq!(values[22], text("session-1"));
        assert_eq!(values[26], num(3));
        assert_eq!(values[27], num(7));
        assert_eq!(values[30], num(19));
        assert_eq!(values[31], text("user-1"));
        assert!(predicate.contains("FROM active_work_contexts c WHERE c.session_id=?"));
        assert!(predicate.contains("FROM authority_seats) s JOIN"));
    }

    #[test]
    fn read_frag_unknown_kind_fails_closed() {
        assert_eq!(
            workforce_record_unpurchased_frag_kind("time"),
            Some("people_payroll_rd_workforce_record_time_unpurchased_frag")
        );
        assert_eq!(
            workforce_record_unpurchased_frag_kind("leave"),
            Some("people_payroll_rd_workforce_record_leave_unpurchased_frag")
        );
        assert_eq!(
            workforce_record_unpurchased_frag_kind("overtime"),
            Some("people_payroll_rd_workforce_record_overtime_unpurchased_frag")
        );
        assert_eq!(workforce_record_unpurchased_frag_kind("time_entry"), None);
        let (values, predicate) = workforce_record_read_frag(&plain(&[]), "bogus");
        assert!(values.is_empty());
        assert_eq!(predicate, "FALSE");
    }
}
