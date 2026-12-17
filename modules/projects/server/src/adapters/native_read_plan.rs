//! Owner-local dynamic ENG read plans for Projects.
//!
//! The executive-metric enforced reads and both Social-audience reads
//! (options site 1 and source site 2) each have one template per enforced variant: the fixed
//! production `FALSE` kind's statement with the scheduled-feature slot
//! replaced by `__ENG_SCHEDULED__`. In an isolated-engineering deployment
//! the scheduled predicate for the non-release `projects` module renders
//! `(SELECT (FALSE OR (<identity> AND EXISTS(...))) FROM (SELECT <expr>::
//! text company_id) engineering_subject)` with deployment literals
//! (run, source fingerprint, software version, manifest sha). The caller
//! passes that exact rendered string as one trailing wire value; this
//! planner strictly reconstructs and validates it (mirroring the Legal
//! owner planner) before substituting it into the one slot. Binds are
//! unchanged (the scheduled text carries no `?`). Any drift is rejected;
//! no default template is ever substituted. Templates live outside the
//! fixed `READS` registry in `native_read_sql.rs` (count unchanged).
//!
//! Declared from the lane-27 http module via `#[path]` so this file stays
//! the single planner definition without touching the adapters index.

use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::sync::OnceLock;

/// One allow-listed ENG read template.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EngTemplate {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub company_expr: &'static str,
}

/// One planned ENG read: exact statement plus positional binds (scheduled
/// wire value stripped).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlannedEngRead {
    pub sql: String,
    pub values: Vec<Value>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_ENG_READ_PLAN_INVALID",
        "Use one bounded native Projects read plan.",
    )
}

fn artifact_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

fn is_lower_hex(s: &str, len: usize) -> bool {
    s.chars().count() == len && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn extract_literal<'a>(s: &'a str, marker: &str) -> Option<&'a str> {
    let start = s.find(marker)? + marker.len();
    let rest = &s[start..];
    let stop = rest.find('\'')?;
    Some(&rest[..stop])
}

pub const RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG: &str = "projects_rd_exec_metric_projects_enforced_eng";
const SQL_RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG: &str = r#"SELECT to_char(to_timestamp(p.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND __ENG_SCHEDULED__) p WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?) AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?)) AND p.created_at>=? AND p.created_at<? GROUP BY 1 ORDER BY 1"#;
const ENG_RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG, sql: SQL_RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG, bind_count: 12, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_ENG: &str = "projects_rd_exec_metric_overdue_milestones_enforced_default_eng";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_ENG: &str = r#"SELECT min('Overdue project milestones') label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND __ENG_SCHEDULED__) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<?  ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_ENG, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_ENG, bind_count: 13, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_ENG: &str = "projects_rd_exec_metric_overdue_milestones_enforced_project_eng";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_ENG: &str = r#"SELECT min(p.title) label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND __ENG_SCHEDULED__) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_ENG, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_ENG, bind_count: 13, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_ENG: &str = "projects_rd_exec_metric_overdue_milestones_enforced_owner_eng";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_ENG: &str = r#"SELECT min(COALESCE(h.legal_name,m.owner_user_id)) label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND __ENG_SCHEDULED__) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY m.owner_user_id ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_ENG, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_ENG, bind_count: 13, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_ENG: &str = "projects_rd_exec_metric_overdue_milestones_enforced_other_eng";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_ENG: &str = r#"SELECT min('Overdue project milestones') label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND __ENG_SCHEDULED__) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY 1 ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_ENG, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_ENG, bind_count: 13, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_ENG: &str = "projects_rd_exec_metric_overdue_milestones_enforced_age_band_eng";
const SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_ENG: &str = r#"SELECT min(CASE WHEN ?-m.due_at<604800000 THEN '0-7 days' WHEN ?-m.due_at<2592000000 THEN '8-30 days' ELSE 'Over 30 days' END) label,count(*)::text value FROM staff_project_milestones m
      JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND __ENG_SCHEDULED__) p ON p.id=m.project_id AND p.company_id=m.company_id
      LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) h ON h.company_id=m.company_id AND h.user_id=m.owner_user_id AND h.merged_into_id IS NULL
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at<? AND m.due_at>=? AND m.due_at<? GROUP BY CASE WHEN ?-m.due_at<604800000 THEN '0-7 days' WHEN ?-m.due_at<2592000000 THEN '8-30 days' ELSE 'Over 30 days' END ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_ENG, sql: SQL_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_ENG, bind_count: 17, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_ENG: &str = "projects_rd_exec_metric_dependency_blockers_enforced_default_eng";
const SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_ENG: &str = r#"SELECT min('Blocked project dependencies') label,count(*)::text value,count(*)::text count_value
      FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND __ENG_SCHEDULED__) p ON p.id=m.project_id AND p.company_id=m.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed')  ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_ENG, sql: SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_ENG, bind_count: 12, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_ENG: &str = "projects_rd_exec_metric_dependency_blockers_enforced_project_eng";
const SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_ENG: &str = r#"SELECT min(p.title) label,count(*)::text value,count(*)::text count_value
      FROM staff_project_milestones m JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND __ENG_SCHEDULED__) p ON p.id=m.project_id AND p.company_id=m.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
      AND (iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)))
      AND m.company_id=p.company_id AND m.state IN ('planned','in_progress')
      AND m.due_at>=? AND m.due_at<?
      AND EXISTS(SELECT 1 FROM staff_project_milestone_dependencies dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=p.company_id AND dependency.project_id=p.id
          AND dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed') GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_ENG, sql: SQL_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_ENG, bind_count: 12, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_ENG: &str = "projects_rd_exec_metric_actual_hours_enforced_default_eng";
const SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_ENG: &str = r#"SELECT min('Tracked project hours') label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND __ENG_SCHEDULED__) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND l.state='approved' AND l.work_date BETWEEN ? AND ?
       ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_ENG, sql: SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_ENG, bind_count: 12, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_ENG: &str = "projects_rd_exec_metric_actual_hours_enforced_month_eng";
const SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_ENG: &str = r#"SELECT min(substring(l.work_date::text,1,7)) label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND __ENG_SCHEDULED__) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND l.state='approved' AND l.work_date BETWEEN ? AND ?
      GROUP BY substring(l.work_date::text,1,7) ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_ENG, sql: SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_ENG, bind_count: 12, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_ENG: &str = "projects_rd_exec_metric_actual_hours_enforced_project_eng";
const SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_ENG: &str = r#"SELECT min(p.title) label,(sum(l.minutes::numeric)*60000)::text value,count(*)::text count_value
      FROM staff_project_work_logs l JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND __ENG_SCHEDULED__) p ON p.id=l.project_id AND p.company_id=l.company_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND l.state='approved' AND l.work_date BETWEEN ? AND ?
      GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_ENG, sql: SQL_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_ENG, bind_count: 12, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_ENG: &str = "projects_rd_exec_metric_posted_cost_enforced_default_eng";
const SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_ENG: &str = r#"SELECT min('Posted project cost') label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND __ENG_SCHEDULED__) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ?
       ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_ENG, sql: SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_ENG, bind_count: 16, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_ENG: &str = "projects_rd_exec_metric_posted_cost_enforced_month_eng";
const SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_ENG: &str = r#"SELECT min(substring(j.entry_date::text,1,7)) label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND __ENG_SCHEDULED__) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ?
      GROUP BY substring(j.entry_date::text,1,7) ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_ENG, sql: SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_ENG, bind_count: 16, company_expr: "project_metric_owned.company_id" };

pub const RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_ENG: &str = "projects_rd_exec_metric_posted_cost_enforced_project_eng";
const SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_ENG: &str = r#"SELECT min(p.title) label,sum(a.amount_minor::numeric)::text value,count(*)::text count_value
      FROM staff_project_cost_allocations a JOIN (WITH project_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=project_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'finance.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=project_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=project_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects-costs' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=project_metric_owned.company_id AND starts_at<=project_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=project_metric_owned.company_id AND retained_at<=project_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='projects' AND parent.package_version IN (1)))) AND __ENG_SCHEDULED__) p ON p.id=a.project_id AND p.company_id=a.company_id
      JOIN (SELECT "id","journal_id","account_id","description","debit_minor","credit_minor","base_debit_minor","base_credit_minor","dimension_json","ordinal" FROM finance_journal_lines) l ON l.id=a.journal_line_id JOIN (SELECT "id","company_id","chart_id","period_id","journal_number","entry_date","currency","fx_rate_micros","source_type","source_id","memo","status","is_opening","version","created_by","posted_by","posted_at","reversed_by","reversed_at","created_at","updated_at" FROM finance_journals) j ON j.id=l.journal_id
      JOIN (SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts) ac ON ac.id=l.account_id
      WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)
        AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
        AND a.state='approved' AND j.status='posted' AND ac.category IN ('expense','other_expense')
        AND j.currency=? AND j.entry_date BETWEEN ? AND ?
      GROUP BY p.id ORDER BY 1 LIMIT 101"#;
const ENG_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_ENG: EngTemplate = EngTemplate { kind: RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_ENG, sql: SQL_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_ENG, bind_count: 16, company_expr: "project_metric_owned.company_id" };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_ENG: &str = "projects_rd_social_audience_options_enf_eng";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_ENG, bind_count: 22, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_ENG: &str = "projects_rd_social_audience_options_enf_hr_eng";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_ENG, bind_count: 26, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_ENG: &str = "projects_rd_social_audience_options_enf_auth_eng";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_ENG, bind_count: 28, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_ENG: &str = "projects_rd_social_audience_options_enf_auth_hr_eng";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_ENG, bind_count: 32, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_ENG: &str = "projects_rd_social_audience_options_enf_noperm_eng";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_ENG, bind_count: 22, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_ENG: &str = "projects_rd_social_audience_options_enf_noperm_hr_eng";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_ENG, bind_count: 26, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_ENG: &str = "projects_rd_social_audience_options_enf_noperm_auth_eng";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_ENG, bind_count: 28, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_ENG: &str = "projects_rd_social_audience_options_enf_noperm_auth_hr_eng";
const SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT p.id,p.title FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') ORDER BY p.title,p.id LIMIT 100"#;
const ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_ENG, bind_count: 32, company_expr: "p.company_id" };
pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_ENG: &str = "projects_rd_social_audience_source_enf_eng";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_ENG, bind_count: 23, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_ENG: &str = "projects_rd_social_audience_source_enf_hr_eng";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_ENG, bind_count: 27, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_ENG: &str = "projects_rd_social_audience_source_enf_auth_eng";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_ENG, bind_count: 29, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_ENG: &str = "projects_rd_social_audience_source_enf_auth_hr_eng";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND TRUE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_ENG, bind_count: 33, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_ENG: &str = "projects_rd_social_audience_source_enf_noperm_eng";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_ENG, bind_count: 23, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_ENG: &str = "projects_rd_social_audience_source_enf_noperm_hr_eng";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_ENG, bind_count: 27, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_ENG: &str = "projects_rd_social_audience_source_enf_noperm_auth_eng";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_ENG, bind_count: 29, company_expr: "p.company_id" };

pub const RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_ENG: &str = "projects_rd_social_audience_source_enf_noperm_auth_hr_eng";
const SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_ENG: &str = r#"WITH project_audience_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)
      SELECT jsonb_build_object('project',to_jsonb(p),'members',(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m WHERE m.project_id=p.id))::text image
      FROM staff_projects p CROSS JOIN project_audience_clock
      CROSS JOIN (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope
      WHERE p.company_id=workforce_actor_scope.company_id AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))
      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))
      AND FALSE AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=project_audience_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=project_audience_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND __ENG_SCHEDULED__ AND iam_role_allows(?::text,p.company_id,'records.read') AND p.id=?"#;
const ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_ENG: EngTemplate = EngTemplate { kind: RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_ENG, sql: SQL_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_ENG, bind_count: 33, company_expr: "p.company_id" };
const ENG_TEMPLATES: &[EngTemplate] = &[
    ENG_RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG,
    ENG_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_DEFAULT_ENG,
    ENG_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_PROJECT_ENG,
    ENG_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OWNER_ENG,
    ENG_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_OTHER_ENG,
    ENG_RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_ENG,
    ENG_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_DEFAULT_ENG,
    ENG_RD_EXEC_METRIC_DEPENDENCY_BLOCKERS_ENFORCED_PROJECT_ENG,
    ENG_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_DEFAULT_ENG,
    ENG_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_MONTH_ENG,
    ENG_RD_EXEC_METRIC_ACTUAL_HOURS_ENFORCED_PROJECT_ENG,
    ENG_RD_EXEC_METRIC_POSTED_COST_ENFORCED_DEFAULT_ENG,
    ENG_RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_ENG,
    ENG_RD_EXEC_METRIC_POSTED_COST_ENFORCED_PROJECT_ENG,
    ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_ENG,
    ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_HR_ENG,
    ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_ENG,
    ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_AUTH_HR_ENG,
    ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_ENG,
    ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_HR_ENG,
    ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_ENG,
    ENG_RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_ENG,
    ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_ENG,
    ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_HR_ENG,
    ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_ENG,
    ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_AUTH_HR_ENG,
    ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_ENG,
    ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_HR_ENG,
    ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_ENG,
    ENG_RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_ENG,
];

/// Resolve an ENG template by kind.
pub fn eng_template(kind: &str) -> Option<&'static EngTemplate> {
    ENG_TEMPLATES.iter().find(|template| template.kind == kind)
}

fn validate_roster_identity(identity: &str) -> bool {
    let Some(rest) = identity.strip_prefix(
        "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=",
    ) else {
        return false;
    };
    const MS_END: &str = " AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND (";
    let Some(ms_end) = rest.find(MS_END) else {
        return false;
    };
    let ms_str = &rest[..ms_end];
    let Ok(ms) = ms_str.parse::<u64>() else {
        return false;
    };
    if ms == 0 || ms > 9007199254740991 || ms.to_string() != ms_str {
        return false;
    }
    let Some(entries_str) = rest[ms_end + MS_END.len()..].strip_suffix(")))") else {
        return false;
    };
    let mut rest_entries = entries_str;
    let mut count = 0;
    let mut tokens: Vec<&str> = Vec::new();
    let mut oids: Vec<u64> = Vec::new();
    loop {
        let Some(r1) = rest_entries.strip_prefix("(d.datname='erpx_dev_rust_") else {
            return false;
        };
        let Some(tok_end) = r1.find("' AND d.oid=") else {
            return false;
        };
        let token = &r1[..tok_end];
        if !is_lower_hex(token, 32) || tokens.contains(&token) {
            return false;
        }
        let r2 = &r1[tok_end + "' AND d.oid=".len()..];
        const OID_END: &str =
            "::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:";
        let Some(oid_end) = r2.find(OID_END) else {
            return false;
        };
        let oid_str = &r2[..oid_end];
        let Ok(oid) = oid_str.parse::<u64>() else {
            return false;
        };
        if oid == 0 || oid > 4294967295 || oid.to_string() != oid_str || oids.contains(&oid) {
            return false;
        }
        let r3 = &r2[oid_end + OID_END.len()..];
        let Some(tok2_end) = r3.find("')") else {
            return false;
        };
        if &r3[..tok2_end] != token {
            return false;
        }
        tokens.push(token);
        oids.push(oid);
        count += 1;
        let after = &r3[tok2_end + 2..];
        if after.is_empty() {
            break;
        }
        let Some(next) = after.strip_prefix(" OR ") else {
            return false;
        };
        rest_entries = next;
    }
    count == 3
}


fn validate_eng_scheduled(scheduled: &str, company_expr: &str, artifact: &str) -> bool {
    if scheduled.is_empty() || scheduled.chars().count() > 32768 || scheduled.contains('?') {
        return false;
    }
    const FENCE: &str = "/*erpx-native-engineering-fence*/";
    if scheduled.matches(FENCE).count() > 1 {
        return false;
    }
    let ban_checked = scheduled.replace(FENCE, "");
    if ban_checked.contains(';')
        || ban_checked.contains("--")
        || ban_checked.contains("/*")
        || ban_checked.contains("*/")
    {
        return false;
    }
    const PREFIX: &str = "(SELECT (FALSE OR (";
    if !scheduled.starts_with(PREFIX)
        || !scheduled.ends_with(&format!(
            "FROM (SELECT {company_expr}::text company_id) engineering_subject)"
        ))
    {
        return false;
    }
    let (Some(run), Some(fingerprint), Some(version), Some(manifest)) = (
        extract_literal(scheduled, "engineering.run_id='"),
        extract_literal(scheduled, "engineering.source_fingerprint='"),
        extract_literal(scheduled, "engineering.software_version='"),
        extract_literal(scheduled, "engineering.release_manifest_sha256='"),
    ) else {
        return false;
    };
    if !is_lower_hex(run, 12) || !is_lower_hex(fingerprint, 64) || !is_lower_hex(manifest, 64) {
        return false;
    }
    if version != format!("release-{fingerprint}") || version != artifact {
        return false;
    }
    const ENG_MARKER: &str =
        " AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE ";
    let Some(eng_idx) = scheduled.find(ENG_MARKER) else {
        return false;
    };
    let db_marker = " OR (current_database() IN (";
    let fence_marker = " OR (/*erpx-native-engineering-fence*/ (";
    let identity = match (scheduled.find(db_marker), scheduled.find(fence_marker)) {
        (Some(idx), None) if idx < eng_idx => &scheduled[idx + " OR (".len()..eng_idx],
        (None, Some(idx)) if idx < eng_idx => &scheduled[idx + " OR (".len()..eng_idx],
        _ => return false,
    };
    if identity.starts_with("current_database() IN (") {
        let expected_identity = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        );
        if identity != expected_identity {
            return false;
        }
    } else if !validate_roster_identity(identity) {
        return false;
    }
    let expected = format!("(SELECT (FALSE OR ({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fingerprint}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT {company_expr}::text company_id) engineering_subject)");
    expected == scheduled
}

fn plan_eng_read_artifact(
    kind: &str,
    values: &[Value],
    artifact: &str,
) -> Result<PlannedEngRead, BusinessError> {
    let template = eng_template(kind).ok_or_else(invalid)?;
    if template.sql.matches("__ENG_SCHEDULED__").count() != 1 {
        return Err(invalid());
    }
    if values.len() != template.bind_count + 1 {
        return Err(invalid());
    }
    let scheduled = values[template.bind_count]
        .as_str()
        .ok_or_else(invalid)?;
    if !validate_eng_scheduled(scheduled, template.company_expr, artifact) {
        return Err(invalid());
    }
    Ok(PlannedEngRead {
        sql: template.sql.replace("__ENG_SCHEDULED__", scheduled),
        values: values[..template.bind_count].to_vec(),
    })
}

/// Plan one ENG read from binds plus the trailing scheduled wire value.
pub fn plan_eng_read(kind: &str, values: &[Value]) -> Result<PlannedEngRead, BusinessError> {
    plan_eng_read_artifact(kind, values, artifact_version())
}


#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FP: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const MANIFEST: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const ARTIFACT: &str = "release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const ROSTER_IDENTITY: &str = "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1750000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_11111111111111111111111111111111' AND d.oid=16384::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:11111111111111111111111111111111') OR (d.datname='erpx_dev_rust_22222222222222222222222222222222' AND d.oid=16385::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:22222222222222222222222222222222') OR (d.datname='erpx_dev_rust_33333333333333333333333333333333' AND d.oid=16386::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:33333333333333333333333333333333'))))";

    fn scheduled_db(expr: &str) -> String {
        format!("(SELECT (FALSE OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{FP}' AND engineering.software_version='release-{FP}' AND engineering.release_manifest_sha256='{MANIFEST}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT {expr}::text company_id) engineering_subject)")
    }

    fn scheduled_roster(expr: &str) -> String {
        format!("(SELECT (FALSE OR ({ROSTER_IDENTITY} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{FP}' AND engineering.software_version='release-{FP}' AND engineering.release_manifest_sha256='{MANIFEST}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT {expr}::text company_id) engineering_subject)")
    }

    fn binds(n: usize) -> Vec<Value> {
        (0..n).map(|i| json!(format!("v{i}"))).collect()
    }

    #[test]
    fn templates_are_slot_once_and_bounded() {
        assert_eq!(ENG_TEMPLATES.len(), 30);
        for template in ENG_TEMPLATES {
            assert_eq!(template.sql.matches("__ENG_SCHEDULED__").count(), 1, "{}", template.kind);
            assert_eq!(template.sql.matches('?').count(), template.bind_count, "{}", template.kind);
            assert!(template.kind.ends_with("_eng"), "{}", template.kind);
        }
    }

    #[test]
    fn db_list_and_roster_plans_assemble_census_statements() {
        for (kind, expr) in [
            (RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG, "project_metric_owned.company_id"),
            (RD_EXEC_METRIC_POSTED_COST_ENFORCED_MONTH_ENG, "project_metric_owned.company_id"),
            (RD_EXEC_METRIC_OVERDUE_MILESTONES_ENFORCED_AGE_BAND_ENG, "project_metric_owned.company_id"),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_ENG, "p.company_id"),
            (RD_SOCIAL_AUDIENCE_OPTIONS_ENF_NOPERM_AUTH_HR_ENG, "p.company_id"),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_ENG, "p.company_id"),
            (RD_SOCIAL_AUDIENCE_SOURCE_ENF_NOPERM_AUTH_HR_ENG, "p.company_id"),
        ] {
            let template = eng_template(kind).expect("eng template");
            assert_eq!(template.company_expr, expr, "{kind}");
            for scheduled in [scheduled_db(expr), scheduled_roster(expr)] {
                let mut values = binds(template.bind_count);
                values.push(json!(scheduled));
                let planned = plan_eng_read_artifact(kind, &values, ARTIFACT).expect("eng plan");
                assert_eq!(planned.sql, template.sql.replace("__ENG_SCHEDULED__", &scheduled), "{kind}");
                assert_eq!(planned.values, binds(template.bind_count), "{kind}");
            }
        }
        // Every template plans with its own expr and rejects the other expr.
        for template in ENG_TEMPLATES {
            let mut values = binds(template.bind_count);
            values.push(json!(scheduled_db(template.company_expr)));
            assert!(plan_eng_read_artifact(template.kind, &values, ARTIFACT).is_ok(), "{}", template.kind);
            let other = if template.company_expr == "p.company_id" {
                "project_metric_owned.company_id"
            } else {
                "p.company_id"
            };
            let mut bad = binds(template.bind_count);
            bad.push(json!(scheduled_db(other)));
            assert!(plan_eng_read_artifact(template.kind, &bad, ARTIFACT).is_err(), "{}", template.kind);
        }
    }

    #[test]
    fn drifted_scheduled_renders_are_rejected() {
        let kind = RD_EXEC_METRIC_PROJECTS_ENFORCED_ENG;
        let template = eng_template(kind).unwrap();
        let good = scheduled_db(template.company_expr);
        let cases: Vec<String> = vec![
            good.replace("0123456789ab", "0123456789AB"),            // bad hex (run)
            good.replace(FP, &"c".repeat(64)),                       // fingerprint mismatch vs version
            good.replace("release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "release-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"), // version != release-<fp> (fp still a…)
            good.replacen("engineering.enabled", "engineering.enabled;", 1), // ';' injection
            format!("{good}/*erpx-native-engineering-fence*/"),     // extra fence marker
            good.replacen("0123456789ab", "0123456789a?", 1),        // '?' in scheduled
            good.replacen("FALSE", "FALSE --", 1),                  // comment drift
        ];
        for scheduled in cases {
            let mut values = binds(template.bind_count);
            values.push(json!(scheduled));
            assert!(plan_eng_read_artifact(kind, &values, ARTIFACT).is_err());
        }
        // version != compiled artifact
        let mut values = binds(template.bind_count);
        values.push(json!(good.clone()));
        assert!(plan_eng_read_artifact(kind, &values, "release-cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc").is_err());
        // missing scheduled wire value / non-string scheduled
        assert!(plan_eng_read_artifact(kind, &binds(template.bind_count), ARTIFACT).is_err());
        let mut bad = binds(template.bind_count);
        bad.push(json!(3));
        assert!(plan_eng_read_artifact(kind, &bad, ARTIFACT).is_err());
        // roster token drift
        let roster = scheduled_roster(template.company_expr);
        let mut values = binds(template.bind_count);
        values.push(json!(roster.replace("11111111111111111111111111111111", "gggggggggggggggggggggggggggggggg")));
        assert!(plan_eng_read_artifact(kind, &values, ARTIFACT).is_err());
        let mut values = binds(template.bind_count);
        values.push(json!(roster.replace("d.oid=16384::oid", "d.oid=016384::oid")));
        assert!(plan_eng_read_artifact(kind, &values, ARTIFACT).is_err());
    }
}
