//! Organization Pg facts mirrored for the People Core composition ports.
//!
//! `leave_defaults` mirrors `StaffDefaultsPort::leave_defaults(company)`
//! (people-payroll `native_r3_staff`): the `leave` half of TS
//! `defaultCatalog(actor)` (`staff-defaults.ts`), i.e. the
//! `people_payroll_rd_org_leave_default_catalog` read keyed only by Company.
//! `organization_overview` mirrors
//! `OrganizationOverviewPort::overview(company, user)`
//! (people-payroll `native_r3_people_core`): the organization-owned Pg
//! collections of TS `organizationOverview` (`organization.ts`) that the
//! People Core branches consume — `templates`, `nodes`, `positions`, plus
//! `levels`. The retained overview also carries permission-shaped people,
//! change-queue, defaults-pay, spending-template, channel and pay-group
//! facts; those need actor/query inputs the `(company, user)` trait does
//! not carry and stay with their owners (see lane report).
//!
//! Both reads are SELECT-only on the caller's connection and fail closed
//! `Unavailable` on any SQL, decode or parse error. Integer/float outputs
//! carry `::bigint`/`::float8` decode casts only, as in
//! `postgres_organization_nodes`/`postgres_roster`; values and ordering are
//! the retained statements'.

use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_PEOPLE_CORE_UNAVAILABLE",
        "The Organization people-core fact is unavailable.",
    )
}

/// Retained `people_payroll_rd_org_leave_default_catalog` statement
/// (`$1` renders the retained `?` Company bind).
const LEAVE_DEFAULTS_SQL: &str = "SELECT d.level_id,d.version::bigint version,d.policy_version_id,p.name,p.effective_from,max(CASE WHEN t.code='annual' THEN r.grant_units END)::float8 annual_days,max(CASE WHEN t.code='sick' THEN r.grant_units END)::float8 sick_days FROM level_leave_defaults d JOIN leave_policy_versions p ON p.id=d.policy_version_id JOIN leave_policy_rules r ON r.policy_version_id=p.id JOIN leave_types t ON t.id=r.leave_type_id WHERE d.company_id=$1 AND d.version=(SELECT max(x.version) FROM level_leave_defaults x WHERE x.company_id=d.company_id AND x.level_id=d.level_id) GROUP BY d.level_id,d.version,d.policy_version_id,p.name,p.effective_from";

/// Retained `org_read_visible_nodes` statement; the branch/department
/// windows are the `$2..$6` binds.
const NODES_SQL: &str = "SELECT id,kind,slug,display_name,branch_id,status,hierarchy_revision::bigint hierarchy_revision FROM organization_nodes WHERE company_id=$1 AND kind IN ('company','branch','department') AND ($2::text IS NULL OR id=$3 OR branch_id=$4) AND ($5::text IS NULL OR kind!='department' OR id=$6) ORDER BY status,display_name";

/// Retained `org_access_read_levels` statement.
const LEVELS_SQL: &str = "SELECT id,name,level_number::bigint level_number FROM staff_levels WHERE company_id=$1 AND active=1 AND level_number IS NOT NULL ORDER BY level_number";

/// Retained `org_access_read_templates` statement.
const TEMPLATES_SQL: &str = "SELECT id,name,version::bigint version,positions_json FROM organization_templates WHERE company_id=$1 ORDER BY name";

/// Retained `org_readrosterpositions` statement with explicit columns.
const POSITIONS_SQL: &str = "SELECT p.id,p.company_id,p.branch_id,p.department_id,p.title,p.level_id,p.reports_to_position_id,p.requirements,p.is_ceo::bigint is_ceo,p.roster_required::bigint roster_required,p.active::bigint active,p.version::bigint version,l.level_number::bigint level_number FROM organization_positions p JOIN staff_levels l ON l.id=p.level_id AND l.company_id=p.company_id WHERE p.company_id=$1 ORDER BY l.level_number,p.title,p.id";

fn leave_value(
    level_id: String,
    version: i64,
    policy_version_id: String,
    name: String,
    effective_from: String,
    annual_days: Option<f64>,
    sick_days: Option<f64>,
) -> Value {
    json!({
        "level_id": level_id,
        "version": version,
        "policy_version_id": policy_version_id,
        "name": name,
        "effective_from": effective_from,
        "annual_days": annual_days,
        "sick_days": sick_days,
    })
}

fn template_value(
    id: String,
    name: String,
    version: i64,
    positions_json: &str,
) -> Result<Value, BusinessError> {
    let positions: Value =
        serde_json::from_str(positions_json).map_err(|_| unavailable())?;
    Ok(json!({
        "id": id,
        "name": name,
        "version": version,
        "positions": positions,
    }))
}

fn node_value(row: &PgRow) -> Result<Value, BusinessError> {
    let branch_id: Option<String> = row.try_get("branch_id").map_err(|_| unavailable())?;
    Ok(json!({
        "id": row.try_get::<String, _>("id").map_err(|_| unavailable())?,
        "kind": row.try_get::<String, _>("kind").map_err(|_| unavailable())?,
        "slug": row.try_get::<String, _>("slug").map_err(|_| unavailable())?,
        "display_name": row.try_get::<String, _>("display_name").map_err(|_| unavailable())?,
        "branch_id": branch_id,
        "status": row.try_get::<String, _>("status").map_err(|_| unavailable())?,
        "hierarchy_revision": row.try_get::<i64, _>("hierarchy_revision").map_err(|_| unavailable())?,
    }))
}

fn level_value(row: &PgRow) -> Result<Value, BusinessError> {
    Ok(json!({
        "id": row.try_get::<String, _>("id").map_err(|_| unavailable())?,
        "name": row.try_get::<String, _>("name").map_err(|_| unavailable())?,
        "level_number": row.try_get::<i64, _>("level_number").map_err(|_| unavailable())?,
    }))
}

fn position_value(row: &PgRow) -> Result<Value, BusinessError> {
    let branch_id: Option<String> = row.try_get("branch_id").map_err(|_| unavailable())?;
    let department_id: Option<String> =
        row.try_get("department_id").map_err(|_| unavailable())?;
    let reports_to: Option<String> =
        row.try_get("reports_to_position_id").map_err(|_| unavailable())?;
    let requirements: Option<String> =
        row.try_get("requirements").map_err(|_| unavailable())?;
    let level_number: Option<i64> =
        row.try_get("level_number").map_err(|_| unavailable())?;
    Ok(json!({
        "id": row.try_get::<String, _>("id").map_err(|_| unavailable())?,
        "company_id": row.try_get::<String, _>("company_id").map_err(|_| unavailable())?,
        "branch_id": branch_id,
        "department_id": department_id,
        "title": row.try_get::<String, _>("title").map_err(|_| unavailable())?,
        "level_id": row.try_get::<String, _>("level_id").map_err(|_| unavailable())?,
        "level_number": level_number,
        "reports_to_position_id": reports_to,
        "requirements": requirements,
        "is_ceo": row.try_get::<i64, _>("is_ceo").map_err(|_| unavailable())?,
        "roster_required": row.try_get::<i64, _>("roster_required").map_err(|_| unavailable())?,
        "active": row.try_get::<i64, _>("active").map_err(|_| unavailable())?,
        "version": row.try_get::<i64, _>("version").map_err(|_| unavailable())?,
    }))
}

/// Latest level leave default per level for the Company, in the retained
/// catalog row shape. Mirror of `StaffDefaultsPort::leave_defaults`.
pub async fn leave_defaults(
    c: &mut PgConnection,
    company_id: &str,
) -> Result<Value, BusinessError> {
    let company = CompanyId::new(company_id)?;
    let rows = sqlx::query_as::<_, (String, i64, String, String, String, Option<f64>, Option<f64>)>(
        LEAVE_DEFAULTS_SQL,
    )
    .bind(company.as_str())
    .fetch_all(c)
    .await
    .map_err(|_| unavailable())?;
    Ok(Value::Array(
        rows.into_iter()
            .map(|(level_id, version, policy_version_id, name, effective_from, annual_days, sick_days)| {
                leave_value(level_id, version, policy_version_id, name, effective_from, annual_days, sick_days)
            })
            .collect(),
    ))
}

fn node_window_binds(
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    (
        branch_id.map(str::to_owned),
        branch_id.map(str::to_owned),
        branch_id.map(str::to_owned),
        department_id.map(str::to_owned),
        department_id.map(str::to_owned),
    )
}

fn position_in_window(
    position_branch: Option<&str>,
    position_department: Option<&str>,
    actor_branch: Option<&str>,
    actor_department: Option<&str>,
) -> bool {
    let branch_ok = actor_branch.is_none()
        || position_branch.is_none()
        || position_branch == actor_branch;
    let department_ok = actor_department.is_none()
        || position_department.is_none()
        || position_department == actor_department;
    branch_ok && department_ok
}

/// Company-wide organization overview facts for People Core. Mirror of
/// `OrganizationOverviewPort::overview(company, user)`: the Company-wide
/// visibility window (all branch/department binds null, as the retained
/// overview runs them for an unscoped Company actor) and the caller-side
/// `organization.manage` gate the TS overview applies before reading
/// templates stay with the composition adapter. `user_id` is carried for
/// signature parity; no retained fact in this slice is user-keyed.
pub async fn organization_overview(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
) -> Result<Value, BusinessError> {
    let _ = user_id;
    organization_overview_windowed(c, company_id, None, None).await
}

pub async fn organization_overview_windowed(
    c: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<Value, BusinessError> {
    let company = CompanyId::new(company_id)?;
    let (window_branch, window_branch_id, window_branch_row, window_department, window_department_id) =
        node_window_binds(branch_id, department_id);
    let node_rows = sqlx::query(NODES_SQL)
        .bind(company.as_str())
        .bind(window_branch.as_deref())
        .bind(window_branch_id.as_deref())
        .bind(window_branch_row.as_deref())
        .bind(window_department.as_deref())
        .bind(window_department_id.as_deref())
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let nodes: Vec<Value> = node_rows
        .iter()
        .map(node_value)
        .collect::<Result<_, _>>()?;
    let level_rows = sqlx::query(LEVELS_SQL)
        .bind(company.as_str())
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let levels: Vec<Value> = level_rows
        .iter()
        .map(level_value)
        .collect::<Result<_, _>>()?;
    let template_rows = sqlx::query_as::<_, (String, String, i64, String)>(TEMPLATES_SQL)
        .bind(company.as_str())
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let mut templates = Vec::with_capacity(template_rows.len());
    for (id, name, version, positions_json) in &template_rows {
        templates.push(template_value(
            id.clone(),
            name.clone(),
            *version,
            positions_json,
        )?);
    }
    let position_rows = sqlx::query(POSITIONS_SQL)
        .bind(company.as_str())
        .fetch_all(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    let mut positions: Vec<Value> = Vec::with_capacity(position_rows.len());
    for row in &position_rows {
        let position_branch: Option<String> =
            row.try_get("branch_id").map_err(|_| unavailable())?;
        let position_department: Option<String> =
            row.try_get("department_id").map_err(|_| unavailable())?;
        if position_in_window(
            position_branch.as_deref(),
            position_department.as_deref(),
            branch_id,
            department_id,
        ) {
            positions.push(position_value(row)?);
        }
    }
    Ok(json!({
        "templates": templates,
        "nodes": nodes,
        "positions": positions,
        "levels": levels,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leave_value_maps_row_and_null_days() {
        let row = leave_value(
            "level-1".into(),
            2,
            "policy-v2".into(),
            "Standard".into(),
            "2026-01-01".into(),
            Some(12.5),
            None,
        );
        assert_eq!(
            row,
            json!({
                "level_id": "level-1",
                "version": 2,
                "policy_version_id": "policy-v2",
                "name": "Standard",
                "effective_from": "2026-01-01",
                "annual_days": 12.5,
                "sick_days": null,
            })
        );
    }

    #[test]
    fn template_value_parses_positions_json() {
        let row = template_value(
            "tpl-1".into(),
            "Sales".into(),
            3,
            r#"[{"positionId":"pos-1","title":"Rep"}]"#,
        )
        .expect("valid positions json");
        assert_eq!(
            row,
            json!({
                "id": "tpl-1",
                "name": "Sales",
                "version": 3,
                "positions": [{"positionId": "pos-1", "title": "Rep"}],
            })
        );
    }

    #[test]
    fn template_value_rejects_invalid_json() {
        let error = template_value("tpl-1".into(), "Sales".into(), 1, "not json")
            .expect_err("invalid positions json must fail closed");
        assert_eq!(error.code, "ORGANIZATION_PEOPLE_CORE_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn retained_sql_shapes() {
        assert!(LEAVE_DEFAULTS_SQL.contains("d.company_id=$1"));
        assert!(LEAVE_DEFAULTS_SQL.contains("max(x.version)"));
        assert!(LEAVE_DEFAULTS_SQL.contains("::float8 annual_days"));
        assert!(LEAVE_DEFAULTS_SQL.contains("GROUP BY d.level_id"));
        assert!(NODES_SQL.contains("company_id=$1"));
        assert!(NODES_SQL.contains("$2::text IS NULL"));
        assert!(NODES_SQL.contains("$6"));
        assert!(NODES_SQL.contains("ORDER BY status,display_name"));
        assert!(LEVELS_SQL.contains("active=1 AND level_number IS NOT NULL"));
        assert!(LEVELS_SQL.contains("ORDER BY level_number"));
        assert!(TEMPLATES_SQL.contains("ORDER BY name"));
        assert!(POSITIONS_SQL.contains("ORDER BY l.level_number,p.title,p.id"));
    }

    #[test]
    fn node_window_binds_duplicate_actor_windows() {
        assert_eq!(
            node_window_binds(Some("br-1"), Some("dept-1")),
            (
                Some("br-1".to_owned()),
                Some("br-1".to_owned()),
                Some("br-1".to_owned()),
                Some("dept-1".to_owned()),
                Some("dept-1".to_owned()),
            )
        );
        assert_eq!(node_window_binds(None, None), (None, None, None, None, None));
        assert_eq!(
            node_window_binds(Some("br-2"), None),
            (
                Some("br-2".to_owned()),
                Some("br-2".to_owned()),
                Some("br-2".to_owned()),
                None,
                None,
            )
        );
        assert_eq!(
            node_window_binds(None, Some("dept-2")),
            (
                None,
                None,
                None,
                Some("dept-2".to_owned()),
                Some("dept-2".to_owned()),
            )
        );
    }

    #[test]
    fn position_in_window_matches_retained_overview_filter() {
        assert!(position_in_window(Some("br-1"), Some("dept-1"), None, None));
        assert!(position_in_window(Some("br-1"), Some("dept-1"), Some("br-1"), None));
        assert!(!position_in_window(Some("br-2"), Some("dept-1"), Some("br-1"), None));
        assert!(position_in_window(None, None, Some("br-1"), Some("dept-1")));
        assert!(position_in_window(Some("br-1"), None, Some("br-1"), Some("dept-1")));
        assert!(position_in_window(None, Some("dept-1"), Some("br-1"), Some("dept-1")));
        assert!(!position_in_window(Some("br-1"), Some("dept-2"), Some("br-1"), Some("dept-1")));
        assert!(!position_in_window(Some("br-2"), None, Some("br-1"), Some("dept-1")));
    }
}
