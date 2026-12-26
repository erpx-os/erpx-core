use crate::business_http::BusinessScopeSlugs;
use crate::project_read::{scope_required, unavailable_error, verified_project_actor};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest,
};
use erpx_identity_access_server::public::control_read_plan::{execute_statement, plan};
use erpx_identity_access_server::public::AccountPolicy;
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use erpx_organization_server::public::routine_editor_staff::{
    routine_editor_departments, routine_editor_levels,
};
use erpx_people_payroll_server::public::staff_facts::staff_picker_people;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, HoldingId};
use erpx_projects_server::public::project_read::{
    PgProjectRead, ProjectReadScope, not_found, read_visible_project,
};
use erpx_projects_server::public::project_task_creation::{
    TaskCreationDepartmentOption, TaskCreationFacts, TaskCreationLevelOption, TaskCreationOptions,
    TaskCreationPersonOption, task_creation_data_with_options, task_creation_decision,
};
use erpx_projects_server::public::project_task_creation_http::{
    ProjectTaskCreationHttpBackend, ProjectTaskCreationHttpFuture, ProjectTaskCreationHttpRequest,
    ProjectTaskCreationHttpResponse,
};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;

pub struct ProjectTaskCreationBackend {
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    holding_id: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
    purchase_mode: PackageEnforcementMode,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    company: CompanyId,
}

async fn planned_rows(
    connection: &mut sqlx::PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Vec<Value>, erpx_platform_shared_server::public::BusinessError> {
    let planned = plan(kind, values).map_err(|_| unavailable_error())?;
    let executed = execute_statement(connection, &planned)
        .await
        .map_err(|_| unavailable_error())?;
    executed
        .and_then(|value| {
            value
                .get("rows")
                .and_then(Value::as_array)
                .cloned()
        })
        .ok_or_else(unavailable_error)
}

pub(crate) async fn linked_active_staff(
    connection: &mut sqlx::PgConnection,
    company: &str,
    user: &str,
    now_ms: i64,
) -> Result<bool, BusinessError> {
    let rows = planned_rows(
        connection,
        "pc_staff_active_person",
        &[
            Value::String(company.to_owned()),
            Value::Number(now_ms.into()),
            Value::Number(now_ms.into()),
            Value::String(user.to_owned()),
        ],
    )
    .await?;
    Ok(rows.len() == 1)
}

pub(crate) async fn picker_options(
    connection: &mut sqlx::PgConnection,
    company: &str,
) -> Result<TaskCreationOptions, BusinessError> {
    let people = staff_picker_people(connection, company).await?;
    let levels = routine_editor_levels(connection, company).await?;
    let departments = routine_editor_departments(connection, company).await?;
    Ok(TaskCreationOptions {
        people: {
            let mut seen = HashSet::new();
            people
                .into_iter()
                .filter(|person| seen.insert(person.user_id.clone()))
                .map(|person| TaskCreationPersonOption {
                    user_id: person.user_id,
                    legal_name: person.legal_name,
                    department_id: person.department_id,
                    level_id: person.level_id,
                    level_name: person.level_name,
                })
                .collect()
        },
        levels: levels
            .into_iter()
            .map(|level| TaskCreationLevelOption {
                id: level.id,
                name: level.name,
                rank: level.rank,
            })
            .collect(),
        departments: departments
            .into_iter()
            .map(|department| TaskCreationDepartmentOption {
                id: department.id,
                display_name: department.display_name,
            })
            .collect(),
    })
}

pub(crate) fn picker_result_or_empty(
    result: Result<TaskCreationOptions, BusinessError>,
) -> TaskCreationOptions {
    result.unwrap_or_else(|_| TaskCreationOptions::empty())
}

pub(crate) fn options_value(
    options: &TaskCreationOptions,
) -> Result<Value, BusinessError> {
    serde_json::to_value(options).map_err(|_| unavailable_error())
}

pub(crate) fn empty_options_value() -> Value {
    serde_json::json!({"people": [], "levels": [], "departments": []})
}

pub(crate) fn detail_options_eligible(
    project_visible: bool,
    permitted_actions: &[String],
    linked: bool,
    can_manage: bool,
    context_current: bool,
) -> bool {
    project_visible
        && linked
        && can_manage
        && context_current
        && permitted_actions
            .iter()
            .any(|action| action == "edit" || action == "revise")
}

impl ProjectTaskCreationBackend {
    pub fn new(
        pool: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        holding_id: HoldingId,
        catalogue: Arc<CommercialCatalogue>,
        purchase_mode: PackageEnforcementMode,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        company: CompanyId,
    ) -> Self {
        Self {
            pool,
            clock,
            holding_id,
            catalogue,
            purchase_mode,
            policy,
            scopes,
            authorizer,
            company,
        }
    }

    async fn verified_actor(
        &self,
        host: &str,
        headers: &HeaderMap,
    ) -> Result<(String, String, bool), erpx_platform_shared_server::public::BusinessError> {
        verified_project_actor(
            &self.policy,
            &*self.scopes,
            &self.authorizer,
            &self.holding_id,
            &self.company,
            host,
            headers,
        )
        .await
    }

    async fn facts_and_options(
        &self,
        company: &str,
        user: &str,
        can_write_records: bool,
        lifecycle: &str,
    ) -> Result<(TaskCreationFacts, TaskCreationOptions), erpx_platform_shared_server::public::BusinessError> {
        let company_id = self.company.clone();
        let holding_id = self.holding_id.clone();
        let catalogue = self.catalogue.clone();
        let mode = self.purchase_mode;
        let now = self.clock.now();
        let company_text = company.to_owned();
        let user_text = user.to_owned();
        let lifecycle_text = lifecycle.to_owned();
        let outcome = PgUnitOfWork::new(self.pool.clone())
            .run::<_, erpx_platform_shared_server::public::BusinessError, _>(
                TransactionOptions::default(),
                move |connection| {
                    let company_id = company_id.clone();
                    let holding_id = holding_id.clone();
                    let catalogue = catalogue.clone();
                    let company_text = company_text.clone();
                    let user_text = user_text.clone();
                    let lifecycle_text = lifecycle_text.clone();
                    Box::pin(async move {
                        let beta_rows = planned_rows(
                            connection,
                            "pc_beta_access_policy",
                            &[Value::String(company_text.clone())],
                        )
                        .await?;
                        let beta = !beta_rows.is_empty();
                        let now_ms = now.get();
                        let linked =
                            linked_active_staff(connection, &company_text, &user_text, now_ms)
                                .await?;
                        let (wbs_new_work, tasks_new_work) = if mode == PackageEnforcementMode::Disabled {
                            (true, true)
                        } else {
                            let mut reader = PgCompanyPurchaseReader::new(
                                holding_id,
                                company_id.clone(),
                                connection,
                                &catalogue,
                            );
                            let inspection = reader
                                .inspect(
                                    &PurchaseRequest {
                                        capabilities: vec![
                                            "projects.wbs".to_owned(),
                                            "projects.tasks".to_owned(),
                                        ],
                                        purpose: CapabilityPurpose::NewWork,
                                        mode,
                                    },
                                    now,
                                )
                                .await?;
                            let new_work = |capability: &str| {
                                inspection.access.iter().any(|entry| {
                                    entry.capability == capability && entry.allowed_by_mode
                                })
                            };
                            (new_work("projects.wbs"), new_work("projects.tasks"))
                        };
                        let facts = TaskCreationFacts {
                            beta,
                            records_write: can_write_records,
                            wbs_new_work,
                            tasks_new_work,
                            linked,
                        };
                        let options = if task_creation_decision(&lifecycle_text, &facts).can_create {
                            picker_result_or_empty(
                                picker_options(connection, &company_text).await,
                            )
                        } else {
                            TaskCreationOptions::empty()
                        };
                        Ok((facts, options))
                    })
                },
            )
            .await;
        outcome.map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => unavailable_error(),
        })
    }
}

impl ProjectTaskCreationHttpBackend for ProjectTaskCreationBackend {
    fn read<'a>(
        &'a self,
        request: ProjectTaskCreationHttpRequest<'a>,
    ) -> ProjectTaskCreationHttpFuture<'a, ProjectTaskCreationHttpResponse> {
        Box::pin(async move {
            let (company, user, can_write_records) =
                self.verified_actor(request.host, request.headers).await?;
            crate::project_read::require_projects_wbs_history(
                &self.pool,
                &self.holding_id,
                &company,
                self.catalogue.clone(),
                self.purchase_mode,
                self.clock.now(),
            )
            .await?;
            let scope = ProjectReadScope::new(&company, &user, request.project_id)?
                .with_can_write_records(can_write_records);
            let repository = PgProjectRead::new(self.pool.clone());
            let row = read_visible_project(&scope, &repository)
                .await?
                .ok_or_else(not_found)?;
            let (facts, options) = self
                .facts_and_options(&company, &user, can_write_records, &row.lifecycle_status)
                .await?;
            let rechecked = self.verified_actor(request.host, request.headers).await?;
            if rechecked != (company.clone(), user.clone(), can_write_records) {
                return Err(scope_required());
            }
            crate::project_read::require_projects_wbs_history(
                &self.pool,
                &self.holding_id,
                &company,
                self.catalogue.clone(),
                self.purchase_mode,
                self.clock.now(),
            )
            .await?;
            let final_row = read_visible_project(&scope, &repository)
                .await?
                .ok_or_else(not_found)?;
            if final_row.lifecycle_status != row.lifecycle_status
                || final_row.version != row.version
                || final_row != row
            {
                return Err(scope_required());
            }
            let project = serde_json::to_value(&row).map_err(|_| unavailable_error())?;
            let data = task_creation_data_with_options(
                project,
                &row.lifecycle_status,
                &facts,
                options,
            );
            Ok(ProjectTaskCreationHttpResponse {
                data,
                context: serde_json::json!({"userId": user, "companyId": company}),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn picker_failure_falls_back_to_empty_options() {
        let failed = picker_result_or_empty(Err(unavailable_error()));
        assert_eq!(failed, TaskCreationOptions::empty());
        assert_eq!(
            options_value(&failed).expect("empty wire"),
            empty_options_value()
        );
        let loaded = picker_result_or_empty(Ok(TaskCreationOptions {
            people: vec![TaskCreationPersonOption {
                user_id: "user-1".into(),
                legal_name: "Ann Example".into(),
                department_id: None,
                level_id: None,
                level_name: None,
            }],
            levels: Vec::new(),
            departments: Vec::new(),
        }));
        assert_eq!(loaded.people.len(), 1);
        assert_eq!(loaded.people[0].user_id, "user-1");
    }

    #[test]
    fn detail_options_need_visible_project_edit_or_revise_manage_current_link() {
        assert!(detail_options_eligible(true, &actions(&["edit"]), true, true, true));
        assert!(detail_options_eligible(true, &actions(&["revise"]), true, true, true));
        assert!(detail_options_eligible(
            true,
            &actions(&["edit", "revise"]),
            true,
            true,
            true
        ));
        assert!(!detail_options_eligible(
            false,
            &actions(&["edit"]),
            true,
            true,
            true
        ));
        assert!(!detail_options_eligible(
            true,
            &actions(&["submit"]),
            true,
            true,
            true
        ));
        assert!(!detail_options_eligible(true, &actions(&[]), true, true, true));
        assert!(!detail_options_eligible(
            true,
            &actions(&["complete", "start"]),
            true,
            true,
            true
        ));
        assert!(!detail_options_eligible(
            true,
            &actions(&["edit"]),
            false,
            true,
            true
        ));
        assert!(!detail_options_eligible(
            true,
            &actions(&["edit"]),
            true,
            false,
            true
        ));
        assert!(!detail_options_eligible(
            true,
            &actions(&["revise"]),
            true,
            true,
            false
        ));
    }

    #[test]
    fn options_value_matches_task_creation_wire() {
        let options = TaskCreationOptions {
            people: vec![TaskCreationPersonOption {
                user_id: "user-1".into(),
                legal_name: "Ann Example".into(),
                department_id: Some("dept-1".into()),
                level_id: Some("level-1".into()),
                level_name: Some("Senior".into()),
            }],
            levels: vec![TaskCreationLevelOption {
                id: "level-1".into(),
                name: "Senior".into(),
                rank: 3,
            }],
            departments: vec![TaskCreationDepartmentOption {
                id: "dept-1".into(),
                display_name: "Operations".into(),
            }],
        };
        let facts = TaskCreationFacts {
            beta: false,
            records_write: true,
            wbs_new_work: true,
            tasks_new_work: true,
            linked: true,
        };
        let data = task_creation_data_with_options(
            serde_json::json!({"id": "project-1"}),
            "active",
            &facts,
            options.clone(),
        );
        let value = options_value(&options).expect("options wire");
        assert_eq!(data["options"], value);
        assert_eq!(value["people"][0]["user_id"].as_str(), Some("user-1"));
        assert_eq!(value["people"][0]["legal_name"].as_str(), Some("Ann Example"));
        assert_eq!(value["people"][0]["department_id"].as_str(), Some("dept-1"));
        assert_eq!(value["people"][0]["level_id"].as_str(), Some("level-1"));
        assert_eq!(value["people"][0]["level_name"].as_str(), Some("Senior"));
        assert_eq!(value["levels"][0]["id"].as_str(), Some("level-1"));
        assert_eq!(value["levels"][0]["name"].as_str(), Some("Senior"));
        assert_eq!(value["levels"][0]["rank"].as_i64(), Some(3));
        assert_eq!(value["departments"][0]["id"].as_str(), Some("dept-1"));
        assert_eq!(
            value["departments"][0]["display_name"].as_str(),
            Some("Operations")
        );
        let empty = options_value(&TaskCreationOptions::empty()).expect("empty wire");
        assert_eq!(empty, empty_options_value());
        assert!(empty["people"].as_array().is_some_and(|rows| rows.is_empty()));
        assert!(empty["levels"].as_array().is_some_and(|rows| rows.is_empty()));
        assert!(empty["departments"]
            .as_array()
            .is_some_and(|rows| rows.is_empty()));
    }
}
