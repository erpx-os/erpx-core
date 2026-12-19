//! Native employee-request preview (retained `POST /requests/preview`).
//!
//! Read-only composition of the same owner facts the submit command uses:
//! current company membership, draft ownership/editability/identity, parent
//! service-job access, workspace scope and requester membership, then the
//! resolved service-team or department/expense route. No command ledger entry,
//! no SQL fallback and no TypeScript owner call are involved.
use super::{RecordsConfiguration, RecordsSources, context_value, scope};
use crate::records::records_read::request_access;
use erpx_identity_access_server::public::{
    DeviceProof,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_organization_server::public::staff_department_route::{
    DepartmentPersonFact, staff_department_route,
};
use erpx_people_payroll_server::public::staff_facts::{active_staff, staff_people};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, Clock, FailureKind, HoldingId,
};
use erpx_records_server::public::employee_request_save::{
    SaveEmployeeRequestInput, editable, terminal, validate,
};
use erpx_support_server::public::native_support_read_sql::{
    RD_SERVICE_TEAM_COVERAGE, read_statement,
};
use erpx_support_server::public::rfq_request_access::rfq_request_team_name;
use erpx_support_server::public::service_teams::{
    RecordScope, ServiceTeamActor, company_member, service_member, validate_service_scope,
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}
fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "REQUEST_NOT_FOUND",
        "This request is not available to you.",
    )
}
fn unavailable() -> Error {
    PgTransactionError::Business(BusinessError::new(
        FailureKind::Unavailable,
        "RECORDS_PREVIEW_UNAVAILABLE",
        "The employee-request preview is unavailable.",
    ))
}
fn invalid_row() -> Error {
    PgTransactionError::Business(invalid(
        "RECORDS_PREVIEW_ROW_INVALID",
        "The employee-request row is invalid.",
    ))
}
fn business(error: BusinessError) -> Error {
    PgTransactionError::Business(error)
}

fn placeholders(sql: &str) -> String {
    let mut index = 0usize;
    sql.chars()
        .map(|character| {
            if character == '?' {
                index += 1;
                format!("${index}")
            } else {
                character.to_string()
            }
        })
        .collect()
}

fn category_label(category: &str) -> &str {
    match category {
        "it" => "IT support",
        "engineering" => "Engineering",
        "maintenance" => "Maintenance",
        "facilities" => "Facilities",
        "housekeeping" => "Housekeeping",
        "people" => "People & HR",
        "finance" => "Accounts & Finance",
        "purchasing" => "Purchasing",
        "operations" => "Warehouse & Operations",
        "sales" => "Sales & Customer Support",
        other => other,
    }
}

#[derive(Debug)]
pub struct RecordsPreviewHttpResponse {
    pub data: Value,
    pub context: Value,
}

pub struct RecordsPreviewService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: RecordsConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> RecordsPreviewService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: RecordsConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.read".into(),
            module: None,
            destination: "requests".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        move || {
            let mut request = input()?;
            request.mutation = false;
            Ok(request)
        }
    }

    /// Preview the route a draft would receive without saving it or starting
    /// an approval cycle.
    pub async fn preview<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        request_id: Option<String>,
        request: SaveEmployeeRequestInput,
    ) -> Result<RecordsPreviewHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding_id().clone();
        let clock = self.clock.clone();
        let request = request.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                RecordsSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    let request_id = request_id.clone();
                    let request = request.clone();
                    Box::pin(async move {
                        authorize(current, &holding)?;
                        let data = preview(
                            connection,
                            current,
                            request_id.as_deref(),
                            request,
                            clock.now().get(),
                        )
                        .await?;
                        Ok(RecordsPreviewHttpResponse {
                            data,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }
}

fn authorize(
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
) -> Result<(), BusinessError> {
    if current.holding_id() != holding {
        return Err(scope());
    }
    current.require_permission("records.read")
}

async fn row(
    connection: &mut PgConnection,
    company: &str,
    id: &str,
) -> Result<Option<Value>, Error> {
    let image: Option<String> = sqlx::query_scalar(
        "SELECT to_jsonb(r)::text FROM employee_requests r WHERE r.id=$1 AND r.company_id=$2",
    )
    .bind(id)
    .bind(company)
    .fetch_optional(&mut *connection)
    .await?;
    image
        .map(|image| serde_json::from_str(&image).map_err(|_| invalid_row()))
        .transpose()
}

fn text<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    row.get(key).and_then(Value::as_str)
}

async fn preview(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    request_id: Option<&str>,
    request: SaveEmployeeRequestInput,
    policy_now: i64,
) -> Result<Value, Error> {
    let workspace = current.selection().workspace();
    let company = workspace.company_id.as_str();
    let actor = current.user_id().as_str();
    if !company_member(connection, company, actor).await? {
        return Err(business(forbidden(
            "MEMBERSHIP_REQUIRED",
            "Current company membership is required.",
        )));
    }
    let input = validate(request).map_err(business)?;
    let saved = match request_id {
        Some(id) => {
            let row = row(connection, company, id).await?.ok_or_else(not_found)?;
            let access = request_access(connection, current, &row, policy_now)
                .await?
                .ok_or_else(not_found)?;
            if !access.own || !editable(text(&row, "state").unwrap_or("")) {
                return Err(business(forbidden(
                    "REQUEST_LOCKED",
                    "Only an unsubmitted request can be previewed.",
                )));
            }
            if text(&row, "kind") != Some(input.kind.as_str())
                || text(&row, "parent_request_id") != input.parent_request_id.as_deref()
            {
                return Err(business(invalid(
                    "REQUEST_IDENTITY",
                    "Request kind and original service job cannot change.",
                )));
            }
            Some(row)
        }
        None => None,
    };
    let mut requester = saved
        .as_ref()
        .and_then(|row| text(row, "requester_user_id"))
        .unwrap_or(actor)
        .to_owned();
    if let Some(parent_id) = input.parent_request_id.as_deref() {
        let parent = row(connection, company, parent_id)
            .await?
            .ok_or_else(not_found)?;
        let access = request_access(connection, current, &parent, policy_now)
            .await?
            .ok_or_else(not_found)?;
        if text(&parent, "kind") != Some("service")
            || input.kind == "service"
            || !(access.member || access.own)
            || terminal(text(&parent, "state").unwrap_or(""))
        {
            return Err(business(forbidden(
                "RESOURCE_LINK_FORBIDDEN",
                "Open an active service job you handle or requested.",
            )));
        }
        requester = text(&parent, "requester_user_id").unwrap_or(actor).to_owned();
    }
    let branch_id = input
        .branch_id
        .clone()
        .or_else(|| workspace.branch_id.as_ref().map(|id| id.as_str().to_owned()));
    let department_id = input.department_id.clone().or_else(|| {
        workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned())
    });
    let target = RecordScope {
        company_id: company.to_owned(),
        branch_id: branch_id.clone(),
        department_id: department_id.clone(),
    };
    let assignment = current.selection().assignment();
    let team_actor = ServiceTeamActor {
        company_id: company.to_owned(),
        branch_id: workspace.branch_id.as_ref().map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        user_id: actor.to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        holding_owner: assignment.role == "holding_owner",
    };
    validate_service_scope(connection, &team_actor, &target).await?;
    if !service_member(connection, &target, &requester).await? {
        return Err(business(forbidden(
            "REQUEST_SCOPE_FORBIDDEN",
            "Requester is outside this workspace.",
        )));
    }
    let created_by = saved
        .as_ref()
        .and_then(|row| text(row, "created_by"))
        .unwrap_or(actor)
        .to_owned();
    if input.kind == "service" {
        return service_preview(
            connection,
            company,
            &input.category,
            branch_id.as_deref(),
            department_id.as_deref(),
        )
        .await;
    }
    let details = submitted_details(
        connection,
        company,
        &input.kind,
        &input.title,
        &input.description,
        &input.location,
        input.needed_date.as_deref(),
        &input.items_json,
        &input.currency,
        &requester,
        &created_by,
        branch_id.as_deref(),
        department_id.as_deref(),
    )
    .await;
    let outcome = match details {
        Err(PgTransactionError::Business(error))
            if matches!(error.kind, FailureKind::InvalidInput | FailureKind::Conflict) =>
        {
            return Ok(json!({"steps":[],"blockers":[error.message]}));
        }
        Err(error) => return Err(error),
        Ok(outcome) => outcome,
    };
    let steps = match outcome {
        RouteOutcome::Blocked(reason) => {
            return Ok(named_route(Vec::new(), Some(reason), &[], actor));
        }
        RouteOutcome::Ready(steps) => steps,
    };
    let user_ids: Vec<String> = steps.iter().map(|step| step.user_id.clone()).collect();
    let names = names(connection, company, &user_ids).await?;
    Ok(named_route(
        steps,
        None,
        &names,
        actor,
    ))
}

/// `submittedRoute`'s detail gates and the requester placement check.
#[allow(clippy::too_many_arguments)]
async fn submitted_details(
    connection: &mut PgConnection,
    company: &str,
    kind: &str,
    title: &str,
    description: &str,
    location: &str,
    needed_date: Option<&str>,
    items_json: &str,
    currency: &str,
    requester: &str,
    created_by: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<RouteOutcome, Error> {
    if title.chars().count() < 2
        || description.chars().count() < 2
        || location.trim().is_empty()
    {
        return Err(business(invalid(
            "REQUEST_DETAILS_REQUIRED",
            "Add a title, description or purpose, and location before submitting.",
        )));
    }
    let items: Vec<Value> = serde_json::from_str(items_json).map_err(|_| {
        business(invalid(
            "REQUEST_INVALID",
            "The request items are invalid.",
        ))
    })?;
    let invalid_item = items.is_empty()
        || items.iter().any(|item| {
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let quantity = item
                .get("quantity")
                .and_then(Value::as_str)
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && *value > 0.0);
            description.is_empty() || quantity.is_none()
        });
    if invalid_item {
        return Err(business(invalid(
            "RESOURCE_DETAILS_REQUIRED",
            if kind == "equipment" {
                "Add the requested items, positive quantities, and needed date."
            } else {
                "Add the requested items and positive quantities."
            },
        )));
    }
    if kind == "equipment" && needed_date.is_none() {
        return Err(business(invalid(
            "RESOURCE_DETAILS_REQUIRED",
            "Add the requested items, positive quantities, and needed date.",
        )));
    }
    if items.iter().any(|item| {
        item.get("estimatedCost")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.trim().is_empty())
    }) && currency.trim().is_empty()
    {
        return Err(business(invalid(
            "CURRENCY_REQUIRED",
            "Choose a currency for estimated costs.",
        )));
    }
    let staff = active_staff(connection, company, requester)
        .await
        .map_err(business)?;
    let Some(staff) = staff else {
        return Err(business(conflict(
            "STAFF_LINK_REQUIRED",
            "An active employee or contractor engagement and account are required in this company.",
        )));
    };
    if staff.branch_id.as_deref() != branch_id || staff.department_id.as_deref() != department_id {
        return Err(business(conflict(
            "REQUESTER_LOCATION_REQUIRED",
            "Use the requester’s active branch and department. Review their People profile.",
        )));
    }
    if kind == "purchase" {
        purchase_steps(connection, company, requester, created_by, branch_id, department_id).await
    } else {
        department_steps(connection, company, requester).await
    }
}

#[derive(Clone)]
struct RouteStep {
    stage: String,
    user_id: String,
}

enum RouteOutcome {
    Ready(Vec<RouteStep>),
    Blocked(String),
}

impl From<BusinessError> for RouteOutcome {
    fn from(error: BusinessError) -> Self {
        RouteOutcome::Blocked(error.message.to_owned())
    }
}

fn facts(people: &[erpx_people_payroll_server::public::staff_facts::StaffPersonFact]) -> Vec<DepartmentPersonFact> {
    people
        .iter()
        .map(|person| DepartmentPersonFact {
            user_id: person.user_id.clone(),
            person_id: person.person_id.clone(),
            department_id: person.department_id.clone(),
            position_id: person.position_id.clone(),
            level_number: person.level_number,
            manager_person_id: person.manager_person_id.clone(),
            engagement_id: person.engagement_id.clone(),
            engagement_version: person.engagement_version,
        })
        .collect()
}

async fn department_steps(
    connection: &mut PgConnection,
    company: &str,
    requester: &str,
) -> Result<RouteOutcome, Error> {
    let people = match staff_people(connection, company).await {
        Ok(people) => people,
        Err(error) => return Ok(error.into()),
    };
    let route = match staff_department_route(connection, company, requester, &facts(&people)).await {
        Ok(route) => route,
        Err(error) => return Ok(error.into()),
    };
    if let Some(reason) = route.blocked_reason {
        return Ok(RouteOutcome::Blocked(reason));
    }
    Ok(RouteOutcome::Ready(
        route
            .steps
            .into_iter()
            .map(|step| RouteStep {
                stage: step.stage.unwrap_or(step.authority),
                user_id: step.user_id,
            })
            .collect(),
    ))
}

#[derive(Clone)]
struct ExpensePerson {
    user_id: String,
    person_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    position_id: Option<String>,
    level_number: Option<i64>,
    manager_person_id: Option<String>,
}

#[derive(Clone)]
struct PositionFact {
    id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    is_ceo: bool,
    active: bool,
}

type ExpensePersonRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i32>,
    Option<String>,
);

async fn expense_people(
    connection: &mut PgConnection,
    company: &str,
) -> Result<Vec<ExpensePerson>, Error> {
    let rows: Vec<ExpensePersonRow> = sqlx::query_as(
            "SELECT p.user_id,p.id,e.branch_id,e.department_id,e.position_id,\
             l.level_number,e.manager_person_id FROM hr_people p \
             JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id \
             LEFT JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id \
             LEFT JOIN organization_positions pos ON pos.id=e.position_id AND pos.company_id=e.company_id AND pos.active=1 \
             WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL \
               AND e.status='active' \
               AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') \
               AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) \
             ORDER BY p.legal_name,e.start_date DESC,e.id",
        )
        .bind(company)
        .fetch_all(&mut *connection)
        .await?;
    Ok(rows
        .into_iter()
        .map(
            |(user_id, person_id, branch_id, department_id, position_id, level_number, manager_person_id)| {
                ExpensePerson {
                    user_id,
                    person_id,
                    branch_id,
                    department_id,
                    position_id,
                    level_number: level_number.map(i64::from),
                    manager_person_id,
                }
            },
        )
        .collect())
}

type PositionRow = (String, Option<String>, Option<String>, bool, bool);

async fn expense_positions(
    connection: &mut PgConnection,
    company: &str,
) -> Result<Vec<PositionFact>, Error> {
    let rows: Vec<PositionRow> = sqlx::query_as(
        "SELECT id,branch_id,department_id,is_ceo=1,active=1 FROM organization_positions WHERE company_id=$1",
    )
    .bind(company)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, branch_id, department_id, is_ceo, active)| PositionFact {
            id,
            branch_id,
            department_id,
            is_ceo,
            active,
        })
        .collect())
}

fn reporting_issues(
    person: &ExpensePerson,
    people: &[ExpensePerson],
    positions: &[PositionFact],
) -> Vec<String> {
    let mut issues = Vec::new();
    let position = person
        .position_id
        .as_deref()
        .and_then(|id| positions.iter().find(|position| position.id == id && position.active));
    if person.level_number.is_none() {
        issues.push("Assign one of the six staff levels.".to_owned());
    }
    let Some(position) = position else {
        issues.push("Assign an active position.".to_owned());
        if person.manager_person_id.is_none() {
            issues.push("Assign a reporting manager.".to_owned());
        }
        return issues;
    };
    if position.branch_id.is_some() && position.branch_id != person.branch_id
        || position.department_id.is_some() && position.department_id != person.department_id
    {
        issues.push("Position does not match staff placement.".to_owned());
    }
    if position.is_ceo && person.level_number != Some(1) {
        issues.push("The CEO must have Level 1.".to_owned());
    }
    if person.manager_person_id.is_none() {
        if !position.is_ceo {
            issues.push("Assign a reporting manager.".to_owned());
        }
        return issues;
    }
    let mut seen = std::collections::BTreeSet::new();
    seen.insert(person.person_id.clone());
    let mut current = person;
    while let Some(manager_id) = current.manager_person_id.as_ref() {
        if !seen.insert(manager_id.clone()) {
            issues.push("Correct the circular reporting relationship.".to_owned());
            break;
        }
        let managers: Vec<&ExpensePerson> = people
            .iter()
            .filter(|candidate| &candidate.person_id == manager_id)
            .collect();
        let Some(manager) = managers.first().filter(|_| managers.len() == 1) else {
            issues.push(
                "The reporting manager needs one active engagement in this company.".to_owned(),
            );
            break;
        };
        if manager.level_number.is_none()
            || current.level_number.is_none()
            || manager.level_number >= current.level_number
        {
            issues.push("The reporting manager must have a more senior level.".to_owned());
        }
        current = manager;
    }
    issues
}

async fn role_users(
    connection: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    role: Option<&str>,
) -> Result<Vec<String>, Error> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT a.user_id FROM assignments a \
         JOIN hr_people p ON p.user_id=a.user_id AND p.company_id=a.company_id \
         JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id \
         WHERE a.company_id=$1 \
           AND ($2::text IS NULL OR iam_role_allows(a.role,a.company_id,'workflow.'||$2)) \
           AND a.revoked_at IS NULL \
           AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
           AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
           AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
           AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
           AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=$3 \
             OR a.scope_kind='department' AND a.scope_node_id=$4) \
           AND p.status='active' AND p.merged_into_id IS NULL \
           AND e.status='active' \
           AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') \
           AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) \
         GROUP BY a.user_id ORDER BY a.user_id",
    )
    .bind(company)
    .bind(role)
    .bind(branch)
    .bind(department)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows)
}

fn independent_spending_team(
    preparers: &[String],
    reviewers: &[String],
    payers: &[String],
    excluded: &[String],
) -> bool {
    preparers.iter().any(|preparer| {
        !excluded.iter().any(|id| id == preparer)
            && reviewers.iter().any(|reviewer| {
                reviewer != preparer
                    && !excluded.iter().any(|id| id == reviewer)
                    && payers.iter().any(|payer| {
                        payer != preparer
                            && payer != reviewer
                            && !excluded.iter().any(|id| id == payer)
                    })
            })
    })
}

/// Read-only equivalent of `purchase_expense_plan` for the preview surface.
async fn purchase_steps(
    connection: &mut PgConnection,
    company: &str,
    requester: &str,
    created_by: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<RouteOutcome, Error> {
    let people = expense_people(connection, company).await?;
    let positions = expense_positions(connection, company).await?;
    let Some(person) = people.iter().find(|person| person.user_id == requester).cloned() else {
        return Ok(RouteOutcome::Blocked(
            "Complete the requester’s People profile.".to_owned(),
        ));
    };
    let template: Option<(i64, String)> = sqlx::query_as(
        "SELECT version,exceptions_json FROM spending_approval_templates WHERE company_id=$1",
    )
    .bind(company)
    .fetch_optional(&mut *connection)
    .await?;
    let (_, exceptions_json) = template.unwrap_or((1, "[]".to_owned()));
    let exceptions: Vec<Value> = serde_json::from_str(&exceptions_json).unwrap_or_default();
    let exception = exceptions
        .into_iter()
        .filter(|exception| {
            exception
                .get("positionId")
                .and_then(Value::as_str)
                .is_none_or(|value| value.is_empty() || Some(value) == person.position_id.as_deref())
                && exception
                    .get("requestKind")
                    .and_then(Value::as_str)
                    .is_none_or(|value| value.is_empty() || value == "purchase")
        })
        .max_by_key(|exception| {
            exception
                .get("positionId")
                .and_then(Value::as_str)
                .is_some_and(|value| !value.is_empty()) as i32
                * 2
                + exception
                    .get("requestKind")
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.is_empty()) as i32
        });
    let issues = reporting_issues(&person, &people, &positions);
    let remaining: Vec<String> = issues
        .into_iter()
        .filter(|issue| !(exception.is_some() && issue == "Assign a reporting manager."))
        .collect();
    if !remaining.is_empty() {
        return Ok(RouteOutcome::Blocked(remaining.join(" ")));
    }
    let facts = facts(
        &staff_people(connection, company)
            .await
            .map_err(business)?,
    );
    let department = staff_department_route(connection, company, requester, &facts)
        .await
        .map_err(business)?;
    if let Some(reason) = department.blocked_reason {
        return Ok(RouteOutcome::Blocked(reason));
    }
    let members = role_users(connection, company, branch_id, department_id, None).await?;
    if !members.iter().any(|user| user == requester) {
        return Ok(RouteOutcome::Blocked(
            "The requester’s account must cover this branch and department.".to_owned(),
        ));
    }
    let mut forbidden = vec![requester.to_owned(), created_by.to_owned()];
    for step in &department.steps {
        forbidden.push(step.user_id.clone());
    }
    let pick = |role_ids: &[String], level_limit: bool| -> Vec<String> {
        people
            .iter()
            .filter(|person| {
                person.user_id != requester
                    && role_ids.iter().any(|id| id == &person.user_id)
                    && !forbidden.iter().any(|id| id == &person.user_id)
                    && reporting_issues(person, &people, &positions).is_empty()
                    && (!level_limit || person.level_number.is_some_and(|level| level <= 4))
            })
            .map(|person| person.user_id.clone())
            .collect()
    };
    let preparers = pick(
        &role_users(connection, company, branch_id, department_id, Some("finance_preparer")).await?,
        false,
    );
    let reviewers = pick(
        &role_users(connection, company, branch_id, department_id, Some("finance_approver")).await?,
        true,
    );
    let payers = pick(
        &role_users(connection, company, branch_id, department_id, Some("treasury")).await?,
        false,
    );
    if !independent_spending_team(&preparers, &reviewers, &payers, &[]) {
        return Ok(RouteOutcome::Blocked(
            "Complete independent Accounting preparer, Accounting approver (Level 1–4), and Finance/Treasury payer profiles and scoped access.".to_owned(),
        ));
    }
    let mut steps: Vec<RouteStep> = department
        .steps
        .into_iter()
        .map(|step| RouteStep {
            stage: step.stage.unwrap_or(step.authority),
            user_id: step.user_id,
        })
        .collect();
    steps.push(RouteStep {
        stage: "accounts_review".to_owned(),
        user_id: preparers[0].clone(),
    });
    steps.push(RouteStep {
        stage: "accounts_approval".to_owned(),
        user_id: reviewers[0].clone(),
    });
    Ok(RouteOutcome::Ready(steps))
}

async fn names(
    connection: &mut PgConnection,
    company: &str,
    ids: &[String],
) -> Result<Vec<(String, String)>, Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT user_id,legal_name FROM hr_people WHERE company_id=$1 \
         AND user_id = ANY($2::text[]) AND merged_into_id IS NULL",
    )
    .bind(company)
    .bind(ids)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows)
}

fn named_route(
    steps: Vec<RouteStep>,
    blocked: Option<String>,
    names: &[(String, String)],
    actor: &str,
) -> Value {
    let steps = steps
        .iter()
        .map(|step| {
            let person = names
                .iter()
                .find(|(user, _)| user == &step.user_id)
                .map(|(_, name)| name.clone())
                .unwrap_or_else(|| "Eligible reviewer".to_owned());
            json!({
                "label": step.stage.replace('_', " "),
                "person": person,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "steps": steps,
        "blockers": blocked.into_iter().collect::<Vec<_>>(),
        "setupPath": format!("/profiles/{actor}"),
    })
}

async fn service_preview(
    connection: &mut PgConnection,
    company: &str,
    category: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<Value, Error> {
    let statement = read_statement(RD_SERVICE_TEAM_COVERAGE).ok_or_else(unavailable)?;
    let teams: Vec<(String, i64, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(placeholders(
        &format!(
            "SELECT id,version,scope_kind,scope_node_id FROM ({}) coverage",
            statement.sql
        ),
    )))
    .bind(company)
    .bind(category)
    .bind(company)
    .bind(branch_id)
    .bind(department_id)
    .fetch_all(&mut *connection)
    .await?;
    for team in teams {
        let leads: Vec<String> = sqlx::query_scalar(
            "SELECT user_id FROM service_team_members \
             WHERE team_id=$1 AND company_id=$2 AND responsibility='lead' ORDER BY user_id",
        )
        .bind(&team.0)
        .bind(company)
        .fetch_all(&mut *connection)
        .await?;
        if leads.is_empty() {
            continue;
        }
        let name = rfq_request_team_name(connection, company, &team.0)
            .await?
            .unwrap_or_else(|| team.0.clone());
        return Ok(json!({
            "team": name,
            "steps": [
                {"label": "Receive and assign", "person": name.clone()},
                {"label": "Resolve and request confirmation", "person": name},
                {"label": "Confirm outcome", "person": "Requester"},
            ],
            "blockers": [],
        }));
    }
    Ok(json!({
        "steps": [],
        "setupPath": "/settings?section=approvals&tab=templates#service-teams",
        "blockers": [format!(
            "Configure {} coverage for this location in Administration. Contact the Company service administrator.",
            category_label(category)
        )],
    }))
}
