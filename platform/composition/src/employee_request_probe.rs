//! Composition assembly for the Work Projection employee-request read.
//!
//! Binds the records `requestAccess` use case to its owner ports on the
//! caller's serializable Holding transaction: Organization
//! department-step eligibility (roster from People Payroll staff
//! facts), Workflow staff-step override, Support service member /
//! team handlers, Identity company-authority + People Payroll
//! spending/resource routes, and the Identity employee-request list
//! enumeration. Deny outcomes drop the candidate (retained 404
//! semantics); every other failure propagates so the snapshot
//! degrades the source by its exact label.

use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_organization_server::public::department_step_eligible::{
    DepartmentStepPersonFact, PgDepartmentStepEligibility,
};
use erpx_people_payroll_server::public::expense_ports::{
    PgExpenseDepartmentPort, PgExpenseIdentityPort,
};
use erpx_people_payroll_server::public::expense_route::{
    SavedStepFact, SpendingStepCandidatesRequest, resource_request_route,
    spending_step_candidates,
};
use erpx_people_payroll_server::public::spending_users::SpendingScope;
use erpx_people_payroll_server::public::staff_facts::staff_people;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use erpx_records_server::public::employee_request_source::EmployeeRequestScope;
use erpx_records_server::public::employee_request_work::{
    EmployeeRequestWorkAccess, employee_request_work_item,
    read_employee_request_work_facts_for_ids,
};
use erpx_records_server::public::request_access::{
    EmployeeRequestAccessActor, EmployeeRequestAccessPorts, RequestAccessHandlerFact,
    RequestAccessOutcome, RequestAccessRouteFact, RequestAccessRouteStepFact, RequestAccessScope,
    StaffStepOverrideActor, StaffStepOverrideContext, request_access,
};
use erpx_support_server::public::service_teams::{
    RecordScope, team_handlers,
};
use erpx_work_projection_server::public::work_snapshot_read::EmployeeRequestWorkPresentationRow;
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::future::Future;

type Error = PgTransactionError<BusinessError>;

fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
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

fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(number)) => number.as_i64().is_some_and(|n| n != 0)
            || number.as_f64().is_some_and(|n| n != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

/// Records ports implementation over the snapshot connection. The
/// roster for department-step eligibility loads once per batch from
/// the People Payroll staff-facts read.
struct EmployeeRequestPortsImpl<'c> {
    connection: &'c mut PgConnection,
    now: i64,
    roster: Option<Vec<DepartmentStepPersonFact>>,
}

impl<'c> EmployeeRequestPortsImpl<'c> {
    async fn roster(&mut self, company_id: &str) -> Result<&[DepartmentStepPersonFact], Error> {
        if self.roster.is_none() {
            let people = staff_people(&mut *self.connection, company_id).await?;
            self.roster = Some(
                people
                    .into_iter()
                    .map(|person| DepartmentStepPersonFact {
                        user_id: person.user_id,
                        person_id: person.person_id,
                        position_id: person.position_id,
                    })
                    .collect(),
            );
        }
        Ok(self.roster.as_deref().unwrap_or_default())
    }
}

impl<'c> EmployeeRequestAccessPorts for EmployeeRequestPortsImpl<'c> {
    type Error = Error;

    fn department_step_eligible(
        &mut self,
        company_id: &str,
        user_id: &str,
        snapshot: &Value,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        Box::pin(async move {
            let roster: Vec<DepartmentStepPersonFact> = {
                let people = self.roster(company_id).await?;
                people.to_vec()
            };
            PgDepartmentStepEligibility::new()
                .department_step_eligible(
                    &mut *self.connection,
                    company_id,
                    user_id,
                    snapshot,
                    &roster,
                )
                .await
                .map_err(PgTransactionError::Business)
        })
    }

    fn can_override_staff_step(
        &mut self,
        context: &StaffStepOverrideContext,
        actor: &StaffStepOverrideActor,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        Box::pin(async move {
            erpx_workflow_server::public::staff_override::can_override_staff_step(
                &mut *self.connection,
                &erpx_workflow_server::public::staff_override::StaffStepOverrideContext {
                    company_id: context.company_id.clone(),
                    branch_id: context.branch_id.clone(),
                    department_id: context.department_id.clone(),
                    requester_user_id: context.requester_user_id.clone(),
                    preparer_user_id: context.preparer_user_id.clone(),
                    assigned_user_id: context.assigned_user_id.clone(),
                },
                &erpx_workflow_server::public::staff_override::StaffStepOverrideActor {
                    company_id: actor.company_id.clone(),
                    user_id: actor.user_id.clone(),
                    role: actor.role.clone(),
                    assignment_id: actor.assignment_id.clone(),
                },
                self.now,
            )
            .await
        })
    }

    fn service_member(
        &mut self,
        scope: &RequestAccessScope,
        user_id: &str,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        Box::pin(async move {
            let record_scope = RecordScope {
                company_id: scope.company_id.clone(),
                branch_id: scope.branch_id.clone(),
                department_id: scope.department_id.clone(),
            };
            erpx_support_server::public::service_teams::service_member(
                &mut *self.connection,
                &record_scope,
                user_id,
            )
            .await
        })
    }

    fn service_owner(
        &mut self,
        actor: &EmployeeRequestAccessActor,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send {
        Box::pin(async move {
            // Retained permissionForRoles(["holding_owner"]): first
            // customer-namespace catalog entry whose roles are exactly
            // holding_owner.
            let permission =
                erpx_identity_access_server::public::permission_catalog::permission_for_roles(&[
                    "holding_owner",
                ]);
            let row = sqlx::query(sqlx::AssertSqlSafe(renumber(
                erpx_identity_access_server::public::control_read_plan::SQL_STAFF_COMPANY_AUTHORITY,
            )))
            .bind(&actor.assignment_id)
            .bind(&actor.company_id)
            .bind(&permission)
            .bind(self.now)
            .bind(self.now)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.is_some())
        })
    }

    fn team_handlers(
        &mut self,
        scope: &RequestAccessScope,
        team_id: Option<&str>,
    ) -> impl Future<Output = Result<Vec<RequestAccessHandlerFact>, Self::Error>> + Send {
        Box::pin(async move {
            let Some(team_id) = team_id else {
                return Ok(Vec::new());
            };
            // Principals map for the members actually on the team:
            // read member ids from the registered plan, resolve
            // superseded principals, then let Support dedupe/filter.
            let statement = erpx_support_server::public::native_support_read_sql::read_statement(
                erpx_support_server::public::native_support_read_sql::RD_SERVICE_TEAM_MEMBERS_NAMED,
            )
            .ok_or_else(|| -> Error {
                BusinessError::invalid(
                    "EMPLOYEE_REQUEST_ACCESS_SOURCE_INVALID",
                    "The employee request approval route is malformed.",
                )
                .into()
            })?;
            let member_rows = sqlx::query(sqlx::AssertSqlSafe(renumber(statement.sql)))
                .bind(team_id)
                .bind(&scope.company_id)
                .fetch_all(&mut *self.connection)
                .await?;
            let mut member_ids: Vec<String> = Vec::new();
            for row in &member_rows {
                let user_id: String = row.try_get("user_id")?;
                if !member_ids.iter().any(|id| id == &user_id) {
                    member_ids.push(user_id);
                }
            }
            let principals: BTreeMap<String, String> =
                erpx_identity_access_server::public::rfq_request_membership::rfq_request_current_principals(
                    &mut *self.connection,
                    &scope.company_id,
                    &member_ids,
                )
                .await?
                .into_iter()
                .collect();
            let record_scope = RecordScope {
                company_id: scope.company_id.clone(),
                branch_id: scope.branch_id.clone(),
                department_id: scope.department_id.clone(),
            };
            let handlers = team_handlers(
                &mut *self.connection,
                &record_scope,
                Some(team_id),
                &principals,
            )
            .await?;
            Ok(handlers
                .into_iter()
                .map(|handler| RequestAccessHandlerFact {
                    user_id: handler.user_id,
                    responsibility: handler.responsibility,
                    name: handler.name,
                })
                .collect())
        })
    }

    fn spending_step_candidates(
        &mut self,
        scope: &RequestAccessScope,
        requester: &str,
        preparers: &[String],
        step: &Value,
        saved_pool: &[String],
        decision_user_ids: &[String],
    ) -> impl Future<Output = Result<Vec<String>, Self::Error>> + Send {
        Box::pin(async move {
            let scope = SpendingScope {
                company_id: scope.company_id.clone(),
                branch_id: scope.branch_id.clone(),
                department_id: scope.department_id.clone(),
            };
            let text = |key: &str| {
                step.get(key)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            };
            let candidate_user_ids: Vec<String> = step
                .get("candidateUserIds")
                .and_then(Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(|value| value.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let _ = candidate_user_ids;
            let step_fact = SavedStepFact {
                stage: text("stage"),
                required_role: text("requiredRole"),
                candidate_user_ids: saved_pool.to_vec(),
                snapshot: step.get("snapshot").cloned(),
            };
            spending_step_candidates(
                &mut *self.connection,
                &mut PgExpenseDepartmentPort,
                &mut PgExpenseIdentityPort,
                SpendingStepCandidatesRequest {
                    scope: &scope,
                    requester,
                    preparers,
                    step: &step_fact,
                    decisions: decision_user_ids,
                    now: erpx_platform_shared_server::public::TimestampMillis::new(self.now),
                },
            )
            .await
        })
    }

    fn resource_request_route(
        &mut self,
        company_id: &str,
        requester: &str,
        preparer: &str,
    ) -> impl Future<Output = Result<RequestAccessRouteFact, Self::Error>> + Send {
        Box::pin(async move {
            let fact = resource_request_route(
                &mut *self.connection,
                &mut PgExpenseDepartmentPort,
                company_id,
                requester,
                preparer,
                erpx_platform_shared_server::public::TimestampMillis::new(self.now),
            )
            .await?;
            Ok(RequestAccessRouteFact {
                steps: fact
                    .steps
                    .into_iter()
                    .map(|step| RequestAccessRouteStepFact {
                        candidate_user_ids: step.candidate_user_ids,
                        required_role: step.required_role,
                        department_policy_version_present: js_truthy(
                            step.snapshot
                                .as_ref()
                                .and_then(|snapshot| snapshot.get("departmentPolicyVersion")),
                        ),
                    })
                    .collect(),
                blocked_reason: fact.blocked_reason,
            })
        })
    }
}

/// The bound employee-request work read: enumerate candidates from
/// the retained list plan, resolve visibility per candidate through
/// the records `requestAccess` use case, and map visible rows with
/// the owner presentation mapper.
pub(crate) async fn employee_request_rows(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: erpx_platform_shared_server::public::TimestampMillis,
) -> Result<Vec<EmployeeRequestWorkPresentationRow>, Error> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let branch_id = workspace
        .branch_id
        .as_ref()
        .map(|id| id.as_str().to_owned());
    let department_id = workspace
        .department_id
        .as_ref()
        .map(|id| id.as_str().to_owned());
    let actor = EmployeeRequestAccessActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: branch_id.clone(),
        department_id: department_id.clone(),
        person_user_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
        role: assignment.role.clone(),
        assignment_id: assignment.id.as_str().to_owned(),
        permissions: current.command_iam_metadata().permissions.clone(),
    };
    let mut ports = EmployeeRequestPortsImpl {
        connection,
        now: now.get(),
        roster: None,
    };
    let owner = ports.service_owner(&actor).await?;
    let ids = erpx_identity_access_server::public::control_read_plan::list_employee_request_candidate_ids(
        &mut *ports.connection,
        &actor.company_id,
        branch_id.as_deref(),
        department_id.as_deref(),
        owner,
        &actor.user_id,
    )
    .await?;
    let scope = EmployeeRequestScope {
        company_id: actor.company_id.clone(),
        branch_id: branch_id.clone(),
        department_id: department_id.clone(),
    };
    let facts_batch = read_employee_request_work_facts_for_ids(
        &mut *ports.connection,
        &scope,
        &ids,
    )
    .await?;
    let mut presented = Vec::new();
    for facts in &facts_batch {
        let outcome = request_access(&mut ports, &actor, facts, false).await?;
        let mut access: EmployeeRequestWorkAccess = match outcome {
            RequestAccessOutcome::Granted(access) => access,
            RequestAccessOutcome::OutsideWorkspace | RequestAccessOutcome::NotAvailable => {
                continue;
            }
        };
        if access.team_name.is_none() {
            if let Some(team_id) = facts.team_id.as_deref() {
                access.team_name =
                    erpx_support_server::public::native_support_read_sql::service_team_name(
                        &mut *ports.connection,
                        team_id,
                        &actor.company_id,
                    )
                    .await?;
            }
        }
        let Some(item) = employee_request_work_item(facts, &access) else {
            continue;
        };
        presented.push(EmployeeRequestWorkPresentationRow {
            id: item.id,
            kind: item.work_type.to_owned(),
            title: item.title,
            detail: item.detail,
            href: item.href,
            status: item.status,
            updated_at: item.updated_at,
            queue: item.queue.as_str().to_owned(),
            can_act: item.can_act,
            action_kind: item.action_kind.to_owned(),
            responsible_queue: item.responsible_queue,
            next_action: item.next_action,
            blocker: item.blocker,
            due_at: item.due_at,
            relationships: item
                .relationships
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        });
    }
    Ok(presented)
}
