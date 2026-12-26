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

pub fn task_creation_data(
    project: Value,
    lifecycle_status: &str,
    facts: &TaskCreationFacts,
) -> Value {
    let decision = task_creation_decision(lifecycle_status, facts);
    serde_json::json!({
        "project": project,
        "can_create": decision.can_create,
        "reason": decision.reason,
    })
}
