use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskCreationFacts {
    pub beta: bool,
    pub records_write: bool,
    pub wbs_new_work: bool,
    pub tasks_new_work: bool,
    pub linked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskCreationDecision {
    pub can_create: bool,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TaskCreationPersonOption {
    pub user_id: String,
    pub legal_name: String,
    pub department_id: Option<String>,
    pub level_id: Option<String>,
    pub level_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TaskCreationLevelOption {
    pub id: String,
    pub name: String,
    pub rank: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TaskCreationDepartmentOption {
    pub id: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TaskCreationOptions {
    pub people: Vec<TaskCreationPersonOption>,
    pub levels: Vec<TaskCreationLevelOption>,
    pub departments: Vec<TaskCreationDepartmentOption>,
}

impl TaskCreationOptions {
    pub fn empty() -> Self {
        Self::default()
    }
}

pub fn task_creation_decision(
    lifecycle_status: &str,
    facts: &TaskCreationFacts,
) -> TaskCreationDecision {
    let has_purchase = facts.wbs_new_work && facts.tasks_new_work;
    let can_create = !facts.beta
        && lifecycle_status == "active"
        && facts.records_write
        && has_purchase
        && facts.linked;
    let reason = if can_create {
        None
    } else if !facts.linked {
        Some("An active staff profile is required to own this Project task.".to_owned())
    } else {
        Some(
            "New tasks are unavailable for this Project under your current role and purchase."
                .to_owned(),
        )
    };
    TaskCreationDecision { can_create, reason }
}

fn options_value(options: &TaskCreationOptions) -> Value {
    serde_json::json!({
        "people": options
            .people
            .iter()
            .map(|person| serde_json::json!({
                "user_id": person.user_id,
                "legal_name": person.legal_name,
                "department_id": person.department_id,
                "level_id": person.level_id,
                "level_name": person.level_name,
            }))
            .collect::<Vec<_>>(),
        "levels": options
            .levels
            .iter()
            .map(|level| serde_json::json!({
                "id": level.id,
                "name": level.name,
                "rank": level.rank,
            }))
            .collect::<Vec<_>>(),
        "departments": options
            .departments
            .iter()
            .map(|department| serde_json::json!({
                "id": department.id,
                "display_name": department.display_name,
            }))
            .collect::<Vec<_>>(),
    })
}

pub fn task_creation_data(
    project: Value,
    lifecycle_status: &str,
    facts: &TaskCreationFacts,
) -> Value {
    task_creation_data_with_options(
        project,
        lifecycle_status,
        facts,
        TaskCreationOptions::empty(),
    )
}

pub fn task_creation_data_with_options(
    project: Value,
    lifecycle_status: &str,
    facts: &TaskCreationFacts,
    options: TaskCreationOptions,
) -> Value {
    let decision = task_creation_decision(lifecycle_status, facts);
    let options = if decision.can_create {
        options
    } else {
        TaskCreationOptions::empty()
    };
    serde_json::json!({
        "project": project,
        "can_create": decision.can_create,
        "reason": decision.reason,
        "options": options_value(&options),
    })
}
