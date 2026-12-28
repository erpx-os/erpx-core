use crate::adapters::notification_statement::{
    SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD, SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL,
    SOCIAL_SOURCE_PUBLISHED_ASSIGNMENT_FENCE, current_where, purchase_prefix, scheduled, ws_where,
};
use crate::adapters::read_tail_sql::{
    social_purchase_actor_feature, social_task_origin_guard, workforce_actor_scope_exists,
};
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub struct WorkTaskSocialScopeViewer {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub revoked: bool,
    pub assignment_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub identity_version: Option<i64>,
    pub emergency_until: Option<i64>,
    pub hr_appointment_version: Option<i64>,
    pub session_id: Option<String>,
    pub authority_revision: Option<i64>,
    pub authority_assignment_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkTaskSocialScope {
    pub sql: String,
    pub binds: Vec<Value>,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TASK_WORK_READ_SCOPE_SOURCE_REQUIRED",
        "Staff Work requires the current Work read-scope port, which composition has not mounted.",
    )
}

fn text(value: &str) -> Value {
    json!(value)
}

fn opt_text(value: &Option<String>) -> Value {
    match value {
        Some(inner) => json!(inner),
        None => Value::Null,
    }
}

fn num(value: Option<i64>) -> Value {
    match value {
        Some(inner) => json!(inner),
        None => Value::Null,
    }
}

fn non_negative(value: Option<i64>) -> bool {
    value.is_none_or(|inner| inner >= 0)
}

fn validate(viewer: &WorkTaskSocialScopeViewer) -> Result<bool, BusinessError> {
    if viewer.user_id.is_empty()
        || viewer.assignment_id.is_empty()
        || viewer.role.is_empty()
        || viewer.company_id.is_empty()
        || viewer.revoked
    {
        return Err(unavailable());
    }
    let Some(assignment_version) = viewer.assignment_version else {
        return Err(unavailable());
    };
    if assignment_version <= 0
        || !non_negative(viewer.role_revision)
        || !non_negative(viewer.identity_version)
        || !non_negative(viewer.emergency_until)
        || !non_negative(viewer.hr_appointment_version)
    {
        return Err(unavailable());
    }
    let authority_parts = [
        viewer.session_id.is_some(),
        viewer.authority_revision.is_some(),
        viewer.authority_assignment_version.is_some(),
    ];
    let authority = authority_parts.iter().all(|flag| *flag);
    if authority_parts.iter().any(|flag| *flag) && !authority {
        return Err(unavailable());
    }
    if authority {
        let session = viewer.session_id.as_deref().unwrap_or_default();
        let revision = viewer.authority_revision.unwrap_or(-1);
        let authority_version = viewer.authority_assignment_version.unwrap_or(0);
        if session.is_empty() || revision < 0 || authority_version != assignment_version {
            return Err(unavailable());
        }
    }
    let scope_ok = match viewer.scope_kind.as_str() {
        "holding" => true,
        "branch" => viewer.scope_node_id.is_some()
            && viewer.branch_id.is_some()
            && viewer.scope_node_id == viewer.branch_id,
        "department" => viewer.scope_node_id.is_some()
            && viewer.department_id.is_some()
            && viewer.scope_node_id == viewer.department_id,
        _ => false,
    };
    if !scope_ok {
        return Err(unavailable());
    }
    Ok(authority)
}

fn current_args(viewer: &WorkTaskSocialScopeViewer, authority: bool) -> Vec<Value> {
    let pair = viewer.assignment_version;
    let mut args = vec![
        text(&viewer.assignment_id),
        text(&viewer.user_id),
        text(&viewer.role),
        num(pair),
        num(pair),
        num(viewer.role_revision),
        num(viewer.role_revision),
        opt_text(&viewer.session_id),
        text(&viewer.company_id),
        text(&viewer.user_id),
        num(viewer.identity_version),
        text(&viewer.company_id),
        text(&viewer.user_id),
        num(viewer.identity_version),
        num(viewer.emergency_until),
        num(viewer.emergency_until),
    ];
    if authority {
        args.push(opt_text(&viewer.session_id));
        args.push(text(&viewer.company_id));
        args.push(text(&viewer.user_id));
        args.push(text(&viewer.assignment_id));
        args.push(num(viewer.authority_revision));
        args.push(num(pair));
    }
    if let Some(hr) = viewer.hr_appointment_version {
        args.push(text(&viewer.company_id));
        args.push(text(&viewer.company_id));
        args.push(json!(hr));
        args.push(text(&viewer.user_id));
    }
    args
}

fn mode_text(mode: PackageEnforcementMode) -> &'static str {
    match mode {
        PackageEnforcementMode::Disabled => "disabled",
        PackageEnforcementMode::Shadow => "shadow",
        PackageEnforcementMode::Enforced => "enforced",
    }
}

fn access_sql() -> String {
    let head = SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD
        .replacen('?', "social_purchase_actor.user_id", 1)
        .replacen('?', "social_purchase_actor.now_ms", 1)
        .replacen('?', "social_purchase_actor.now_ms", 1);
    let fence =
        SOCIAL_SOURCE_PUBLISHED_ASSIGNMENT_FENCE.replace('?', "social_purchase_actor.assignment_id");
    format!("{head}{fence}{SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL}")
}

fn finish(sql: String, binds: Vec<Value>) -> Result<WorkTaskSocialScope, BusinessError> {
    if sql.is_empty() || sql.contains(';') || sql.matches('?').count() != binds.len() {
        return Err(unavailable());
    }
    Ok(WorkTaskSocialScope { sql, binds })
}

fn open_scope() -> WorkTaskSocialScope {
    WorkTaskSocialScope {
        sql: "TRUE".to_owned(),
        binds: Vec::new(),
    }
}

pub fn work_task_social_scope(
    viewer: &WorkTaskSocialScopeViewer,
    work: PackageEnforcementMode,
    project: PackageEnforcementMode,
    pms: PackageEnforcementMode,
) -> Result<WorkTaskSocialScope, BusinessError> {
    use PackageEnforcementMode::Enforced;
    if work != Enforced && project != Enforced && pms != Enforced {
        return Ok(open_scope());
    }
    let authority = validate(viewer)?;
    let hr = viewer.hr_appointment_version.is_some();
    let current = current_args(viewer, authority);
    let mut actor_binds = vec![
        text(&viewer.user_id),
        text(&viewer.assignment_id),
        text(&viewer.role),
        text(&viewer.company_id),
        text(&viewer.company_id),
        opt_text(&viewer.branch_id),
        opt_text(&viewer.department_id),
    ];
    actor_binds.extend(current.clone());
    let sentinel = format!(
        "pa:selected:{}:{}:{}:0",
        actor_binds.len(),
        u8::from(authority),
        u8::from(hr)
    );
    let (prefix, _) = purchase_prefix(Some(&sentinel)).map_err(|_| unavailable())?;
    let ws = format!(
        "ws:{}:{}:{}:history:0:0",
        mode_text(work),
        mode_text(project),
        mode_text(pms)
    );
    let scope_where = ws_where(&ws).map_err(|_| unavailable())?;
    let feature = social_purchase_actor_feature(&format!("{scope_where}\n AND {}", access_sql()));
    let tail = format!(
        "\n WHERE task_read_origin.task_id=t.id AND (p.id IS NULL OR p.state<>'published'\n OR NOT EXISTS({prefix}{feature})))"
    );
    let social_sql = social_task_origin_guard(
        "NOT EXISTS(",
        "task_read_origin\n LEFT JOIN social_posts p ON p.id=task_read_origin.post_id AND p.company_id=t.company_id",
        &tail,
    );
    if work != Enforced {
        return finish(social_sql, actor_binds);
    }
    let authority_where = format!(
        "{} AND {}",
        current_where(authority, hr),
        scheduled("workforce_actor_scope.company_id", "operations")
    );
    let authority_sql = workforce_actor_scope_exists(&authority_where);
    let mut binds = vec![
        text(&viewer.company_id),
        opt_text(&viewer.branch_id),
        opt_text(&viewer.department_id),
    ];
    binds.extend(current);
    binds.extend(actor_binds);
    finish(format!("{authority_sql} AND ({social_sql})"), binds)
}

#[cfg(test)]
mod tests {
    use super::{WorkTaskSocialScopeViewer, work_task_social_scope};
    use erpx_commercial_server::public::purchases::PackageEnforcementMode::{
        Disabled, Enforced, Shadow,
    };
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::{Value, json};

    fn viewer() -> WorkTaskSocialScopeViewer {
        WorkTaskSocialScopeViewer {
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            role: "employee".into(),
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            scope_kind: "holding".into(),
            scope_node_id: None,
            revoked: false,
            assignment_version: Some(3),
            role_revision: Some(7),
            identity_version: Some(11),
            emergency_until: None,
            hr_appointment_version: None,
            session_id: Some("session-1".into()),
            authority_revision: Some(5),
            authority_assignment_version: Some(3),
        }
    }

    #[test]
    fn open_modes_return_true_without_binds() {
        for (work, project, pms) in [
            (Disabled, Disabled, Disabled),
            (Disabled, Shadow, Shadow),
            (Shadow, Disabled, Disabled),
            (Shadow, Shadow, Shadow),
        ] {
            let scope = work_task_social_scope(&viewer(), work, project, pms).unwrap();
            assert_eq!(scope.sql, "TRUE");
            assert!(scope.binds.is_empty());
        }
    }

    #[test]
    fn enforced_work_splices_authority_before_the_social_origin_guard() {
        let scope = work_task_social_scope(&viewer(), Enforced, Enforced, Enforced).unwrap();
        assert!(scope.sql.starts_with("EXISTS(SELECT 1 FROM (SELECT ?::text company_id"));
        assert!(scope.sql.contains("workforce_actor_scope.company_id"));
        assert!(scope.sql.contains("f.module_id='operations'"));
        assert!(scope.sql.contains("AND (NOT EXISTS(SELECT 1 FROM social_task_origins task_read_origin"));
        assert!(scope.sql.contains("p.company_id=t.company_id"));
        assert!(scope.sql.contains("task_read_origin.task_id=t.id"));
        assert!(scope.sql.contains("WITH social_purchase_actor AS MATERIALIZED(SELECT"));
        assert!(scope.sql.contains("f.module_id='collaboration'"));
        assert_eq!(scope.sql.matches('?').count(), scope.binds.len());
        assert_eq!(scope.binds.len(), 54);
        assert_eq!(scope.binds[0], json!("company-1"));
        assert_eq!(scope.binds[1], json!("branch-1"));
        assert_eq!(scope.binds[2], Value::Null);
        assert_eq!(scope.binds[3], json!("assignment-1"));
        assert!(!scope.binds.contains(&json!("company-2")));
        assert!(!scope.sql.contains(';'));
    }

    #[test]
    fn shadow_project_enforced_is_the_social_guard_only() {
        let scope = work_task_social_scope(&viewer(), Shadow, Enforced, Disabled).unwrap();
        assert!(scope.sql.starts_with("NOT EXISTS(SELECT 1 FROM social_task_origins task_read_origin"));
        assert!(scope.sql.contains("WITH social_purchase_actor AS MATERIALIZED(SELECT"));
        assert_eq!(scope.sql.matches('?').count(), scope.binds.len());
        assert_eq!(scope.binds.len(), 29);
        assert_eq!(scope.binds[0], json!("user-1"));
        assert_eq!(scope.binds[3], json!("company-1"));
        let pms_scope = work_task_social_scope(&viewer(), Shadow, Disabled, Enforced).unwrap();
        assert!(pms_scope.sql.starts_with("NOT EXISTS(SELECT 1 FROM social_task_origins"));
        assert_eq!(pms_scope.sql.matches('?').count(), pms_scope.binds.len());
        let pms_only = work_task_social_scope(&viewer(), Disabled, Disabled, Enforced).unwrap();
        assert!(pms_only.sql.starts_with("NOT EXISTS(SELECT 1 FROM social_task_origins"));
        assert_eq!(pms_only.sql.matches('?').count(), pms_only.binds.len());
        assert_eq!(pms_only.binds.len(), 29);
    }

    #[test]
    fn hr_shape_keeps_placeholder_bind_parity() {
        let mut hr_viewer = viewer();
        hr_viewer.hr_appointment_version = Some(9);
        let scope = work_task_social_scope(&hr_viewer, Enforced, Disabled, Disabled).unwrap();
        assert_eq!(scope.sql.matches('?').count(), scope.binds.len());
        assert_eq!(scope.binds.len(), 62);
        assert!(scope.binds.contains(&json!(9i64)));
    }

    #[test]
    fn tenant_and_viewer_denials_fail_closed() {
        let mut other_tenant = viewer();
        other_tenant.company_id = String::new();
        let error = work_task_social_scope(&other_tenant, Enforced, Enforced, Enforced).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "TASK_WORK_READ_SCOPE_SOURCE_REQUIRED");
        let mut revoked = viewer();
        revoked.revoked = true;
        assert!(work_task_social_scope(&revoked, Enforced, Disabled, Disabled).is_err());
        let mut wrong_scope = viewer();
        wrong_scope.scope_kind = "department".into();
        wrong_scope.scope_node_id = Some("dept-other".into());
        wrong_scope.department_id = Some("dept-1".into());
        assert!(work_task_social_scope(&wrong_scope, Shadow, Enforced, Disabled).is_err());
        let mut partial_authority = viewer();
        partial_authority.authority_revision = None;
        assert!(work_task_social_scope(&partial_authority, Enforced, Disabled, Disabled).is_err());
        let mut drifted_authority = viewer();
        drifted_authority.authority_assignment_version = Some(4);
        assert!(work_task_social_scope(&drifted_authority, Enforced, Disabled, Disabled).is_err());
    }
}
