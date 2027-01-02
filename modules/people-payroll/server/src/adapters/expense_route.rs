//! Owner-local expense route-stack facts for Workflow spending routes.
//!
//! Exact Rust port of the retained TypeScript route stack
//! (`application/expense-routing.ts` over `adapters/expense-routing.ts`):
//!
//! * modern `expenseRoute` — profile roster/`reportingIssues` with the
//!   spending-template exception, the Organization department route, the
//!   scoped requester check, then independent Accounting preparer /
//!   approver (Level 1-4) spending users;
//! * `legacyExpenseRoute` — department-active, staff-level ranks,
//!   highest-rank department head with reporting-chain / holding-owner
//!   fallbacks, then the three finance role pools;
//! * `spendingStepCandidates` / `expensePoolCandidates` — saved-pool
//!   revalidation against current spending users, person identities and
//!   the independent-Accounting rules.
//!
//! Plan reuse (no SQL is retyped here):
//! * template + active level ranks are parsed from the registered
//!   `RD_EXPENSE_AUTHORITY_SNAPSHOT` plan (its `template` / `levels`
//!   members), executed via [`crate::adapters::native_read_sql::read_statement`];
//! * the route claim is the registered `RD_EXPENSE_ROUTE_CLAIM` plan;
//! * roster people/positions and the workflow role-user set come from
//!   [`super::spending_users`] (`roster_facts` / `workflow_role_users` /
//!   `spending_users`), whose statements stay byte-identical there;
//! * `staffPeople` rows come from [`super::staff_facts::staff_people`].
//!
//! Cross-owner steps stay behind injected ports on the caller's
//! connection, exactly as the retained `ExpenseRoutingPorts` injects
//! them: [`ExpenseDepartmentPort`] (Organization department route /
//! step eligibility / active-department) and [`ExpenseIdentityPort`]
//! (Identity Access person identities). Composition binds those to the
//! Organization / Identity Access owners; the defaults fail loud.
//!
//! Blocked routes mirror the retained `{ steps: [], blockedReason }`
//! shape: business-rule messages become `blocked_reason`, while
//! persistence failures propagate as transaction errors.
use crate::adapters::leave_flow_guard::{people_enforcement_mode, purchased_decisions};
use crate::adapters::native_read_sql::{
    RD_EXPENSE_AUTHORITY_SNAPSHOT, RD_EXPENSE_PURCHASE_AUTHORITY,
    RD_EXPENSE_PURCHASE_AUTHORITY_CONTEXT, RD_EXPENSE_ROUTE_CLAIM, read_statement,
};
use crate::adapters::spending_users::{
    SpendingScope, reporting_issues, roster_facts, spending_users, today_of, workflow_role_users,
};
use crate::adapters::staff_facts::{StaffPersonFact, staff_people};
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, Row};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// A caller-connection port future (Organization / Identity Access binds).
pub type ExpensePortFuture<'a, T> = Pin<Box<dyn Future<Output = TxResult<T>> + Send + 'a>>;

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

// ---------------------------------------------------------------------------
// Facts
// ---------------------------------------------------------------------------

/// The retained `SpendingKind` discriminators.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpendingKind {
    Expense,
    Purchase,
    Payment,
}

impl SpendingKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Expense => "expense",
            Self::Purchase => "purchase",
            Self::Payment => "payment",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "expense" => Some(Self::Expense),
            "purchase" => Some(Self::Purchase),
            "payment" => Some(Self::Payment),
            _ => None,
        }
    }
}

/// One spending-template exception (retained camelCase JSON shape).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpendingExceptionFact {
    pub position_id: Option<String>,
    pub request_kind: Option<String>,
    pub action: String,
    pub supervisor_user_id: Option<String>,
    pub reason: String,
}

impl SpendingExceptionFact {
    pub fn to_value(&self) -> Value {
        json!({
            "positionId": self.position_id,
            "requestKind": self.request_kind,
            "action": self.action,
            "supervisorUserId": self.supervisor_user_id,
            "reason": self.reason,
        })
    }
}

/// The retained `SpendingTemplate` read shape. A company with no
/// published template reads as version 1 with the retained default reason.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SpendingTemplateFact {
    pub version: i64,
    pub exceptions: Vec<SpendingExceptionFact>,
    pub reason: String,
}

/// One active staff-level rank (`activeStaffLevelRanks` projection).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LevelRankFact {
    pub id: String,
    pub rank: i64,
}

/// One resolved route step (retained `RouteStep` subset).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RouteStepFact {
    pub user_id: String,
    pub authority: String,
    pub candidate_user_ids: Vec<String>,
    pub required_role: Option<String>,
    pub stage: Option<String>,
    pub snapshot: Option<Value>,
}

/// The department-route port result (retained `ExpenseRoutePlan` subset
/// without the commit guards, which stay with the expense command path).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepartmentRouteInput {
    pub scope: SpendingScope,
    pub steps: Vec<RouteStepFact>,
    pub blocked_reason: Option<String>,
}

/// The resolved (or blocked) expense route.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseRouteFact {
    pub scope: SpendingScope,
    pub steps: Vec<RouteStepFact>,
    pub blocked_reason: Option<String>,
}

impl ExpenseRouteFact {
    fn blocked(scope: SpendingScope, reason: impl Into<String>) -> Self {
        Self {
            scope,
            steps: Vec::new(),
            blocked_reason: Some(reason.into()),
        }
    }
}

/// A saved approval step as the candidate revalidation consumes it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SavedStepFact {
    pub stage: Option<String>,
    pub required_role: Option<String>,
    pub candidate_user_ids: Vec<String>,
    pub snapshot: Option<Value>,
}

/// One saved approval step row for pool-candidate revalidation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PoolStepFact {
    pub ordinal: i64,
    pub approver_user_id: String,
    pub state: String,
    pub stage: Option<String>,
    pub required_role: Option<String>,
    pub candidate_user_ids: Vec<String>,
    pub snapshot: Option<Value>,
}

/// The approval instance scope `expensePoolCandidates` binds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PoolInstanceFact {
    pub record_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl PoolInstanceFact {
    pub fn scope(&self) -> SpendingScope {
        SpendingScope {
            company_id: self.company_id.clone(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
        }
    }
}

/// The `finance_expenses` claim row the pool revalidation binds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseRouteClaimFact {
    pub prepared_by: String,
    pub claimant_user_id: String,
    pub accounting_json: String,
}

/// The purchased-access subset the expense document decoration consumes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExpensePurchasedAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// The actor facts the retained expense purchase-authority image binds
/// (`expense-purchases.ts` `authority()` over
/// `currentAssignmentReadScope(actor, 'workforce_actor_scope')` with no
/// permission). Composition projects its authorized context onto these
/// fields: `assignment_version` is
/// `authority.assignmentVersion ?? iam.queuedAssignmentVersion`,
/// `has_authority_context` is whether `actor.authority` is present
/// (selecting the `_CONTEXT` plan), and `session_id` is
/// `authority.sessionId` (`None` without an authority context).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpensePurchaseAuthorityActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub has_authority_context: bool,
    pub session_id: Option<String>,
    pub authority_revision: Option<i64>,
    pub assignment_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub identity_version: Option<i64>,
    pub emergency_until: Option<i64>,
}

// ---------------------------------------------------------------------------
// Injected cross-owner ports
// ---------------------------------------------------------------------------

/// Organization-owned department facts, bound by composition on the
/// caller's connection (retained `departmentRoute` /
/// `departmentStepEligible` / `activeDepartmentFact`).
pub trait ExpenseDepartmentPort: Send {
    fn department_route<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        excluded: &'a [String],
    ) -> ExpensePortFuture<'a, DepartmentRouteInput>;

    fn department_step_eligible<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        snapshot: &'a Value,
    ) -> ExpensePortFuture<'a, bool>;

    fn active_department<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        department_id: &'a str,
    ) -> ExpensePortFuture<'a, bool>;
}

/// Identity Access person identities (`personIdentityIds`): every
/// linked user id for the given users in the company.
pub trait ExpenseIdentityPort: Send {
    fn identity_ids<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        ids: &'a [String],
    ) -> ExpensePortFuture<'a, Vec<String>>;
}

/// Fail-loud department port for compositions that must not guess.
pub struct NoExpenseDepartmentPort;

impl ExpenseDepartmentPort for NoExpenseDepartmentPort {
    fn department_route<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _user_id: &'a str,
        _excluded: &'a [String],
    ) -> ExpensePortFuture<'a, DepartmentRouteInput> {
        Box::pin(async {
            Err(unavailable(
                "EXPENSE_DEPARTMENT_PORT_UNAVAILABLE",
                "The expense department route port is unavailable.",
            )
            .into())
        })
    }

    fn department_step_eligible<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _user_id: &'a str,
        _snapshot: &'a Value,
    ) -> ExpensePortFuture<'a, bool> {
        Box::pin(async {
            Err(unavailable(
                "EXPENSE_DEPARTMENT_PORT_UNAVAILABLE",
                "The expense department route port is unavailable.",
            )
            .into())
        })
    }

    fn active_department<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _department_id: &'a str,
    ) -> ExpensePortFuture<'a, bool> {
        Box::pin(async {
            Err(unavailable(
                "EXPENSE_DEPARTMENT_PORT_UNAVAILABLE",
                "The expense department route port is unavailable.",
            )
            .into())
        })
    }
}

/// Fail-loud identity port for compositions that must not guess.
pub struct NoExpenseIdentityPort;

impl ExpenseIdentityPort for NoExpenseIdentityPort {
    fn identity_ids<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _ids: &'a [String],
    ) -> ExpensePortFuture<'a, Vec<String>> {
        Box::pin(async {
            Err(unavailable(
                "EXPENSE_IDENTITY_PORT_UNAVAILABLE",
                "The expense person-identity port is unavailable.",
            )
            .into())
        })
    }
}

// ---------------------------------------------------------------------------
// Pure retained rules
// ---------------------------------------------------------------------------

/// Retained `selectSpendingException`: position-specific exceptions
/// precede request-kind and company-wide exceptions (score
/// `2 * hasPosition + hasKind`, stable for ties).
pub fn select_spending_exception(
    exceptions: &[SpendingExceptionFact],
    position_id: Option<&str>,
    kind: SpendingKind,
) -> Option<SpendingExceptionFact> {
    let mut matching: Vec<&SpendingExceptionFact> = exceptions
        .iter()
        .filter(|exception| {
            (exception.position_id.is_none() || exception.position_id.as_deref() == position_id)
                && (exception.request_kind.is_none()
                    || exception.request_kind.as_deref() == Some(kind.as_str()))
        })
        .collect();
    matching.sort_by_key(|exception| {
        std::cmp::Reverse(
            usize::from(exception.position_id.is_some()) * 2
                + usize::from(exception.request_kind.is_some()),
        )
    });
    matching.first().map(|exception| (*exception).clone())
}

/// Retained `hasIndependentSpendingTeam`.
pub fn has_independent_spending_team(
    preparers: &[String],
    reviewers: &[String],
    payers: &[String],
    excluded: &[String],
) -> bool {
    let forbidden: HashSet<&str> = excluded.iter().map(String::as_str).collect();
    preparers.iter().any(|preparer| {
        !forbidden.contains(preparer.as_str())
            && reviewers.iter().any(|reviewer| {
                reviewer != preparer
                    && !forbidden.contains(reviewer.as_str())
                    && payers.iter().any(|payer| {
                        payer != preparer
                            && payer != reviewer
                            && !forbidden.contains(payer.as_str())
                    })
            })
    })
}

/// Retained `independentAccountingCandidates`.
pub fn independent_accounting_candidates(
    stage: Option<&str>,
    candidates: &[String],
    reviewers: &[String],
    payers: &[String],
) -> Vec<String> {
    match stage {
        Some("accounts_approval") => candidates
            .iter()
            .filter(|candidate| payers.iter().any(|payer| payer != *candidate))
            .cloned()
            .collect(),
        Some("accounts_review") => candidates
            .iter()
            .filter(|candidate| {
                reviewers.iter().any(|reviewer| {
                    reviewer != *candidate
                        && payers
                            .iter()
                            .any(|payer| payer != *candidate && payer != reviewer)
                })
            })
            .cloned()
            .collect(),
        _ => candidates.to_vec(),
    }
}

/// Retained Operations `reportingChain` over `staffPeople` rows:
/// cycles, missing/ambiguous managers and chains over 100 are the
/// retained 409 business errors.
pub fn reporting_chain(
    people: &[StaffPersonFact],
    person_id: &str,
) -> Result<Vec<StaffPersonFact>, BusinessError> {
    let mut chain = Vec::new();
    let mut seen: HashSet<String> = HashSet::from([person_id.to_owned()]);
    let mut next = people
        .iter()
        .find(|person| person.person_id == person_id)
        .and_then(|person| person.manager_person_id.clone());
    while let Some(manager_id) = next {
        if !seen.insert(manager_id.clone()) {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "REPORTING_CYCLE",
                "A reporting cycle must be corrected before submission.",
            ));
        }
        let matches: Vec<&StaffPersonFact> = people
            .iter()
            .filter(|person| person.person_id == manager_id)
            .collect();
        if matches.len() != 1 {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "MANAGER_UNAVAILABLE",
                "The reporting manager needs one active engagement and account.",
            ));
        }
        chain.push(matches[0].clone());
        next = matches[0].manager_person_id.clone();
        if chain.len() > 100 {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "REPORTING_CYCLE",
                "The reporting chain is too deep to resolve safely.",
            ));
        }
    }
    Ok(chain)
}

/// Retained Organization `departmentStepStillEligible` pure core.
pub fn department_step_still_eligible(
    person: Option<&StaffPersonFact>,
    snapshot: &Value,
    current_head_person_id: Option<&str>,
) -> bool {
    let Some(person) = person else {
        return false;
    };
    if snapshot.get("selectedPersonId").and_then(Value::as_str) != Some(person.person_id.as_str()) {
        return false;
    }
    if let Some(selector) = snapshot.get("selector").filter(|value| value.is_object())
        && selector.get("kind").and_then(Value::as_str) == Some("position")
    {
        return match (
            person.position_id.as_deref(),
            selector.get("positionId").and_then(Value::as_str),
        ) {
            (Some(actual), Some(wanted)) => actual == wanted,
            _ => false,
        };
    }
    let rerouted = snapshot
        .get("rerouted")
        .is_some_and(|value| !matches!(value, Value::Null | Value::Bool(false)));
    let policy_id = snapshot.get("departmentPolicyId");
    let policy_present = policy_id.is_some_and(|value| match value {
        Value::Null | Value::Bool(false) => false,
        Value::String(text) => !text.is_empty(),
        _ => true,
    });
    if !rerouted
        && !policy_present
        && snapshot.get("originalPersonId").and_then(Value::as_str)
            == snapshot.get("selectedPersonId").and_then(Value::as_str)
    {
        return current_head_person_id == Some(person.person_id.as_str());
    }
    true
}

/// The legacy department-head selection (retained lines 53-63 of
/// `createLegacyExpenseRoute`) over already-read facts. `people` is
/// the full `staffPeople` roster; the unique-account filter, the
/// reporting chain and the holding-owner fallback mirror the
/// retained order. The claimant's own row drives department/level.
pub fn legacy_department_head(
    claimant: &StaffPersonFact,
    people: &[StaffPersonFact],
    ranks: &HashMap<String, i64>,
    members_in_scope: &HashSet<String>,
    excluded: &[String],
    holding_owners: &[String],
) -> Result<LegacyHeadFact, BusinessError> {
    let unique: Vec<&StaffPersonFact> = people
        .iter()
        .filter(|person| {
            people
                .iter()
                .filter(|other| other.user_id == person.user_id)
                .count()
                == 1
        })
        .collect();
    let unique_owned: Vec<StaffPersonFact> =
        unique.iter().map(|person| (*person).clone()).collect();
    let chain = reporting_chain(&unique_owned, &claimant.person_id)?;
    let forbidden: HashSet<&str> = std::iter::once(claimant.user_id.as_str())
        .chain(excluded.iter().map(String::as_str))
        .collect();
    let department_id = claimant.department_id.as_deref().unwrap_or_default();
    let department: Vec<&&StaffPersonFact> = unique
        .iter()
        .filter(|person| {
            person.department_id.as_deref() == Some(department_id)
                && person
                    .level_id
                    .as_ref()
                    .is_some_and(|level_id| ranks.contains_key(level_id))
        })
        .collect();
    let highest = department
        .iter()
        .filter_map(|person| {
            person
                .level_id
                .as_ref()
                .and_then(|level_id| ranks.get(level_id))
        })
        .max()
        .copied();
    let mut heads: Vec<String> = department
        .iter()
        .filter(|person| {
            highest.is_some()
                && person
                    .level_id
                    .as_ref()
                    .and_then(|level_id| ranks.get(level_id))
                    .copied()
                    == highest
                && !forbidden.contains(person.user_id.as_str())
                && members_in_scope.contains(&person.user_id)
        })
        .map(|person| person.user_id.clone())
        .collect();
    let mut authority = "department";
    if heads.is_empty() {
        if let Some(superior) = chain.iter().find(|person| {
            !forbidden.contains(person.user_id.as_str())
                && members_in_scope.contains(&person.user_id)
        }) {
            heads = vec![superior.user_id.clone()];
            authority = "named";
        } else {
            heads = holding_owners
                .iter()
                .filter(|id| !forbidden.contains(id.as_str()))
                .cloned()
                .collect();
            authority = "holding_owner";
        }
    }
    if heads.is_empty() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "INDEPENDENT_HEAD_REQUIRED",
            "Configure an independent superior or company owner for this top-level claim.",
        ));
    }
    Ok(LegacyHeadFact {
        user_id: heads[0].clone(),
        authority: authority.to_owned(),
        candidate_user_ids: heads,
        highest_rank: highest,
    })
}

/// The selected legacy department head.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegacyHeadFact {
    pub user_id: String,
    pub authority: String,
    pub candidate_user_ids: Vec<String>,
    /// `Math.max(rank)` over the department; `None` renders JSON null
    /// exactly like the retained `-Infinity` snapshot value.
    pub highest_rank: Option<i64>,
}

/// Parse the `template` member of an authority-snapshot value (or a
/// bare template object). Missing/null reads the retained default.
pub fn parse_spending_template(template: &Value) -> SpendingTemplateFact {
    let default = SpendingTemplateFact {
        version: 1,
        exceptions: Vec::new(),
        reason: "Company default: reporting supervisor, Accounting, posting and Finance payment."
            .to_owned(),
    };
    if template.is_null() {
        return default;
    }
    let Some(object) = template.as_object() else {
        return default;
    };
    let version = object.get("version").and_then(Value::as_i64).unwrap_or(1);
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or(default.reason.as_str())
        .to_owned();
    let exceptions_value = object
        .get("exceptions_json")
        .cloned()
        .unwrap_or(Value::Null);
    let parsed: Value = match &exceptions_value {
        Value::String(text) => serde_json::from_str(text).unwrap_or(Value::Null),
        other => other.clone(),
    };
    let exceptions = parsed
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let object = item.as_object()?;
                    Some(SpendingExceptionFact {
                        position_id: text_field(object, "positionId"),
                        request_kind: text_field(object, "requestKind"),
                        action: text_field(object, "action").unwrap_or_default(),
                        supervisor_user_id: text_field(object, "supervisorUserId"),
                        reason: text_field(object, "reason").unwrap_or_default(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    SpendingTemplateFact {
        version,
        exceptions,
        reason,
    }
}

fn text_field(object: &Map<String, Value>, key: &str) -> Option<String> {
    match object.get(key) {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

/// Parse the `levels` member of an authority-snapshot value into the
/// active ranks projection (`active == 1`, `{id, rank}` only).
pub fn parse_active_level_ranks(levels: &Value) -> Vec<LevelRankFact> {
    let Some(items) = levels.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let object = item.as_object()?;
            let active = object.get("active");
            let is_active = match active {
                Some(Value::Bool(value)) => *value,
                Some(Value::Number(number)) => number.as_i64() == Some(1),
                _ => false,
            };
            if !is_active {
                return None;
            }
            Some(LevelRankFact {
                id: object.get("id")?.as_str()?.to_owned(),
                rank: object.get("rank")?.as_i64()?,
            })
        })
        .collect()
}

/// Retained `expenseDocumentFlow` decoration input:
/// `canAct = !access || (draft|rejected ? newWork : settleExisting)`.
/// Disabled enforcement reads `access = None` and never blocks.
pub fn decoration_can_manage(access: Option<&ExpensePurchasedAccess>, state: &str) -> bool {
    match access {
        None => true,
        Some(access) => {
            if state == "draft" || state == "rejected" {
                access.new_work
            } else {
                access.settle_existing
            }
        }
    }
}

// ---------------------------------------------------------------------------
// PG reads (existing plans/helpers only)
// ---------------------------------------------------------------------------

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

async fn authority_snapshot(connection: &mut PgConnection, company_id: &str) -> TxResult<Value> {
    let statement = read_statement(RD_EXPENSE_AUTHORITY_SNAPSHOT)
        .expect("expense authority snapshot plan must be registered");
    let sql = numbered(statement.sql);
    let mut query = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(sql.as_str()));
    for _ in 0..statement.bind_count {
        query = query.bind(company_id);
    }
    Ok(query.fetch_one(&mut *connection).await?)
}

async fn load_template_and_levels(
    connection: &mut PgConnection,
    company_id: &str,
) -> TxResult<(SpendingTemplateFact, Vec<LevelRankFact>)> {
    let snapshot = authority_snapshot(connection, company_id).await?;
    let template = parse_spending_template(snapshot.get("template").unwrap_or(&Value::Null));
    let levels = parse_active_level_ranks(snapshot.get("levels").unwrap_or(&Value::Null));
    Ok((template, levels))
}

/// The retained `spendingTemplate(db, company)` read, derived from
/// the registered authority-snapshot plan's `template` member.
pub async fn spending_template(
    connection: &mut PgConnection,
    company_id: &str,
) -> TxResult<SpendingTemplateFact> {
    Ok(load_template_and_levels(connection, company_id).await?.0)
}

/// The retained `activeStaffLevelRanks(db, company)` read (active
/// levels only), derived from the snapshot plan's `levels` member.
pub async fn active_level_ranks(
    connection: &mut PgConnection,
    company_id: &str,
) -> TxResult<Vec<LevelRankFact>> {
    Ok(load_template_and_levels(connection, company_id).await?.1)
}

/// The retained route-claim read (`RD_EXPENSE_ROUTE_CLAIM`):
/// `prepared_by`, `claimant_user_id`, `accounting_json` for a
/// workflow-v2 expense in the company.
pub async fn expense_route_claim(
    connection: &mut PgConnection,
    record_id: &str,
    company_id: &str,
) -> TxResult<Option<ExpenseRouteClaimFact>> {
    let statement = read_statement(RD_EXPENSE_ROUTE_CLAIM)
        .expect("expense route claim plan must be registered");
    let sql = numbered(statement.sql);
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(record_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    row.map(|row| {
        let accounting_json = match row.try_get::<String, _>("accounting_json") {
            Ok(text) => text,
            Err(_) => row
                .try_get::<Value, _>("accounting_json")
                .map(|value| value.to_string())
                .unwrap_or_default(),
        };
        Ok(ExpenseRouteClaimFact {
            prepared_by: row.try_get("prepared_by")?,
            claimant_user_id: row.try_get("claimant_user_id")?,
            accounting_json,
        })
    })
    .transpose()
}

/// Plain scoped `roleUsers(scope, role)` ids (any active account when
/// `role` is `None`), via the shared workflow-role-users plan.
pub async fn role_user_ids(
    connection: &mut PgConnection,
    scope: &SpendingScope,
    role: Option<&str>,
    now: TimestampMillis,
) -> TxResult<Vec<String>> {
    workflow_role_users(connection, scope, role, now).await
}

fn scope_of(staff: &StaffPersonFact, company_id: &str) -> SpendingScope {
    SpendingScope {
        company_id: company_id.to_owned(),
        branch_id: staff.branch_id.clone(),
        department_id: staff.department_id.clone(),
    }
}

fn default_scope(company_id: &str) -> SpendingScope {
    SpendingScope {
        company_id: company_id.to_owned(),
        branch_id: None,
        department_id: None,
    }
}

/// The one active staff row for a user (`activeStaff`): zero or
/// multiple rows are the retained `STAFF_LINK_REQUIRED` blockers.
pub(crate) async fn claimant_staff(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
) -> TxResult<Result<StaffPersonFact, String>> {
    let people = staff_people(connection, company_id)
        .await
        .map_err(PgTransactionError::from)?;
    let rows: Vec<StaffPersonFact> = people
        .into_iter()
        .filter(|person| person.user_id == user_id)
        .collect();
    match rows.as_slice() {
        [staff] => Ok(Ok(staff.clone())),
        rows => Ok(Err(if rows.len() > 1 {
            "Multiple active engagements need correction before this action.".to_owned()
        } else {
            "An active employee or contractor engagement and account are required in this company."
                .to_owned()
        })),
    }
}

async fn spending_user_ids(
    connection: &mut PgConnection,
    scope: &SpendingScope,
    role: &str,
    now: TimestampMillis,
    forbidden: &HashSet<String>,
) -> TxResult<Vec<String>> {
    Ok(spending_users(connection, scope, Some(role), now)
        .await?
        .into_iter()
        .map(|person| person.user_id)
        .filter(|id| !forbidden.contains(id))
        .collect())
}

// ---------------------------------------------------------------------------
// Modern expenseRoute
// ---------------------------------------------------------------------------

pub struct ExpenseRouteRequest<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub excluded: &'a [String],
    pub department_only: bool,
    pub kind: SpendingKind,
    pub now: TimestampMillis,
}

/// Exact port of `createExpenseRoute` (modern spending-policy route).
/// `department_only` delegates straight to the department port,
/// mirroring the retained early return.
pub async fn expense_route<D: ExpenseDepartmentPort>(
    connection: &mut PgConnection,
    department: &mut D,
    request: ExpenseRouteRequest<'_>,
) -> TxResult<ExpenseRouteFact> {
    let ExpenseRouteRequest {
        company_id,
        user_id,
        excluded,
        department_only,
        kind,
        now,
    } = request;
    if department_only {
        let route = department
            .department_route(connection, company_id, user_id, excluded)
            .await?;
        return Ok(ExpenseRouteFact {
            scope: route.scope,
            steps: route.steps,
            blocked_reason: route.blocked_reason,
        });
    }
    let staff = match claimant_staff(connection, company_id, user_id).await? {
        Ok(staff) => staff,
        Err(reason) => {
            return Ok(ExpenseRouteFact::blocked(default_scope(company_id), reason));
        }
    };
    let scope = scope_of(&staff, company_id);
    let (people, positions) = roster_facts(connection, company_id).await?;
    let Some(person) = people
        .iter()
        .find(|person| person.engagement_id == staff.engagement_id)
    else {
        return Ok(ExpenseRouteFact::blocked(
            scope,
            "Complete the requester\u{2019}s People profile.",
        ));
    };
    let today = today_of(now.get());
    let issues = reporting_issues(person, &people, &positions, &today);
    let (template, _) = load_template_and_levels(connection, company_id).await?;
    let exception =
        select_spending_exception(&template.exceptions, person.position_id.as_deref(), kind);
    let remaining: Vec<&str> = issues
        .iter()
        .filter(|issue| exception.is_none() || **issue != "Assign a reporting manager.")
        .copied()
        .collect();
    if !remaining.is_empty() {
        return Ok(ExpenseRouteFact::blocked(scope, remaining.join(" ")));
    }
    let dept = department
        .department_route(connection, company_id, user_id, excluded)
        .await?;
    if let Some(reason) = &dept.blocked_reason {
        return Ok(ExpenseRouteFact::blocked(scope, reason.clone()));
    }
    if !role_user_ids(connection, &scope, None, now)
        .await?
        .iter()
        .any(|id| id == user_id)
    {
        return Ok(ExpenseRouteFact::blocked(
            scope,
            "The requester\u{2019}s account must cover this branch and department.",
        ));
    }
    let mut forbidden: HashSet<String> = HashSet::from([user_id.to_owned()]);
    forbidden.extend(excluded.iter().cloned());
    forbidden.extend(dept.steps.iter().map(|step| step.user_id.clone()));
    let preparers =
        spending_user_ids(connection, &scope, "finance_preparer", now, &forbidden).await?;
    let reviewers =
        spending_user_ids(connection, &scope, "finance_approver", now, &forbidden).await?;
    let payers = spending_user_ids(connection, &scope, "treasury", now, &forbidden).await?;
    if !has_independent_spending_team(&preparers, &reviewers, &payers, &[]) {
        return Ok(ExpenseRouteFact::blocked(
            scope,
            "Complete independent Accounting preparer, Accounting approver (Level 1\u{2013}4), and Finance/Treasury payer profiles and scoped access.",
        ));
    }
    let snapshot = json!({
        "spendingPolicy": 1,
        "templateVersion": template.version,
        "requestKind": kind.as_str(),
        "positionId": person.position_id,
        "requesterLevel": person.level_number,
        "exception": exception.as_ref().map(SpendingExceptionFact::to_value),
        "excluded": excluded,
    });
    let mut steps: Vec<RouteStepFact> = dept
        .steps
        .into_iter()
        .map(|mut step| {
            let mut merged = snapshot.as_object().cloned().unwrap_or_default();
            if let Some(step_snapshot) = step
                .snapshot
                .take()
                .and_then(|value| value.as_object().cloned())
            {
                merged.extend(step_snapshot);
            }
            step.snapshot = Some(Value::Object(merged));
            step
        })
        .collect();
    steps.push(RouteStepFact {
        user_id: preparers[0].clone(),
        authority: "named".to_owned(),
        candidate_user_ids: preparers,
        required_role: Some("finance_preparer".to_owned()),
        stage: Some("accounts_review".to_owned()),
        snapshot: Some(snapshot.clone()),
    });
    steps.push(RouteStepFact {
        user_id: reviewers[0].clone(),
        authority: "named".to_owned(),
        candidate_user_ids: reviewers,
        required_role: Some("finance_approver".to_owned()),
        stage: Some("accounts_approval".to_owned()),
        snapshot: Some(snapshot),
    });
    Ok(ExpenseRouteFact {
        scope,
        steps,
        blocked_reason: None,
    })
}

// ---------------------------------------------------------------------------
// Legacy expense route
// ---------------------------------------------------------------------------

/// Exact port of `createLegacyExpenseRoute`.
pub async fn legacy_expense_route<D: ExpenseDepartmentPort>(
    connection: &mut PgConnection,
    department: &mut D,
    company_id: &str,
    user_id: &str,
    excluded: &[String],
    department_only: bool,
    now: TimestampMillis,
) -> TxResult<ExpenseRouteFact> {
    let claimant = match claimant_staff(connection, company_id, user_id).await? {
        Ok(staff) => staff,
        Err(reason) => {
            return Ok(ExpenseRouteFact::blocked(default_scope(company_id), reason));
        }
    };
    let scope = scope_of(&claimant, company_id);
    let Some(department_id) = claimant.department_id.clone() else {
        return Ok(ExpenseRouteFact::blocked(
            scope,
            "Set the claimant's department in People before submitting.",
        ));
    };
    if !department
        .active_department(connection, company_id, &department_id)
        .await?
    {
        return Ok(ExpenseRouteFact::blocked(
            scope,
            "Select an active department in People before submitting.",
        ));
    }
    let (_, levels) = load_template_and_levels(connection, company_id).await?;
    let ranks: HashMap<String, i64> = levels
        .iter()
        .map(|level| (level.id.clone(), level.rank))
        .collect();
    let members: HashSet<String> = role_user_ids(connection, &scope, None, now)
        .await?
        .into_iter()
        .collect();
    if !members.contains(user_id) {
        return Ok(ExpenseRouteFact::blocked(
            scope,
            "The claimant's access must cover their active branch and department. Review their People Access panel.",
        ));
    }
    if claimant
        .level_id
        .as_ref()
        .is_none_or(|level_id| !ranks.contains_key(level_id))
    {
        return Ok(ExpenseRouteFact::blocked(
            scope,
            "Set the claimant's active staff level in People before submitting.",
        ));
    }
    let people = staff_people(connection, company_id)
        .await
        .map_err(PgTransactionError::from)?;
    let holding_owners = role_user_ids(connection, &scope, Some("holding_owner"), now).await?;
    let head = match legacy_department_head(
        &claimant,
        &people,
        &ranks,
        &members,
        excluded,
        &holding_owners,
    ) {
        Ok(head) => head,
        Err(error) => return Ok(ExpenseRouteFact::blocked(scope, error.message)),
    };
    let head_step = |head: &LegacyHeadFact| RouteStepFact {
        user_id: head.user_id.clone(),
        authority: head.authority.clone(),
        candidate_user_ids: head.candidate_user_ids.clone(),
        required_role: None,
        stage: Some("department_approval".to_owned()),
        snapshot: Some(json!({
            "departmentId": department_id,
            "highestRank": head.highest_rank,
            "excluded": excluded,
        })),
    };
    if department_only {
        return Ok(ExpenseRouteFact {
            scope,
            steps: vec![head_step(&head)],
            blocked_reason: None,
        });
    }
    let forbidden: HashSet<String> = std::iter::once(user_id.to_owned())
        .chain(excluded.iter().cloned())
        .collect();
    let filter_forbidden = |ids: Vec<String>| -> Vec<String> {
        ids.into_iter()
            .filter(|id| !forbidden.contains(id))
            .collect()
    };
    let preparers =
        filter_forbidden(role_user_ids(connection, &scope, Some("finance_preparer"), now).await?);
    let managers =
        filter_forbidden(role_user_ids(connection, &scope, Some("finance_approver"), now).await?);
    let payers = filter_forbidden(role_user_ids(connection, &scope, Some("treasury"), now).await?);
    if preparers.is_empty() || managers.is_empty() || payers.is_empty() {
        return Ok(ExpenseRouteFact::blocked(
            scope,
            "Configure Accounts reviewers, Accounts managers, and Treasury for this company or branch.",
        ));
    }
    let heads: Vec<String> = head
        .candidate_user_ids
        .iter()
        .filter(|candidate| {
            has_independent_spending_team(&preparers, &managers, &payers, &[(**candidate).clone()])
        })
        .cloned()
        .collect();
    if heads.is_empty() {
        return Ok(ExpenseRouteFact::blocked(
            scope,
            "Four different people must be available for department approval, Accounts review, Accounts manager approval, and payment.",
        ));
    }
    let filtered_head = LegacyHeadFact {
        user_id: heads[0].clone(),
        candidate_user_ids: heads,
        ..head.clone()
    };
    Ok(ExpenseRouteFact {
        scope,
        steps: vec![
            head_step(&filtered_head),
            RouteStepFact {
                user_id: preparers[0].clone(),
                authority: "named".to_owned(),
                candidate_user_ids: preparers,
                required_role: Some("finance_preparer".to_owned()),
                stage: Some("accounts_review".to_owned()),
                snapshot: None,
            },
            RouteStepFact {
                user_id: managers[0].clone(),
                authority: "named".to_owned(),
                candidate_user_ids: managers,
                required_role: Some("finance_approver".to_owned()),
                stage: Some("accounts_approval".to_owned()),
                snapshot: None,
            },
        ],
        blocked_reason: None,
    })
}

/// Employee resource requests reuse department eligibility without
/// the expense finance stages (retained `resourceRequestRoute`).
pub async fn resource_request_route<D: ExpenseDepartmentPort>(
    connection: &mut PgConnection,
    department: &mut D,
    company_id: &str,
    requester: &str,
    preparer: &str,
    now: TimestampMillis,
) -> TxResult<ExpenseRouteFact> {
    legacy_expense_route(
        connection,
        department,
        company_id,
        requester,
        &[preparer.to_owned()],
        true,
        now,
    )
    .await
}

// ---------------------------------------------------------------------------
// Step / pool candidates
// ---------------------------------------------------------------------------

pub struct SpendingStepCandidatesRequest<'a> {
    pub scope: &'a SpendingScope,
    pub requester: &'a str,
    pub preparers: &'a [String],
    pub step: &'a SavedStepFact,
    pub decisions: &'a [String],
    pub now: TimestampMillis,
}

/// Exact port of `createSpendingStepCandidates`.
pub async fn spending_step_candidates<D: ExpenseDepartmentPort, I: ExpenseIdentityPort>(
    connection: &mut PgConnection,
    department: &mut D,
    identities: &mut I,
    request: SpendingStepCandidatesRequest<'_>,
) -> TxResult<Vec<String>> {
    let SpendingStepCandidatesRequest {
        scope,
        requester,
        preparers,
        step,
        decisions,
        now,
    } = request;
    if step.stage.as_deref() == Some("department_approval")
        && step
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.get("departmentPolicyVersion").is_some())
    {
        let Some(id) = step.candidate_user_ids.first() else {
            return Ok(Vec::new());
        };
        let excluded: HashSet<&str> = std::iter::once(requester)
            .chain(preparers.iter().map(String::as_str))
            .chain(decisions.iter().map(String::as_str))
            .collect();
        if excluded.contains(id.as_str()) {
            return Ok(Vec::new());
        }
        let snapshot = step.snapshot.clone().unwrap_or(Value::Null);
        let eligible = department
            .department_step_eligible(connection, &scope.company_id, id, &snapshot)
            .await?;
        return Ok(if eligible {
            vec![id.clone()]
        } else {
            Vec::new()
        });
    }
    let mut forbidden_input: Vec<String> = vec![requester.to_owned()];
    forbidden_input.extend(preparers.iter().cloned());
    forbidden_input.extend(decisions.iter().cloned());
    let forbidden: HashSet<String> = identities
        .identity_ids(connection, &scope.company_id, &forbidden_input)
        .await?
        .into_iter()
        .collect();
    let saved: HashSet<String> = identities
        .identity_ids(connection, &scope.company_id, &step.candidate_user_ids)
        .await?
        .into_iter()
        .collect();
    let role = step
        .required_role
        .as_deref()
        .or(match step.stage.as_deref() {
            Some("department_approval") => Some("people_manager"),
            _ => None,
        });
    let members = spending_users(connection, scope, role, now).await?;
    let claimant = match claimant_staff(connection, &scope.company_id, requester).await? {
        Ok(staff) => staff,
        Err(_) => return Ok(Vec::new()),
    };
    let Some(claimant_level) = claimant.level_number.filter(|level| *level != 0) else {
        return Ok(Vec::new());
    };
    let (people, positions) = roster_facts(connection, &scope.company_id).await?;
    let Some(person) = people
        .iter()
        .find(|person| person.engagement_id == claimant.engagement_id)
    else {
        return Ok(Vec::new());
    };
    let exception_action = step
        .snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.get("exception"))
        .and_then(|exception| exception.get("action"))
        .and_then(Value::as_str)
        .filter(|action| !action.is_empty());
    let today = today_of(now.get());
    let issues = reporting_issues(person, &people, &positions, &today);
    if issues
        .iter()
        .any(|issue| !(*issue == "Assign a reporting manager." && exception_action.is_some()))
    {
        return Ok(Vec::new());
    }
    let person_level = person.level_number.unwrap_or(0);
    let stage = step.stage.as_deref();
    let candidates: Vec<String> = members
        .iter()
        .filter(|member| saved.contains(&member.user_id) && !forbidden.contains(&member.user_id))
        .filter(|_member| stage != Some("department_approval") || person_level < claimant_level)
        .map(|member| member.user_id.clone())
        .collect();
    let payers = spending_user_ids(connection, scope, "treasury", now, &forbidden).await?;
    if stage == Some("accounts_approval") {
        return Ok(independent_accounting_candidates(
            stage,
            &candidates,
            &[],
            &payers,
        ));
    }
    let reviewers =
        spending_user_ids(connection, scope, "finance_approver", now, &forbidden).await?;
    if stage == Some("accounts_review") {
        return Ok(independent_accounting_candidates(
            stage,
            &candidates,
            &reviewers,
            &payers,
        ));
    }
    Ok(candidates)
}

fn snapshot_truthy(snapshot: Option<&Value>, key: &str) -> bool {
    match snapshot.and_then(|value| value.get(key)) {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_i64().is_some_and(|value| value != 0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
        None => false,
    }
}

/// Exact port of `createExpensePoolCandidates`.
pub async fn expense_pool_candidates<D: ExpenseDepartmentPort, I: ExpenseIdentityPort>(
    connection: &mut PgConnection,
    department: &mut D,
    identities: &mut I,
    instance: &PoolInstanceFact,
    step: &PoolStepFact,
    steps: &[PoolStepFact],
    now: TimestampMillis,
) -> TxResult<Vec<String>> {
    let Some(claim) =
        expense_route_claim(connection, &instance.record_id, &instance.company_id).await?
    else {
        return Ok(Vec::new());
    };
    let decisions: Vec<String> = steps
        .iter()
        .filter(|previous| previous.ordinal < step.ordinal && previous.state == "approved")
        .map(|previous| previous.approver_user_id.clone())
        .collect();
    let scope = instance.scope();
    if snapshot_truthy(step.snapshot.as_ref(), "spendingPolicy") {
        let saved = SavedStepFact {
            stage: step.stage.clone(),
            required_role: step.required_role.clone(),
            candidate_user_ids: step.candidate_user_ids.clone(),
            snapshot: step.snapshot.clone(),
        };
        return spending_step_candidates(
            connection,
            department,
            identities,
            SpendingStepCandidatesRequest {
                scope: &scope,
                requester: &claim.claimant_user_id,
                preparers: std::slice::from_ref(&claim.prepared_by),
                step: &saved,
                decisions: &decisions,
                now,
            },
        )
        .await;
    }
    let mut forbidden_input: Vec<String> =
        vec![claim.claimant_user_id.clone(), claim.prepared_by.clone()];
    forbidden_input.extend(decisions.iter().cloned());
    let mut forbidden: HashSet<String> = identities
        .identity_ids(connection, &instance.company_id, &forbidden_input)
        .await?
        .into_iter()
        .collect();
    if step.stage.as_deref() == Some("accounts_approval") {
        let accounting: Value = serde_json::from_str(&claim.accounting_json).unwrap_or(Value::Null);
        if let Some(prepared_by) = accounting.get("preparedBy").and_then(Value::as_str) {
            for id in identities
                .identity_ids(connection, &instance.company_id, &[prepared_by.to_owned()])
                .await?
            {
                forbidden.insert(id);
            }
        }
    }
    let current: Vec<String> = if step.stage.as_deref() == Some("department_approval") {
        let route = legacy_expense_route(
            connection,
            department,
            &instance.company_id,
            &claim.claimant_user_id,
            std::slice::from_ref(&claim.prepared_by),
            false,
            now,
        )
        .await?;
        route
            .steps
            .first()
            .map(|first| first.candidate_user_ids.clone())
            .unwrap_or_default()
    } else if let Some(role) = &step.required_role {
        role_user_ids(connection, &scope, Some(role), now).await?
    } else {
        Vec::new()
    };
    let saved: HashSet<String> = identities
        .identity_ids(connection, &instance.company_id, &step.candidate_user_ids)
        .await?
        .into_iter()
        .collect();
    let candidates: Vec<String> = current
        .into_iter()
        .filter(|id| saved.contains(id) && !forbidden.contains(id))
        .collect();
    if step.stage.as_deref() == Some("department_approval") {
        return Ok(candidates);
    }
    let payers = role_user_ids(connection, &scope, Some("treasury"), now)
        .await?
        .into_iter()
        .filter(|id| !forbidden.contains(id))
        .collect::<Vec<_>>();
    if step.stage.as_deref() == Some("accounts_approval") {
        return Ok(independent_accounting_candidates(
            Some("accounts_approval"),
            &candidates,
            &[],
            &payers,
        ));
    }
    let managers = role_user_ids(connection, &scope, Some("finance_approver"), now)
        .await?
        .into_iter()
        .filter(|id| !forbidden.contains(id))
        .collect::<Vec<_>>();
    Ok(independent_accounting_candidates(
        Some("accounts_review"),
        &candidates,
        &managers,
        &payers,
    ))
}

// ---------------------------------------------------------------------------
// Purchase-history decoration inputs
// ---------------------------------------------------------------------------

/// The `people.expenses` purchased-access fact for one company:
/// enforcement disabled reads `None` (the retained decoration never
/// blocks), shadow admits every purpose, enforced evaluates the
/// Commercial catalogue and refuses a denied history purpose.
///
/// This is the decoration/guard *input* only. The retained
/// `requireExpensePurchasedHistory` also revalidates the actor's
/// current assignment image (`RD_EXPENSE_PURCHASE_AUTHORITY*` plans);
/// composition binds that actor check beside this fact — or calls
/// [`require_expense_purchased_history`], which composes both halves
/// in the retained order.
pub async fn expense_purchased_access(
    connection: &mut PgConnection,
    company_id: &str,
    now: TimestampMillis,
) -> TxResult<Option<ExpensePurchasedAccess>> {
    expense_purchased_access_with_mode(
        connection,
        company_id,
        now,
        people_enforcement_mode().map_err(PgTransactionError::from)?,
    )
    .await
}

async fn expense_purchased_access_with_mode(
    connection: &mut PgConnection,
    company_id: &str,
    now: TimestampMillis,
    mode: PackageEnforcementMode,
) -> TxResult<Option<ExpensePurchasedAccess>> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    if mode == PackageEnforcementMode::Shadow {
        return Ok(Some(ExpensePurchasedAccess {
            new_work: true,
            settle_existing: true,
            history: true,
        }));
    }
    let (new_work, settle_existing, history_decision) =
        purchased_decisions(connection, company_id, "people.expenses", now.get()).await?;
    if !history_decision.allowed {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            history_decision.code.as_code(),
            "This package does not permit the requested work.",
        )
        .into());
    }
    Ok(Some(ExpensePurchasedAccess {
        new_work,
        settle_existing,
        history: true,
    }))
}

/// The retained `authority()` plan selection: the `_CONTEXT` plan
/// iff the actor carries an authority context.
fn expense_purchase_authority_kind(actor: &ExpensePurchaseAuthorityActor) -> &'static str {
    if actor.has_authority_context {
        RD_EXPENSE_PURCHASE_AUTHORITY_CONTEXT
    } else {
        RD_EXPENSE_PURCHASE_AUTHORITY
    }
}

/// The actor's current assignment image on the caller's connection:
/// the retained `authority()` read (`expense-purchases.ts`) over the
/// registered `RD_EXPENSE_PURCHASE_AUTHORITY[_CONTEXT]` plans — no
/// SQL is retyped here. Binds are the retained prefix
/// `[companyId, branchId, departmentId, assignmentId,
/// authority?.sessionId]` followed by the
/// `currentAssignmentReadScope` args (assignment/user/role, the
/// coalesced assignment version twice, the role revision twice, the
/// session/company/user revoked-session probe, the identity version
/// twice around the member-version probe, and the emergency bound
/// twice), plus — for the context plan only — the retained
/// `active_work_contexts` revalidation binds. The purchase plans
/// carry no HR-seat clause, so no HR binds follow. Returns `None`
/// when the image no longer resolves (stale assignment, foreign
/// company, revoked session, ...); this probe never throws the
/// retained `403` itself — see [`require_expense_purchase_authority`].
pub async fn expense_purchase_authority_image(
    connection: &mut PgConnection,
    actor: &ExpensePurchaseAuthorityActor,
) -> TxResult<Option<String>> {
    let statement = read_statement(expense_purchase_authority_kind(actor))
        .expect("expense purchase authority plan must be registered");
    let sql = numbered(statement.sql);
    let mut query = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql.as_str()));
    // Retained prefix: workforce_actor_scope + assignment join + the
    // selected work-context left join.
    query = query
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref())
        .bind(&actor.assignment_id)
        .bind(actor.session_id.as_deref());
    // `currentAssignmentReadScope` args (no permission, no HR arm).
    query = query
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .bind(&actor.role)
        .bind(actor.assignment_version)
        .bind(actor.assignment_version)
        .bind(actor.role_revision)
        .bind(actor.role_revision)
        .bind(actor.session_id.as_deref())
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(actor.identity_version)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(actor.identity_version)
        .bind(actor.emergency_until)
        .bind(actor.emergency_until);
    if actor.has_authority_context {
        query = query
            .bind(actor.session_id.as_deref())
            .bind(&actor.company_id)
            .bind(&actor.user_id)
            .bind(&actor.assignment_id)
            .bind(actor.authority_revision)
            .bind(actor.assignment_version);
    }
    debug_assert_eq!(
        if actor.has_authority_context { 27 } else { 21 },
        statement.bind_count,
        "expense purchase authority binds must match the registered plan"
    );
    Ok(query.fetch_optional(&mut *connection).await?)
}

/// The retained `authority()` throw: the current image, or the exact
/// retained `403 EXPENSE_ACCESS_CHANGED` when the assignment/session
/// is no longer current. Mode-free like the retained helper —
/// enforcement-mode gating lives in
/// [`require_expense_purchased_history`]; callers that bind this
/// check directly beside [`expense_purchased_access`] must run the
/// catalogue-history check first (retained order) and skip this
/// check only when enforcement is disabled (shadow still runs it).
pub async fn require_expense_purchase_authority(
    connection: &mut PgConnection,
    actor: &ExpensePurchaseAuthorityActor,
) -> TxResult<String> {
    expense_purchase_authority_image(connection, actor)
        .await?
        .ok_or_else(|| {
            PgTransactionError::from(BusinessError::new(
                FailureKind::Forbidden,
                "EXPENSE_ACCESS_CHANGED",
                "The original Expense assignment or session is no longer current.",
            ))
        })
}

/// Exact Rust port of the retained `requireExpensePurchasedHistory`
/// guard composition: disabled enforcement admits with `None` and
/// runs no check; otherwise the `people.expenses` history purpose is
/// evaluated first ([`expense_purchased_access`] — shadow admits,
/// enforced throws the catalogue decision code), then the actor's
/// current assignment image is revalidated
/// ([`require_expense_purchase_authority`] — runs under shadow and
/// enforced alike, throwing `403 EXPENSE_ACCESS_CHANGED`).
pub async fn require_expense_purchased_history(
    connection: &mut PgConnection,
    actor: &ExpensePurchaseAuthorityActor,
    now: TimestampMillis,
) -> TxResult<Option<ExpensePurchasedAccess>> {
    require_expense_purchased_history_with_mode(
        connection,
        actor,
        now,
        people_enforcement_mode().map_err(PgTransactionError::from)?,
    )
    .await
}

async fn require_expense_purchased_history_with_mode(
    connection: &mut PgConnection,
    actor: &ExpensePurchaseAuthorityActor,
    now: TimestampMillis,
    mode: PackageEnforcementMode,
) -> TxResult<Option<ExpensePurchasedAccess>> {
    let access =
        expense_purchased_access_with_mode(connection, &actor.company_id, now, mode).await?;
    if access.is_none() {
        return Ok(None);
    }
    require_expense_purchase_authority(connection, actor).await?;
    Ok(access)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::spending_users::{
        RosterPerson, RosterPosition, reporting_issues, today_of,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    const NOW: i64 = 1_768_478_400_000; // 2026-01-15T12:00:00Z

    fn now() -> TimestampMillis {
        TimestampMillis::new(NOW)
    }

    fn exception(
        position: Option<&str>,
        kind: Option<&str>,
        action: &str,
    ) -> SpendingExceptionFact {
        SpendingExceptionFact {
            position_id: position.map(str::to_owned),
            request_kind: kind.map(str::to_owned),
            action: action.into(),
            supervisor_user_id: None,
            reason: "test".into(),
        }
    }

    #[test]
    fn spending_exception_precedence_is_position_then_kind_then_global() {
        let all = vec![
            exception(None, None, "global"),
            exception(None, Some("purchase"), "kind"),
            exception(Some("pos-a"), None, "position"),
            exception(Some("pos-a"), Some("purchase"), "both"),
            exception(Some("pos-b"), Some("purchase"), "other"),
        ];
        assert_eq!(
            select_spending_exception(&all, Some("pos-a"), SpendingKind::Purchase)
                .unwrap()
                .action,
            "both"
        );
        assert_eq!(
            select_spending_exception(&all, Some("pos-a"), SpendingKind::Expense)
                .unwrap()
                .action,
            "position"
        );
        assert_eq!(
            select_spending_exception(&all, Some("pos-x"), SpendingKind::Purchase)
                .unwrap()
                .action,
            "kind"
        );
        assert_eq!(
            select_spending_exception(&all, Some("pos-x"), SpendingKind::Expense)
                .unwrap()
                .action,
            "global"
        );
        assert!(select_spending_exception(&[], Some("pos-a"), SpendingKind::Expense).is_none());
    }

    #[test]
    fn independent_team_and_accounting_candidate_rules() {
        let ids = |values: &[&str]| {
            values
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>()
        };
        assert!(has_independent_spending_team(
            &ids(&["a"]),
            &ids(&["b"]),
            &ids(&["c"]),
            &[]
        ));
        assert!(!has_independent_spending_team(
            &ids(&["a"]),
            &ids(&["a"]),
            &ids(&["c"]),
            &[]
        ));
        assert!(has_independent_spending_team(
            &ids(&["a", "b"]),
            &ids(&["b"]),
            &ids(&["c"]),
            &ids(&["d"])
        ));
        // Excluding the only usable preparer leaves no distinct trio.
        assert!(!has_independent_spending_team(
            &ids(&["a", "b"]),
            &ids(&["b"]),
            &ids(&["c"]),
            &ids(&["a"])
        ));
        // accounts_review needs a distinct reviewer *and* payer.
        assert_eq!(
            independent_accounting_candidates(
                Some("accounts_review"),
                &ids(&["a", "b"]),
                &ids(&["a"]),
                &ids(&["b", "c"])
            ),
            ids(&["b"])
        );
        // accounts_approval needs any distinct payer.
        assert_eq!(
            independent_accounting_candidates(
                Some("accounts_approval"),
                &ids(&["a"]),
                &[],
                &ids(&["a"])
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            independent_accounting_candidates(Some("department_approval"), &ids(&["a"]), &[], &[]),
            ids(&["a"])
        );
    }

    fn staff(
        person_id: &str,
        user_id: &str,
        level_id: Option<&str>,
        manager: Option<&str>,
    ) -> StaffPersonFact {
        StaffPersonFact {
            user_id: user_id.into(),
            person_id: person_id.into(),
            legal_name: person_id.into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept-a".into()),
            position_id: Some("pos-staff".into()),
            level_id: level_id.map(str::to_owned),
            level_number: None,
            manager_person_id: manager.map(str::to_owned),
            engagement_id: format!("eng-{person_id}"),
            engagement_version: 1,
        }
    }

    #[test]
    fn reporting_chain_order_cycle_and_missing_manager() {
        let boss = staff("p-boss", "boss", Some("l1"), None);
        let mid = staff("p-mid", "mid", Some("l3"), Some("p-boss"));
        let leaf = staff("p-leaf", "leaf", Some("l4"), Some("p-mid"));
        let people = vec![boss.clone(), mid, leaf.clone()];
        let chain = reporting_chain(&people, "p-leaf").unwrap();
        assert_eq!(
            chain.iter().map(|p| p.user_id.as_str()).collect::<Vec<_>>(),
            ["mid", "boss"]
        );
        assert!(reporting_chain(&people, "p-boss").unwrap().is_empty());

        let a = staff("p-a", "a", Some("l1"), Some("p-b"));
        let b = staff("p-b", "b", Some("l2"), Some("p-a"));
        let cyclic = vec![a, b];
        let error = reporting_chain(&cyclic, "p-a").unwrap_err();
        assert_eq!(error.code, "REPORTING_CYCLE");

        let orphan = staff("p-or", "or", Some("l4"), Some("p-ghost"));
        let error = reporting_chain(&[orphan], "p-or").unwrap_err();
        assert_eq!(error.code, "MANAGER_UNAVAILABLE");

        let _ = leaf;
    }

    #[test]
    fn legacy_head_highest_rank_then_superior_then_owner() {
        let boss = staff("p-boss", "boss-user", Some("l1"), None);
        let claimant = staff("p-claim", "claimant-user", Some("l4"), Some("p-boss"));
        let peer = staff("p-peer", "peer-user", Some("l3"), Some("p-boss"));
        let people = vec![boss.clone(), claimant.clone(), peer];
        let ranks: HashMap<String, i64> = [("l1", 60), ("l3", 40), ("l4", 30)]
            .iter()
            .map(|(id, rank)| ((*id).to_owned(), *rank))
            .collect();
        let members: HashSet<String> = ["boss-user", "claimant-user", "peer-user"]
            .iter()
            .map(|id| (*id).to_owned())
            .collect();

        // Highest rank in the department wins.
        let head = legacy_department_head(&claimant, &people, &ranks, &members, &[], &[]).unwrap();
        assert_eq!(head.user_id, "boss-user");
        assert_eq!(head.authority, "department");
        assert_eq!(head.highest_rank, Some(60));

        // Excluding the head falls to the reporting-chain superior:
        // the claimant's chain is just the boss, so exclude the boss
        // from scope instead and the owner pool takes over.
        let no_boss_scope: HashSet<String> = ["claimant-user", "peer-user"]
            .iter()
            .map(|id| (*id).to_owned())
            .collect();
        let head = legacy_department_head(
            &claimant,
            &people,
            &ranks,
            &no_boss_scope,
            &[],
            &["owner-user".to_owned()],
        )
        .unwrap();
        assert_eq!(head.user_id, "owner-user");
        assert_eq!(head.authority, "holding_owner");

        // Nobody available blocks with the retained message.
        let error = legacy_department_head(&claimant, &people, &ranks, &no_boss_scope, &[], &[])
            .unwrap_err();
        assert_eq!(error.code, "INDEPENDENT_HEAD_REQUIRED");
        let _ = boss;
    }

    #[test]
    fn department_step_eligibility_rules() {
        let person = staff("p-head", "head-user", Some("l2"), None);
        let mut person = person;
        person.position_id = Some("pos-head".into());
        let base = json!({
            "departmentPolicyVersion": 0,
            "selector": {"kind": "person", "personId": "p-head"},
            "selectedPersonId": "p-head",
            "originalPersonId": "p-head",
        });
        // Legacy (no policy) person selectors must still be the head.
        assert!(department_step_still_eligible(
            Some(&person),
            &base,
            Some("p-head")
        ));
        assert!(!department_step_still_eligible(
            Some(&person),
            &base,
            Some("other")
        ));
        assert!(!department_step_still_eligible(None, &base, Some("p-head")));
        let mut wrong_person = base.clone();
        wrong_person["selectedPersonId"] = json!("p-other");
        assert!(!department_step_still_eligible(
            Some(&person),
            &wrong_person,
            Some("p-head")
        ));
        // Policy steps stay eligible for the recorded person.
        let mut policy = base.clone();
        policy["departmentPolicyId"] = json!("policy-1");
        policy["departmentPolicyVersion"] = json!(3);
        assert!(department_step_still_eligible(
            Some(&person),
            &policy,
            Some("other")
        ));
        // Position selectors track the recorded position.
        let mut position = base.clone();
        position["selector"] = json!({"kind": "position", "positionId": "pos-head"});
        position["departmentPolicyId"] = json!("policy-1");
        assert!(department_step_still_eligible(
            Some(&person),
            &position,
            None
        ));
        let mut moved = person.clone();
        moved.position_id = Some("pos-other".into());
        assert!(!department_step_still_eligible(
            Some(&moved),
            &position,
            None
        ));
    }

    #[test]
    fn template_and_level_parsing_from_snapshot_members() {
        let fallback = parse_spending_template(&Value::Null);
        assert_eq!(fallback.version, 1);
        assert!(fallback.exceptions.is_empty());
        assert!(fallback.reason.starts_with("Company default:"));

        let template = json!({
            "version": 2,
            "exceptions_json": "[{\"positionId\":null,\"requestKind\":\"purchase\",\"action\":\"skip_supervisor\",\"supervisorUserId\":null,\"reason\":\"r\"}]",
            "reason": "custom",
        });
        let parsed = parse_spending_template(&template);
        assert_eq!(parsed.version, 2);
        assert_eq!(parsed.exceptions.len(), 1);
        assert_eq!(
            parsed.exceptions[0].request_kind.as_deref(),
            Some("purchase")
        );
        assert_eq!(parsed.exceptions[0].action, "skip_supervisor");

        let template_array = json!({
            "version": 3,
            "exceptions_json": [{"positionId":"pos-a","requestKind":null,"action":"named_supervisor","supervisorUserId":"sup-1","reason":"r2"}],
            "reason": "custom2",
        });
        let parsed = parse_spending_template(&template_array);
        assert_eq!(
            parsed.exceptions[0].supervisor_user_id.as_deref(),
            Some("sup-1")
        );

        let levels = json!([
            {"id":"l1","rank":60,"number":1,"active":1},
            {"id":"l2","rank":50,"number":2,"active":true},
            {"id":"lx","rank":1,"number":9,"active":0},
            {"id":"ly","rank":2,"number":9,"active":false},
        ]);
        assert_eq!(
            parse_active_level_ranks(&levels),
            vec![
                LevelRankFact {
                    id: "l1".into(),
                    rank: 60
                },
                LevelRankFact {
                    id: "l2".into(),
                    rank: 50
                },
            ]
        );
    }

    #[test]
    fn decoration_inputs_follow_draft_rejected_purposes() {
        let access = ExpensePurchasedAccess {
            new_work: false,
            settle_existing: true,
            history: true,
        };
        assert!(!decoration_can_manage(Some(&access), "draft"));
        assert!(!decoration_can_manage(Some(&access), "rejected"));
        assert!(decoration_can_manage(Some(&access), "approved"));
        assert!(decoration_can_manage(None, "draft"));
    }

    fn roster(
        person_id: &str,
        user: Option<&str>,
        level: Option<i64>,
        manager: Option<&str>,
    ) -> RosterPerson {
        RosterPerson {
            person_id: person_id.into(),
            user_id: user.map(str::to_owned),
            legal_name: person_id.into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept-a".into()),
            position_id: Some("pos-staff".into()),
            manager_person_id: manager.map(str::to_owned),
            level_id: None,
            level_number: level,
            engagement_id: format!("eng-{person_id}"),
            engagement_version: 1,
            status: "active".into(),
            person_status: "active".into(),
            start_date: "2020-01-01".into(),
            end_date: None,
        }
    }

    #[test]
    fn roster_issues_feed_the_modern_profile_gate() {
        let today = today_of(NOW);
        let positions = vec![RosterPosition {
            id: "pos-staff".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            is_ceo: 0,
            active: 1,
        }];
        let boss = roster("p-boss", Some("boss"), Some(1), None);
        let mut boss = boss;
        boss.position_id = Some("pos-staff".into());
        let claimant = roster("p-claim", Some("claimant"), Some(4), Some("p-boss"));
        let orphan = roster("p-orphan", Some("orphan"), Some(4), None);
        let people = vec![boss, claimant.clone(), orphan.clone()];
        assert!(reporting_issues(&claimant, &people, &positions, &today).is_empty());
        // The orphan's only profile issue is the missing manager,
        // which a spending exception may waive.
        assert_eq!(
            reporting_issues(&orphan, &people, &positions, &today),
            ["Assign a reporting manager."]
        );
    }

    // -- DB-gated -----------------------------------------------------------

    struct FakeDepartment {
        eligible_as: Option<String>,
    }

    impl ExpenseDepartmentPort for FakeDepartment {
        fn department_route<'a>(
            &'a mut self,
            _connection: &'a mut PgConnection,
            company_id: &'a str,
            _user_id: &'a str,
            _excluded: &'a [String],
        ) -> ExpensePortFuture<'a, DepartmentRouteInput> {
            Box::pin(async move {
                Ok(DepartmentRouteInput {
                    scope: SpendingScope {
                        company_id: company_id.to_owned(),
                        branch_id: Some("branch".into()),
                        department_id: Some("dept-a".into()),
                    },
                    steps: vec![RouteStepFact {
                        user_id: "boss-user".into(),
                        authority: "department".into(),
                        candidate_user_ids: vec!["boss-user".into()],
                        required_role: None,
                        stage: Some("department_approval".into()),
                        snapshot: Some(json!({
                            "departmentId": "dept-a",
                            "departmentPolicyVersion": 2,
                            "selector": {"kind": "person", "personId": "p-boss"},
                            "selectedPersonId": "p-boss",
                            "selectedPositionId": "pos-ceo",
                            "originalPersonId": "p-boss",
                        })),
                    }],
                    blocked_reason: None,
                })
            })
        }

        fn department_step_eligible<'a>(
            &'a mut self,
            _connection: &'a mut PgConnection,
            _company_id: &'a str,
            user_id: &'a str,
            _snapshot: &'a Value,
        ) -> ExpensePortFuture<'a, bool> {
            let expected = self.eligible_as.clone();
            Box::pin(async move { Ok(expected.as_deref() == Some(user_id)) })
        }

        fn active_department<'a>(
            &'a mut self,
            _connection: &'a mut PgConnection,
            _company_id: &'a str,
            department_id: &'a str,
        ) -> ExpensePortFuture<'a, bool> {
            Box::pin(async move { Ok(department_id == "dept-a") })
        }
    }

    struct FakeIdentities;

    impl ExpenseIdentityPort for FakeIdentities {
        fn identity_ids<'a>(
            &'a mut self,
            _connection: &'a mut PgConnection,
            _company_id: &'a str,
            ids: &'a [String],
        ) -> ExpensePortFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(ids.to_vec()) })
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch','branch','main','Main branch','company','branch'),\
             ('dept-a','department','dept-a','Department A','company','branch');\
             INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) VALUES \
             ('l1','company','L1','CEO',60,1,1,0,0,1),\
             ('l2','company','L2','Executive',50,1,1,0,0,2),\
             ('l3','company','L3','Manager',40,1,1,0,0,3),\
             ('l4','company','L4','Senior',30,1,1,0,0,4),\
             ('l6','company','L6','Staff',10,1,1,0,0,6),\
             ('lx','company','LX','Retired',1,0,1,0,0,5);\
             INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,reports_to_position_id,is_ceo,active,version,created_by,created_at,updated_at,requirements,roster_required) VALUES \
             ('pos-ceo','company','branch','dept-a','Chief Executive','l1',NULL,1,1,1,'system',0,0,'',0),\
             ('pos-staff','company','branch','dept-a','Specialist','l3',NULL,0,1,1,'system',0,0,'',0);\
             INSERT INTO spending_approval_templates(company_id,version,exceptions_json,reason,updated_by,updated_at) VALUES \
             ('company',2,'[{\"positionId\":null,\"requestKind\":\"purchase\",\"action\":\"skip_supervisor\",\"supervisorUserId\":null,\"reason\":\"Purchase exception\"}]','Template reason','system',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-boss','boss-user','company','Boss User','TH','active',1,'system',0,0),\
             ('p-claim','claimant-user','company','Claimant User','TH','active',1,'system',0,0),\
             ('p-claim2','claimant2-user','company','Claimant Two','TH','active',1,'system',0,0),\
             ('p-pre','preparer-user','company','Preparer A','TH','active',1,'system',0,0),\
             ('p-pre2','preparer2-user','company','Preparer B','TH','active',1,'system',0,0),\
             ('p-rev','reviewer-user','company','Reviewer User','TH','active',1,'system',0,0),\
             ('p-pay','payer-user','company','Payer User','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,job_title,currency,version,created_by,created_at,updated_at,level_id,position_id) VALUES \
             ('e-boss','p-boss','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,NULL,'Executive','THB',1,'system',0,0,'l1','pos-ceo'),\
             ('e-claim','p-claim','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Claimant','THB',1,'system',0,0,'l4','pos-staff'),\
             ('e-claim2','p-claim2','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,NULL,'Claimant Two','THB',1,'system',0,0,'l4','pos-staff'),\
             ('e-pre','p-pre','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Preparer','THB',1,'system',0,0,'l3','pos-staff'),\
             ('e-pre2','p-pre2','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Preparer Two','THB',1,'system',0,0,'l3','pos-staff'),\
             ('e-rev','p-rev','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Reviewer','THB',1,'system',0,0,'l2','pos-staff'),\
             ('e-pay','p-pay','company','branch','dept-a','employee','salaried','active','2020-01-01',NULL,'p-boss','Payer','THB',1,'system',0,0,'l6','pos-staff');\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-boss','boss-user','holding_owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-claim','claimant-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-claim2','claimant2-user','employee','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-pre','preparer-user','finance_preparer','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-pre2','preparer2-user','finance_preparer','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-rev','reviewer-user','finance_approver','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-pay','payer-user','treasury','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,status,version,created_by,created_at,updated_at) VALUES \
             ('chart','company','Chart','THB','active',1,'system',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,status,version,created_at,updated_at) VALUES \
             ('acct','chart','company','5100','Expense','expense','THB',0,'active',1,0,0);\
             INSERT INTO finance_expenses(id,company_id,employee_id,engagement_id,branch_id,department_id,claimant_user_id,claimant_name,expense_date,merchant,currency,amount_minor,tax_minor,category_account_id,receipt_reference,business_purpose,prepared_by,status,workflow_version,workflow_stage,version,created_by,created_at,updated_at,accounting_json) VALUES \
             ('exp-1','company','p-claim','e-claim','branch','dept-a','claimant-user','Claimant User','2026-01-10','Shop','THB',1000,0,'acct','R1','Purpose','preparer-user','in_review',2,'department_approval',1,'claimant-user',0,0,'{\"preparedBy\":\"preparer-user\"}');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn expense_route_stack_reads_and_selections() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let mut department = FakeDepartment {
                eligible_as: Some("boss-user".into()),
            };

            // Template + levels come from the snapshot plan; the
            // retired level stays out of the active ranks.
            let template = spending_template(&mut transaction, "company")
                .await
                .unwrap();
            assert_eq!(template.version, 2);
            assert_eq!(template.exceptions.len(), 1);
            assert_eq!(
                spending_template(&mut transaction, "other")
                    .await
                    .unwrap()
                    .version,
                1
            );
            let ranks = active_level_ranks(&mut transaction, "company")
                .await
                .unwrap();
            assert!(
                ranks
                    .iter()
                    .any(|level| level.id == "l1" && level.rank == 60)
            );
            assert!(!ranks.iter().any(|level| level.id == "lx"));

            // Modern route: department fake step + finance stages,
            // spending snapshot merged (department keys win).
            let route = expense_route(
                &mut transaction,
                &mut department,
                ExpenseRouteRequest {
                    company_id: "company",
                    user_id: "claimant-user",
                    excluded: &[],
                    department_only: false,
                    kind: SpendingKind::Expense,
                    now: now(),
                },
            )
            .await
            .unwrap();
            assert_eq!(route.blocked_reason, None);
            assert_eq!(route.scope.department_id.as_deref(), Some("dept-a"));
            assert_eq!(
                route
                    .steps
                    .iter()
                    .map(|s| s.stage.as_deref())
                    .collect::<Vec<_>>(),
                [
                    Some("department_approval"),
                    Some("accounts_review"),
                    Some("accounts_approval")
                ]
            );
            assert_eq!(route.steps[0].user_id, "boss-user");
            let snapshot = route.steps[0].snapshot.clone().unwrap();
            assert_eq!(snapshot["spendingPolicy"], json!(1));
            assert_eq!(snapshot["templateVersion"], json!(2));
            assert_eq!(snapshot["departmentPolicyVersion"], json!(2));
            assert_eq!(
                route.steps[1].required_role.as_deref(),
                Some("finance_preparer")
            );
            assert!(
                route.steps[1]
                    .candidate_user_ids
                    .contains(&"preparer-user".to_owned())
            );
            assert!(
                route.steps[1]
                    .candidate_user_ids
                    .contains(&"preparer2-user".to_owned())
            );
            assert_eq!(route.steps[2].user_id, "reviewer-user");

            // The manager-less claimant is waived only for purchase
            // (the template exception), never for expense.
            let blocked = expense_route(
                &mut transaction,
                &mut department,
                ExpenseRouteRequest {
                    company_id: "company",
                    user_id: "claimant2-user",
                    excluded: &[],
                    department_only: false,
                    kind: SpendingKind::Expense,
                    now: now(),
                },
            )
            .await
            .unwrap();
            assert_eq!(
                blocked.blocked_reason.as_deref(),
                Some("Assign a reporting manager.")
            );
            let waived = expense_route(
                &mut transaction,
                &mut department,
                ExpenseRouteRequest {
                    company_id: "company",
                    user_id: "claimant2-user",
                    excluded: &[],
                    department_only: false,
                    kind: SpendingKind::Purchase,
                    now: now(),
                },
            )
            .await
            .unwrap();
            assert_eq!(waived.blocked_reason, None);

            // Legacy department-only route picks the highest rank.
            let legacy = legacy_expense_route(
                &mut transaction,
                &mut department,
                "company",
                "claimant-user",
                &[],
                true,
                now(),
            )
            .await
            .unwrap();
            assert_eq!(legacy.blocked_reason, None);
            assert_eq!(legacy.steps.len(), 1);
            assert_eq!(legacy.steps[0].user_id, "boss-user");
            assert_eq!(
                legacy.steps[0].snapshot.clone().unwrap()["highestRank"],
                json!(60)
            );

            // Spending-step revalidation keeps the second preparer.
            let scope = SpendingScope {
                company_id: "company".into(),
                branch_id: Some("branch".into()),
                department_id: Some("dept-a".into()),
            };
            let mut identities = FakeIdentities;
            let candidates = spending_step_candidates(
                &mut transaction,
                &mut department,
                &mut identities,
                SpendingStepCandidatesRequest {
                    scope: &scope,
                    requester: "claimant-user",
                    preparers: &["preparer-user".to_owned()],
                    step: &SavedStepFact {
                        stage: Some("accounts_review".into()),
                        required_role: Some("finance_preparer".into()),
                        candidate_user_ids: vec!["preparer-user".into(), "preparer2-user".into()],
                        snapshot: Some(json!({"spendingPolicy": 1})),
                    },
                    decisions: &[],
                    now: now(),
                },
            )
            .await
            .unwrap();
            assert_eq!(candidates, vec!["preparer2-user".to_owned()]);

            // Policy department step eligibility goes to the port.
            let policy_candidates = spending_step_candidates(
                &mut transaction,
                &mut department,
                &mut identities,
                SpendingStepCandidatesRequest {
                    scope: &scope,
                    requester: "claimant-user",
                    preparers: &[],
                    step: &SavedStepFact {
                        stage: Some("department_approval".into()),
                        required_role: None,
                        candidate_user_ids: vec!["boss-user".into()],
                        snapshot: Some(json!({"departmentPolicyVersion": 2})),
                    },
                    decisions: &[],
                    now: now(),
                },
            )
            .await
            .unwrap();
            assert_eq!(policy_candidates, vec!["boss-user".to_owned()]);

            // Pool candidates (legacy snapshot): the reviewer stays,
            // the accounting preparer is forbidden.
            let claim = expense_route_claim(&mut transaction, "exp-1", "company")
                .await
                .unwrap()
                .expect("workflow v2 claim");
            assert_eq!(claim.claimant_user_id, "claimant-user");
            assert_eq!(claim.prepared_by, "preparer-user");
            let instance = PoolInstanceFact {
                record_id: "exp-1".into(),
                company_id: "company".into(),
                branch_id: Some("branch".into()),
                department_id: Some("dept-a".into()),
            };
            let pool_step = PoolStepFact {
                ordinal: 2,
                approver_user_id: "reviewer-user".into(),
                state: "current".into(),
                stage: Some("accounts_approval".into()),
                required_role: Some("finance_approver".into()),
                candidate_user_ids: vec!["reviewer-user".into(), "preparer-user".into()],
                snapshot: Some(json!({})),
            };
            let pool = expense_pool_candidates(
                &mut transaction,
                &mut department,
                &mut identities,
                &instance,
                &pool_step,
                std::slice::from_ref(&pool_step),
                now(),
            )
            .await
            .unwrap();
            assert_eq!(pool, vec!["reviewer-user".to_owned()]);

            // Disabled enforcement: decoration inputs read None here
            // via the mode-mirroring helper's shadow/disabled split
            // is env-driven; assert the pure decoration contract.
            let access = expense_purchased_access_with_mode(
                &mut transaction,
                "company",
                now(),
                PackageEnforcementMode::Disabled,
            )
            .await
            .unwrap();
            assert_eq!(access, None);

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    fn purchase_authority_actor() -> ExpensePurchaseAuthorityActor {
        ExpensePurchaseAuthorityActor {
            user_id: "expense-user".into(),
            assignment_id: "a-expense".into(),
            role: "expense_actor".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            has_authority_context: false,
            session_id: None,
            authority_revision: None,
            assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
        }
    }

    #[test]
    fn purchase_authority_plan_selection_matches_registered_binds() {
        // Retained `authority()`: the _CONTEXT plan iff an authority
        // context is present, with exactly the registered bind counts
        // (21 base / 27 context = prefix 5 + scope 16 [+ context 6]).
        let actor = purchase_authority_actor();
        assert_eq!(
            expense_purchase_authority_kind(&actor),
            RD_EXPENSE_PURCHASE_AUTHORITY
        );
        assert_eq!(
            read_statement(expense_purchase_authority_kind(&actor))
                .unwrap()
                .bind_count,
            21
        );
        let contextual = ExpensePurchaseAuthorityActor {
            has_authority_context: true,
            session_id: Some("session-1".into()),
            authority_revision: Some(1),
            assignment_version: Some(1),
            ..actor
        };
        assert_eq!(
            expense_purchase_authority_kind(&contextual),
            RD_EXPENSE_PURCHASE_AUTHORITY_CONTEXT
        );
        assert_eq!(
            read_statement(expense_purchase_authority_kind(&contextual))
                .unwrap()
                .bind_count,
            27
        );
    }

    #[tokio::test]
    async fn expense_purchase_authority_modes_and_ordering() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let root =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
            let files = load_migrations(&root, MigrationTrack::HoldingWrite)
                .await
                .unwrap();
            migrate_database(&pool, MigrationTrack::HoldingWrite, &files)
                .await
                .unwrap();
            sqlx::raw_sql(
                "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
                 ('company','company','main-company','Company','company',NULL),\
                 ('branch-1','branch','main','Main branch','company','branch-1');\
                 INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
                 ('*','expense_actor','Expense Actor',true,1,'active');\
                 INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
                 ('*','expense_actor',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
                 INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
                 ('p-expense','expense-user','company','Expense User','TH','active',1,'system',0,0);\
                 INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
                 ('a-expense','expense-user','expense_actor','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
                 INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES \
                 ('session-1','expense-user','company','a-expense',1,1,9000000000000,0);",
            )
            .execute(pool.raw())
            .await
            .unwrap();

            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let actor = purchase_authority_actor();
            let contextual = ExpensePurchaseAuthorityActor {
                has_authority_context: true,
                session_id: Some("session-1".into()),
                authority_revision: Some(1),
                assignment_version: Some(1),
                ..actor.clone()
            };

            // Valid images resolve on both plans (base + context).
            let image = expense_purchase_authority_image(&mut transaction, &actor)
                .await
                .unwrap()
                .expect("valid base image");
            assert!(image.contains("a-expense"), "image: {image}");
            let context_image = expense_purchase_authority_image(&mut transaction, &contextual)
                .await
                .unwrap()
                .expect("valid context image");
            assert!(context_image.contains("a-expense"), "image: {context_image}");
            let required = require_expense_purchase_authority(&mut transaction, &actor)
                .await
                .unwrap();
            assert_eq!(required, image);

            // Stale assignment version, foreign company and a stale
            // context revision all fail to resolve an image, and the
            // requiring form throws the exact retained 403 contract.
            let mut stale = actor.clone();
            stale.assignment_version = Some(999);
            assert_eq!(
                expense_purchase_authority_image(&mut transaction, &stale)
                    .await
                    .unwrap(),
                None
            );
            let mut foreign = actor.clone();
            foreign.company_id = "other-co".into();
            assert_eq!(
                expense_purchase_authority_image(&mut transaction, &foreign)
                    .await
                    .unwrap(),
                None
            );
            let mut stale_context = contextual.clone();
            stale_context.authority_revision = Some(999);
            assert_eq!(
                expense_purchase_authority_image(&mut transaction, &stale_context)
                    .await
                    .unwrap(),
                None
            );
            let error = require_expense_purchase_authority(&mut transaction, &stale)
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "EXPENSE_ACCESS_CHANGED");
                    assert_eq!(
                        error.message,
                        "The original Expense assignment or session is no longer current."
                    );
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Disabled enforcement admits with no fact and no image
            // check — even for a stale, foreign actor.
            let access = require_expense_purchased_history_with_mode(
                &mut transaction,
                &foreign,
                now(),
                PackageEnforcementMode::Disabled,
            )
            .await
            .unwrap();
            assert_eq!(access, None);

            // Shadow admits every purpose but still revalidates the
            // current assignment image.
            let access = require_expense_purchased_history_with_mode(
                &mut transaction,
                &actor,
                now(),
                PackageEnforcementMode::Shadow,
            )
            .await
            .unwrap()
            .expect("shadow fact");
            assert!(access.history && access.new_work && access.settle_existing);
            let error = require_expense_purchased_history_with_mode(
                &mut transaction,
                &stale,
                now(),
                PackageEnforcementMode::Shadow,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "EXPENSE_ACCESS_CHANGED")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Enforced without grants: the catalogue history denial
            // wins over the authority image (retained order), for a
            // valid and a stale actor alike.
            for candidate in [&actor, &stale] {
                let error = require_expense_purchased_history_with_mode(
                    &mut transaction,
                    candidate,
                    now(),
                    PackageEnforcementMode::Enforced,
                )
                .await
                .unwrap_err();
                match error {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.kind, FailureKind::Forbidden);
                        assert_eq!(error.code, "PACKAGE_REQUIRED");
                        assert_eq!(
                            error.message,
                            "This package does not permit the requested work."
                        );
                    }
                    PgTransactionError::Persistence(_) => {
                        panic!("business error must stay business")
                    }
                }
            }

            // Enforced with seeded grants (deferred audit trigger
            // never fires: this unit rolls back): valid passes,
            // stale throws EXPENSE_ACCESS_CHANGED.
            sqlx::raw_sql(
                "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES \
                 ('company','people-expenses',1,'active',0,NULL,1,'test','test',0),\
                 ('company','people',1,'active',0,NULL,1,'test','test',0);",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            let access = require_expense_purchased_history_with_mode(
                &mut transaction,
                &contextual,
                now(),
                PackageEnforcementMode::Enforced,
            )
            .await
            .unwrap()
            .expect("enforced grant");
            assert!(access.history && access.new_work && access.settle_existing);
            let error = require_expense_purchased_history_with_mode(
                &mut transaction,
                &stale,
                now(),
                PackageEnforcementMode::Enforced,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "EXPENSE_ACCESS_CHANGED")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
