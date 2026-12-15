//! Pg-backed Operations facts behind the people-payroll `PeopleCorePorts`
//! `company_authority` and `staff_settings` entries (r11w03 classification):
//! retained TS `requireCompanyAuthority`
//! (`modules/operations/server/src/adapters/staff-policy.ts:87` ->
//! `application/staff-policy.ts:78-91`) and retained TS `staffSettings`
//! overview (`adapters/staff-settings.ts:65` ->
//! `application/staff-settings.ts:46-54`), wired for people-core at
//! `modules/people-payroll/server/src/adapters/people-hr-settings.ts:68`.
//!
//! This crate does not depend on the people-payroll server crate, so the
//! people-payroll traits (`CompanyAuthorityPort`, `StaffSettingsPort` in
//! `native_r3_people_core/application.rs:99,134`) are not implemented here.
//! The Pg functions below mirror the TS inputs/outputs field-for-field; a
//! composition adapter supplies them behind those traits later.
//!
//! Trait-shape gap (fail closed, never faked): both TS facts are bound to
//! the actor's selected assignment (`actor.assignmentId`), while the
//! people-payroll traits receive only `(company, user)`. The TS-exact
//! entry points here therefore take `assignment_id`; the `(company, user)`
//! mirrors (`*_for_user`) fail closed with `Unavailable` until composition
//! either widens the traits or resolves the selected assignment. See
//! `.scratch/dev/lanes/r11w06/REPORT.md`.

use erpx_identity_access_server::public::control_read_plan::SQL_STAFF_COMPANY_AUTHORITY;
use erpx_identity_access_server::public::permission_catalog::permission_for_roles;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::Row;
use std::time::{SystemTime, UNIX_EPOCH};

use super::native_operations_read_sql::{RD_STAFF_PEOPLE, read_statement};

/// Retained `companyAuthority` default permission (`staff-policy.ts:78,85`).
pub const DEFAULT_AUTHORITY_PERMISSION: &str = "organization.manage";

/// Retained `staff_settings_list_levels` statement (`?` binds), from the
/// organization owner plan (`organization_owner_write.rs` dispatch).
pub const SQL_STAFF_LEVELS_RETAINED: &str = "SELECT * FROM staff_levels WHERE company_id=? ORDER BY level_number ASC NULLS LAST,rank DESC,code";

/// Retained `people_payroll_rd_staff_settings_levels` statement (`?`
/// binds): the departments-with-heads read behind `staffSettings`. Despite
/// the plan kind name it returns departments, not levels.
pub const SQL_STAFF_DEPARTMENTS_RETAINED: &str = r#"SELECT n.id,n.display_name,n.branch_id,h.person_id,h.version,COALESCE(p.legal_name,'Not configured') head_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n LEFT JOIN (SELECT "department_id","company_id","person_id","version","updated_by","updated_at" FROM department_heads) h ON h.department_id=n.id AND h.company_id=n.company_id LEFT JOIN hr_people p ON p.id=h.person_id WHERE n.company_id=? AND n.kind='department' AND n.status='active' ORDER BY n.display_name"#;

/// Renumber `?` placeholders to `$n` outside single/double-quoted literals,
/// without changing any other byte (read-exec precedent). No caller SQL is
/// ever accepted: every input here is a crate-owned retained literal.
fn render_binds(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut bind = 0usize;
    let mut chars = sql.chars().peekable();
    let mut in_single = false;
    let mut in_double = false;
    while let Some(ch) = chars.next() {
        if in_single {
            out.push(ch);
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    out.push(chars.next().expect("escaped quote"));
                } else {
                    in_single = false;
                }
            }
            continue;
        }
        if in_double {
            out.push(ch);
            if ch == '"' {
                in_double = false;
            }
            continue;
        }
        match ch {
            '\'' => {
                in_single = true;
                out.push(ch);
            }
            '"' => {
                in_double = true;
                out.push(ch);
            }
            '?' => {
                bind += 1;
                out.push('$');
                out.push_str(&bind.to_string());
            }
            _ => out.push(ch),
        }
    }
    out
}

fn authority_sql() -> String {
    render_binds(SQL_STAFF_COMPANY_AUTHORITY)
}

fn levels_sql() -> String {
    format!(
        "SELECT to_jsonb(l) row_json FROM ({}) l ORDER BY l.level_number ASC NULLS LAST,l.rank DESC,l.code",
        render_binds(SQL_STAFF_LEVELS_RETAINED)
    )
}

fn departments_sql() -> String {
    format!(
        "SELECT to_jsonb(d) row_json FROM ({}) d ORDER BY d.display_name",
        render_binds(SQL_STAFF_DEPARTMENTS_RETAINED)
    )
}

/// The retained `operations_rd_staff_people` registry statement, wrapped
/// for `to_jsonb` projection. Resolved per call so a registry drift fails
/// closed (`Unavailable`) instead of executing a stale literal. The outer
/// `ORDER BY` repeats the retained inner order with output column names
/// (`engagement_id`, not source `e.id`) so ordering survives wrapping.
fn staff_people_sql() -> Result<String, BusinessError> {
    let statement = read_statement(RD_STAFF_PEOPLE).ok_or_else(unavailable)?;
    if statement.bind_count != 8 {
        return Err(unavailable());
    }
    Ok(format!(
        "SELECT to_jsonb(s) row_json FROM ({}) s ORDER BY s.legal_name,s.start_date DESC,s.engagement_id",
        render_binds(statement.sql)
    ))
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_PEOPLE_CORE_PORTS_UNAVAILABLE",
        "The native operations people-core read is unavailable.",
    )
}

/// Retained TS denial (`application/staff-policy.ts:90`):
/// `BusinessRuleError(403, "COMPANY_AUTHORITY_REQUIRED", ...)`.
pub fn company_authority_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_AUTHORITY_REQUIRED",
        "A company-authorized HR administrator or owner is required.",
    )
}

/// The `(company, user)` trait shape cannot carry the selected assignment
/// both TS facts bind to, so the mirrors fail closed (503), never a
/// synthesized user-keyed success.
pub fn assignment_bound_port_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_PEOPLE_CORE_ASSIGNMENT_PORT_REQUIRED",
        "The people-core port requires the selected assignment, which the company/user trait shape does not carry.",
    )
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

/// TS `companyAuthority` permission resolution (`staff-policy.ts:81,86`):
/// a string passes through; a role list maps `it_admin` to `ai.manage`
/// first, then the exact two-role `hr_admin` pair to `organization.manage`,
/// otherwise the permission catalog (`permissionForRoles`). The two-role
/// check uses the raw list length, exactly as TS; the catalog lookup
/// dedupes and sorts inside `permission_for_roles`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthorityRoles<'a> {
    Permission(&'a str),
    Roles(&'a [&'a str]),
}

pub fn permission_for_requirement(roles: AuthorityRoles<'_>) -> String {
    match roles {
        AuthorityRoles::Permission(permission) => permission.to_owned(),
        AuthorityRoles::Roles(list) => {
            if list.contains(&"it_admin") {
                "ai.manage".to_owned()
            } else if list.len() == 2 && list.contains(&"hr_admin") {
                DEFAULT_AUTHORITY_PERMISSION.to_owned()
            } else {
                permission_for_roles(list)
            }
        }
    }
}

fn row_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    row.try_get::<Option<Value>, _>("row_json")
        .map(|value| value.unwrap_or(Value::Null))
        .map_err(|_| unavailable())
}

/// Pg-backed Operations facts for the people-core ports. Composition
/// supplies the Holding pool; no caller can supply SQL, an assignment
/// outside the actor, or a permission outside TS resolution.
pub struct PgPeopleCorePorts {
    pool: DatabasePool,
}

impl PgPeopleCorePorts {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    /// Retained `companyAuthority(actor, roles)` (`staff-policy.ts:78-83`):
    /// binds `[assignmentId, companyId, permission, now, now]` on
    /// `pc_staff_company_authority` and reports row existence. `now` is
    /// the TS `policyNow()` value (snapshot now, else wall-clock ms);
    /// composition passes its snapshot now via `company_authority_at`.
    pub async fn company_authority_at(
        &self,
        assignment_id: &str,
        company: &str,
        roles: AuthorityRoles<'_>,
        now: i64,
    ) -> Result<bool, BusinessError> {
        let permission = permission_for_requirement(roles);
        let row = sqlx::query(sqlx::AssertSqlSafe(authority_sql()))
            .bind(assignment_id)
            .bind(company)
            .bind(permission.as_str())
            .bind(now)
            .bind(now)
            .fetch_optional(self.pool.raw())
            .await
            .map_err(|_| unavailable())?;
        Ok(row.is_some())
    }

    pub async fn company_authority(
        &self,
        assignment_id: &str,
        company: &str,
        roles: AuthorityRoles<'_>,
    ) -> Result<bool, BusinessError> {
        self.company_authority_at(assignment_id, company, roles, now_ms())
            .await
    }

    /// Retained `requireCompanyAuthority(actor, roles?)`: throws the exact
    /// 403 `COMPANY_AUTHORITY_REQUIRED` when `companyAuthority` is false.
    pub async fn require_company_authority_at(
        &self,
        assignment_id: &str,
        company: &str,
        roles: AuthorityRoles<'_>,
        now: i64,
    ) -> Result<(), BusinessError> {
        if !self
            .company_authority_at(assignment_id, company, roles, now)
            .await?
        {
            return Err(company_authority_required());
        }
        Ok(())
    }

    pub async fn require_company_authority(
        &self,
        assignment_id: &str,
        company: &str,
        roles: AuthorityRoles<'_>,
    ) -> Result<(), BusinessError> {
        self.require_company_authority_at(assignment_id, company, roles, now_ms())
            .await
    }

    /// Retained `listLevels(companyId)`: `readListLevelsEffect` rows over
    /// `staff_levels`, `SELECT *` projected field-for-field (including
    /// `created_at`/`updated_at`), in retained order.
    pub async fn staff_levels(&self, company: &str) -> Result<Vec<Value>, BusinessError> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(levels_sql()))
            .bind(company)
            .fetch_all(self.pool.raw())
            .await
            .map_err(|_| unavailable())?;
        rows.iter().map(row_json).collect()
    }

    /// Retained `staffPeople(companyId)` with no filters
    /// (`staff-policy.ts:47-56`): binds
    /// `[company, now, now, null, null, null, null, null]` on the
    /// `operations_rd_staff_people` registry statement.
    pub async fn staff_people(&self, company: &str, now: i64) -> Result<Vec<Value>, BusinessError> {
        let sql = staff_people_sql()?;
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(company)
            .bind(now)
            .bind(now)
            .bind(None::<&str>)
            .bind(None::<&str>)
            .bind(None::<&str>)
            .bind(None::<&str>)
            .bind(None::<&str>)
            .fetch_all(self.pool.raw())
            .await
            .map_err(|_| unavailable())?;
        rows.iter().map(row_json).collect()
    }

    /// Retained departments read: `people_payroll_rd_staff_settings_levels`
    /// rows `{id, display_name, branch_id, person_id, version, head_name}`.
    pub async fn staff_departments(&self, company: &str) -> Result<Vec<Value>, BusinessError> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(departments_sql()))
            .bind(company)
            .fetch_all(self.pool.raw())
            .await
            .map_err(|_| unavailable())?;
        rows.iter().map(row_json).collect()
    }

    /// Retained `staffSettings(actor)` overview
    /// (`application/staff-settings.ts:46-54`): levels, people,
    /// departments and `canManage`, where `canManage` is
    /// `companyAuthority(actor)` at the default `organization.manage`
    /// permission. TS runs the four reads concurrently (`Promise.all`);
    /// sequential execution here returns the same object or the same
    /// failure.
    pub async fn staff_settings_at(
        &self,
        assignment_id: &str,
        company: &str,
        now: i64,
    ) -> Result<Value, BusinessError> {
        let levels = self.staff_levels(company).await?;
        let people = self.staff_people(company, now).await?;
        let departments = self.staff_departments(company).await?;
        let can_manage = self
            .company_authority_at(
                assignment_id,
                company,
                AuthorityRoles::Permission(DEFAULT_AUTHORITY_PERMISSION),
                now,
            )
            .await?;
        Ok(staff_settings_object(
            levels,
            people,
            departments,
            can_manage,
        ))
    }

    pub async fn staff_settings(
        &self,
        assignment_id: &str,
        company: &str,
    ) -> Result<Value, BusinessError> {
        self.staff_settings_at(assignment_id, company, now_ms())
            .await
    }
}

/// Retained `staffSettings` return shape, key-for-key:
/// `{levels, people, departments, canManage}`.
pub fn staff_settings_object(
    levels: Vec<Value>,
    people: Vec<Value>,
    departments: Vec<Value>,
    can_manage: bool,
) -> Value {
    json!({
        "levels": levels,
        "people": people,
        "departments": departments,
        "canManage": can_manage,
    })
}

/// Trait-shaped mirror of people-payroll `CompanyAuthorityPort`
/// (`company`, `user`): fail closed. The TS fact binds the selected
/// assignment, which this shape does not carry; a user-keyed `EXISTS`
/// would widen the gate beyond retained semantics.
pub async fn require_company_authority_for_user(
    _company: &str,
    _user: &str,
) -> Result<(), BusinessError> {
    Err(assignment_bound_port_required())
}

/// Trait-shaped mirror of people-payroll `StaffSettingsPort`
/// (`company`, `user`): fail closed for the same assignment reason —
/// `canManage` cannot be computed from `(company, user)` alone, and a
/// partial `{levels, people, departments}` object would fake success.
pub async fn staff_settings_for_user(_company: &str, _user: &str) -> Result<Value, BusinessError> {
    Err(assignment_bound_port_required())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_sql_literals_are_byte_pinned() {
        assert_eq!(
            SQL_STAFF_LEVELS_RETAINED,
            "SELECT * FROM staff_levels WHERE company_id=? ORDER BY level_number ASC NULLS LAST,rank DESC,code"
        );
        assert_eq!(
            SQL_STAFF_DEPARTMENTS_RETAINED,
            "SELECT n.id,n.display_name,n.branch_id,h.person_id,h.version,COALESCE(p.legal_name,'Not configured') head_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n LEFT JOIN (SELECT \"department_id\",\"company_id\",\"person_id\",\"version\",\"updated_by\",\"updated_at\" FROM department_heads) h ON h.department_id=n.id AND h.company_id=n.company_id LEFT JOIN hr_people p ON p.id=h.person_id WHERE n.company_id=? AND n.kind='department' AND n.status='active' ORDER BY n.display_name"
        );
        // Authority SQL is referenced from the identity-access owner plan,
        // so it cannot drift from `pc_staff_company_authority`.
        assert!(SQL_STAFF_COMPANY_AUTHORITY.contains("scope_kind='holding'"));
        assert!(SQL_STAFF_COMPANY_AUTHORITY.ends_with("LIMIT 1"));
    }

    #[test]
    fn rendered_sql_renumbers_every_bind() {
        let authority = authority_sql();
        assert!(!authority.contains('?'));
        assert!(authority.contains("id=$1 AND company_id=$2"));
        assert!(authority.contains("valid_from<=$4 AND valid_until>$5"));
        assert_eq!(authority.matches('$').count(), 5);

        let levels = levels_sql();
        assert!(levels.starts_with(
            "SELECT to_jsonb(l) row_json FROM (SELECT * FROM staff_levels WHERE company_id=$1"
        ));
        assert!(levels.contains("ORDER BY l.level_number ASC NULLS LAST"));

        let departments = departments_sql();
        assert!(!departments.contains('?'));
        assert!(departments.contains("WHERE n.company_id=$1"));
        // A `?` or `$` inside a quoted literal is never a bind.
        assert!(departments.contains("'Not configured'"));

        let people = staff_people_sql().expect("staff people registry statement");
        assert!(!people.contains('?'));
        assert!(people.contains("p.company_id=$1"));
        assert_eq!(people.matches('$').count(), 8);
        assert!(people.contains("ORDER BY s.legal_name,s.start_date DESC,s.engagement_id"));
    }

    #[test]
    fn render_binds_ignores_quoted_question_marks() {
        assert_eq!(
            render_binds("SELECT '?',?,'it''s ?',?"),
            "SELECT '?',$1,'it''s ?',$2"
        );
    }

    #[test]
    fn permission_resolution_matches_ts_branches() {
        assert_eq!(
            permission_for_requirement(AuthorityRoles::Permission("leave.policy.manage")),
            "leave.policy.manage"
        );
        assert_eq!(
            permission_for_requirement(AuthorityRoles::Roles(&["hr_admin"])),
            permission_for_roles(&["hr_admin"])
        );
        assert_eq!(
            permission_for_requirement(AuthorityRoles::Roles(&["owner", "hr_admin"])),
            "organization.manage"
        );
        // `it_admin` wins over the two-role `hr_admin` pair, as in TS.
        assert_eq!(
            permission_for_requirement(AuthorityRoles::Roles(&["hr_admin", "it_admin"])),
            "ai.manage"
        );
        assert_eq!(
            permission_for_requirement(AuthorityRoles::Roles(&["it_admin", "x", "y"])),
            "ai.manage"
        );
        // Three roles including `hr_admin` take the catalog path, not the pair.
        assert_eq!(
            permission_for_requirement(AuthorityRoles::Roles(&["hr_admin", "x", "y"])),
            permission_for_roles(&["hr_admin", "x", "y"])
        );
        assert_eq!(
            permission_for_requirement(AuthorityRoles::Roles(&["no-such-role"])),
            "unavailable"
        );
    }

    #[test]
    fn denial_error_matches_retained_ts_bytes() {
        let error = company_authority_required();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "COMPANY_AUTHORITY_REQUIRED");
        assert_eq!(
            error.message,
            "A company-authorized HR administrator or owner is required."
        );
    }

    #[test]
    fn staff_settings_object_keeps_retained_keys() {
        let value = staff_settings_object(
            vec![json!({"id": "level-1"})],
            vec![json!({"person_id": "person-1"})],
            vec![json!({"id": "dept-1", "head_name": "Not configured"})],
            true,
        );
        assert_eq!(value["levels"], json!([{"id": "level-1"}]));
        assert_eq!(value["people"], json!([{"person_id": "person-1"}]));
        assert_eq!(
            value["departments"],
            json!([{"id": "dept-1", "head_name": "Not configured"}])
        );
        assert_eq!(value["canManage"], json!(true));
        assert_eq!(value.as_object().expect("object").len(), 4);
    }

    #[tokio::test]
    async fn user_shaped_mirrors_fail_closed() {
        let error = require_company_authority_for_user("co-1", "user-1")
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            error.code,
            "OPERATIONS_PEOPLE_CORE_ASSIGNMENT_PORT_REQUIRED"
        );

        let error = staff_settings_for_user("co-1", "user-1").await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            error.code,
            "OPERATIONS_PEOPLE_CORE_ASSIGNMENT_PORT_REQUIRED"
        );
    }
}
