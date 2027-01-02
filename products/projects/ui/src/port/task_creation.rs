use std::collections::BTreeSet;

use serde_json::Value;

use super::{
    CreateProjectTask, CreateProjectTaskReceipt, ProjectsError, TaskCreationDepartmentOption,
    TaskCreationLevelOption, TaskCreationOptions, TaskCreationPersonOption, bare_id, key_ok,
    malformed, opt_some_text, req_nonempty, req_num, req_text, save_task_state, task_save_body,
    validate_task_save_fields,
};

fn task_creation_person_of(
    row: &Value,
    kind: &str,
) -> Result<TaskCreationPersonOption, ProjectsError> {
    let user_id = req_nonempty(row, "user_id", kind)?;
    if user_id.encode_utf16().count() > 200 || user_id.chars().any(char::is_control) {
        return Err(malformed(kind));
    }
    Ok(TaskCreationPersonOption {
        user_id,
        legal_name: req_nonempty(row, "legal_name", kind)?,
        department_id: opt_some_text(row, "department_id", kind)?,
        level_id: opt_some_text(row, "level_id", kind)?,
        level_name: opt_some_text(row, "level_name", kind)?,
    })
}

fn task_creation_level_of(
    row: &Value,
    kind: &str,
) -> Result<TaskCreationLevelOption, ProjectsError> {
    Ok(TaskCreationLevelOption {
        id: req_nonempty(row, "id", kind)?,
        name: req_nonempty(row, "name", kind)?,
        rank: req_num(row, "rank", kind)?,
    })
}

fn task_creation_department_of(
    row: &Value,
    kind: &str,
) -> Result<TaskCreationDepartmentOption, ProjectsError> {
    Ok(TaskCreationDepartmentOption {
        id: req_nonempty(row, "id", kind)?,
        display_name: req_nonempty(row, "display_name", kind)?,
    })
}

pub(super) fn task_options_rows_of(
    options: &Value,
    container_kind: &str,
    row_kind: &str,
) -> Result<TaskCreationOptions, ProjectsError> {
    let people_rows = options
        .get("people")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(container_kind))?;
    let levels_rows = options
        .get("levels")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(container_kind))?;
    let departments_rows = options
        .get("departments")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed(container_kind))?;
    let people = people_rows
        .iter()
        .map(|row| task_creation_person_of(row, row_kind))
        .collect::<Result<Vec<TaskCreationPersonOption>, ProjectsError>>()?;
    let levels = levels_rows
        .iter()
        .map(|row| task_creation_level_of(row, row_kind))
        .collect::<Result<Vec<TaskCreationLevelOption>, ProjectsError>>()?;
    let departments = departments_rows
        .iter()
        .map(|row| task_creation_department_of(row, row_kind))
        .collect::<Result<Vec<TaskCreationDepartmentOption>, ProjectsError>>()?;
    let mut seen_people = BTreeSet::new();
    if people
        .iter()
        .any(|found| !seen_people.insert(found.user_id.clone()))
    {
        return Err(malformed(row_kind));
    }
    let mut seen_levels = BTreeSet::new();
    if levels.iter().any(|found| !seen_levels.insert(found.id.clone())) {
        return Err(malformed(row_kind));
    }
    let mut seen_departments = BTreeSet::new();
    if departments
        .iter()
        .any(|found| !seen_departments.insert(found.id.clone()))
    {
        return Err(malformed(row_kind));
    }
    Ok(TaskCreationOptions {
        people,
        levels,
        departments,
    })
}

pub(super) fn task_creation_options_of(
    data: &Value,
    can_create: bool,
) -> Result<TaskCreationOptions, ProjectsError> {
    let options = data
        .get("options")
        .ok_or_else(|| malformed("task creation workspace"))?;
    let parsed =
        task_options_rows_of(options, "task creation workspace", "task creation option")?;
    if !can_create && !parsed.is_empty() {
        return Err(malformed("task creation workspace"));
    }
    Ok(parsed)
}

pub fn validate_create_project_task(input: &CreateProjectTask) -> Result<(), ProjectsError> {
    if !bare_id(&input.project_id) {
        return Err(ProjectsError::Invalid(
            "Reload the project and try again.".to_owned(),
        ));
    }
    validate_task_save_fields(
        &input.title,
        &input.description,
        &input.assignee_user_id,
        &input.due_at,
        &input.start_approvers,
        &input.completion_approvers,
    )?;
    if !key_ok(&input.key) {
        return Err(ProjectsError::Invalid(
            "Reload the project tasks and try again.".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn create_project_task_body(input: &CreateProjectTask) -> String {
    task_save_body(
        &input.title,
        &input.description,
        &input.assignee_user_id,
        &input.project_id,
        &input.due_at,
        &input.start_approvers,
        &input.completion_approvers,
        1,
        "",
    )
}

pub(super) fn create_project_task_receipt_of(
    data: &Value,
    input: &CreateProjectTask,
) -> Result<CreateProjectTaskReceipt, ProjectsError> {
    let id = req_nonempty(data, "id", "project task create")?;
    let version = req_num(data, "version", "project task create")?;
    let state = req_text(data, "state", "project task create")?;
    let want_state = save_task_state(&input.start_approvers, &input.completion_approvers);
    if id != format!("task-{}", input.key) || version != 1 || state != want_state {
        return Err(malformed("project task create"));
    }
    Ok(CreateProjectTaskReceipt { id, version, state })
}
