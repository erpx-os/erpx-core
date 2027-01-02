//! PostgreSQL loader for the People render snapshot.
//!
//! Holding rows run on the caller's transaction (repeatable-read unit owned
//! by composition); Control account rows run on the caller's Control
//! connection. SQL mirrors the retired `pc_people_access_*` plan statements
//! plus the `people_payroll_rd_iam_subject_facts` and unit-reference reads.
use crate::adapters::permission_catalog::permission_catalog;
use crate::domain::people_snapshot::{
    AccessSnapshotInput, PeopleSnapshotScope, can_manage_relationships, classify_subjects,
    render_access_snapshot,
    render_relationships_snapshot,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::{Column, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

async fn rows(
    connection: &mut PgConnection,
    sql: &'static str,
    company: &str,
) -> Result<Vec<Value>, Error> {
    Ok(sqlx::query(sql)
        .bind(company)
        .fetch_all(&mut *connection)
        .await?
        .iter()
        .map(|row| {
            let mut object = serde_json::Map::new();
            for name in row.columns().iter().map(|c| c.name()) {
                object.insert(name.to_owned(), column(row, name));
            }
            Value::Object(object)
        })
        .collect())
}

fn column(row: &sqlx::postgres::PgRow, name: &str) -> Value {
    let value = row.try_get::<Option<Value>, _>(name);
    if let Ok(Some(value)) = value {
        return value;
    }
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(name) {
        return json!(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return json!(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<bool>, _>(name) {
        return json!(value);
    }
    Value::Null
}

const INTERNAL_SQL: &str = r#"SELECT DISTINCT ON (p.id) p.id AS "personId",p.legal_name AS name,
    COALESCE(NULLIF(p.work_email,''),p.email,'') AS email,
    COALESCE(p.user_id,(SELECT m.user_id FROM iam_members m WHERE m.company_id=p.company_id AND m.person_id=p.id AND m.status='active' ORDER BY m.user_id LIMIT 1)) AS "userId",
    e.department_id AS "departmentId",e.status
    FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id
    WHERE p.company_id=$1 AND p.merged_into_id IS NULL AND p.status!='archived' AND e.worker_type='employee'
      AND e.status IN ('active','onboarding','suspended')
    ORDER BY p.id,e.start_date DESC,e.id"#;

const UNITS_SQL: &str = "SELECT id,display_name AS name,kind,branch_id AS \"branchId\" FROM organization_nodes WHERE company_id=$1 AND status='active' AND kind IN ('branch','department') ORDER BY display_name,id";

struct HoldingRows {
    internal: Vec<Value>,
    units: Vec<Value>,
    organizations: Vec<Value>,
    teams: Vec<Value>,
    external: Vec<Value>,
    roles: Vec<Value>,
    assignments: Vec<Value>,
    authorizing_until: i64,
    members: Vec<Value>,
    internal_subjects: Vec<Value>,
}

async fn load_holding(
    connection: &mut PgConnection,
    scope: &PeopleSnapshotScope,
) -> Result<HoldingRows, Error> {
    let company = scope.company_id.as_str();
    let internal = sqlx::query(INTERNAL_SQL)
        .bind(company)
        .fetch_all(&mut *connection)
        .await?
        .iter()
        .map(|row| {
            json!({
                "personId": column(row, "personId"),
                "name": column(row, "name"),
                "email": column(row, "email"),
                "userId": column(row, "userId"),
                "departmentId": column(row, "departmentId"),
                "status": column(row, "status"),
            })
        })
        .collect();
    let authorizing = sqlx::query_scalar::<_, i64>(
        "SELECT valid_until::bigint FROM assignments WHERE id=$1 AND company_id=$2",
    )
    .bind(&scope.assignment_id)
    .bind(company)
    .fetch_optional(&mut *connection)
    .await?
    .unwrap_or(0);
    let assignments_raw = sqlx::query(
        "SELECT id,user_id AS \"userId\",role AS \"roleId\",scope_kind AS \"scopeKind\",scope_node_id AS \"scopeNodeId\",valid_until::bigint AS \"validUntil\",version::bigint,iam_assignment_active(id,$2) AS active FROM assignments WHERE company_id=$1 AND revoked_at IS NULL ORDER BY user_id,id",
    )
    .bind(company)
    .bind(scope.now)
    .fetch_all(&mut *connection)
    .await?;
    let assignments: Vec<Value> = assignments_raw
        .iter()
        .map(|row| {
            json!({
                "id": column(row, "id"),
                "userId": column(row, "userId"),
                "roleId": column(row, "roleId"),
                "scopeKind": column(row, "scopeKind"),
                "scopeNodeId": column(row, "scopeNodeId"),
                "validUntil": column(row, "validUntil"),
                "version": column(row, "version"),
                "active": column(row, "active"),
            })
        })
        .collect();
    let roles_raw = sqlx::query(
        "SELECT r.id,r.name,r.built_in AS \"builtIn\",r.published_revision::bigint AS revision,v.permissions_json AS permissions,v.grantable_json AS grantable,v.scopes_json AS scopes FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',$1) AND r.status='active' ORDER BY r.name,r.id",
    )
    .bind(company)
    .fetch_all(&mut *connection)
    .await?;
    let roles: Vec<Value> = roles_raw
        .iter()
        .map(|row| {
            json!({
                "id": column(row, "id"),
                "name": column(row, "name"),
                "builtIn": column(row, "builtIn"),
                "revision": column(row, "revision"),
                "permissions": column(row, "permissions"),
                "grantable": column(row, "grantable"),
                "scopes": column(row, "scopes"),
            })
        })
        .collect();
    Ok(HoldingRows {
        units: rows(connection, UNITS_SQL, company).await?,
        organizations: rows(
            connection,
            "SELECT id,name,kind,version::bigint FROM iam_external_organizations WHERE company_id=$1 ORDER BY name,id",
            company,
        )
        .await?,
        teams: rows(
            connection,
            "SELECT id,name,organization_id AS \"organizationId\",department_id AS \"departmentId\",version::bigint FROM iam_external_teams WHERE company_id=$1 ORDER BY name,id",
            company,
        )
        .await?,
        external: rows(
            connection,
            "SELECT id,name,email,kind,user_id AS \"userId\",person_id AS \"personId\",NULL::text AS \"departmentId\",organization_id AS \"organizationId\",team_id AS \"teamId\",sponsor_person_id AS \"sponsorPersonId\",expires_at::bigint AS \"expiresAt\",status,version::bigint FROM iam_access_subjects WHERE company_id=$1 AND kind='external' ORDER BY name,id",
            company,
        )
        .await?,
        internal,
        roles,
        assignments,
        authorizing_until: authorizing,
        members: rows(
            connection,
            "SELECT user_id,person_id,login_policy FROM iam_members WHERE company_id=$1",
            company,
        )
        .await?,
        internal_subjects: rows(
            connection,
            "SELECT id,status,user_id,name,email,person_id,version::bigint FROM iam_access_subjects WHERE company_id=$1 AND kind='internal'",
            company,
        )
        .await?,
    })
}

/// Control account names for ids absent from the Holding subjects.
pub async fn load_control_accounts(
    connection: &mut PgConnection,
    user_ids: &[String],
) -> Result<Vec<Value>, Error> {
    if user_ids.is_empty() {
        return Ok(Vec::new());
    }
    let payload = serde_json::to_string(user_ids).unwrap_or_else(|_| "[]".into());
    Ok(sqlx::query(
        "SELECT id,name,email FROM \"user\" WHERE id IN (SELECT jsonb_array_elements_text($1::jsonb)) ORDER BY name,id",
    )
    .bind(payload)
    .fetch_all(&mut *connection)
    .await?
    .iter()
    .map(|row| json!({"id": column(row, "id"), "name": column(row, "name"), "email": column(row, "email")}))
    .collect())
}

fn assemble_access_snapshot(
    scope: &PeopleSnapshotScope,
    catalog: &crate::domain::permission_catalog::PermissionCatalog,
    rows: HoldingRows,
    subjects: Vec<Value>,
    accounts: &[Value],
) -> Value {
    render_access_snapshot(AccessSnapshotInput {
        scope,
        catalog,
        subjects,
        employees: &rows.internal,
        members: &rows.members,
        control_accounts: accounts,
        organizations: rows.organizations,
        teams: rows.teams,
        units: rows.units,
        roles: &rows.roles,
        assignments: rows.assignments,
        authorizing_until: rows.authorizing_until,
    })
}

/// Full access render snapshot (Holding unit + Control accounts).
pub async fn load_access_snapshot(
    connection: &mut PgConnection,
    control: &mut PgConnection,
    scope: &PeopleSnapshotScope,
) -> Result<Value, Error> {
    let catalog = permission_catalog()?;
    let rows = load_holding(connection, scope).await?;
    let (subjects, missing) = classify_subjects(
        scope,
        &rows.internal,
        &rows.external,
        &rows.members,
        &rows.internal_subjects,
        &rows.assignments,
    );
    let accounts = load_control_accounts(control, &missing).await?;
    Ok(assemble_access_snapshot(
        scope, catalog, rows, subjects, &accounts,
    ))
}

/// Relationships-only render snapshot from Holding rows alone. Subject ids
/// absent from the Holding subjects are not enriched with Control account
/// names; callers holding a Control connection should prefer
/// `load_relationships_snapshot`.
pub async fn load_relationships_snapshot_holding(
    connection: &mut PgConnection,
    scope: &PeopleSnapshotScope,
) -> Result<Value, Error> {
    let catalog = permission_catalog()?;
    let manage = can_manage_relationships(scope, catalog);
    let rows = load_holding(connection, scope).await?;
    let (subjects, _missing) = classify_subjects(
        scope,
        &rows.internal,
        &rows.external,
        &rows.members,
        &rows.internal_subjects,
        &rows.assignments,
    );
    let access = assemble_access_snapshot(scope, catalog, rows, subjects, &[]);
    Ok(render_relationships_snapshot(&access, manage))
}

/// Relationships-only render snapshot; drops grants, roles and permissions.
pub async fn load_relationships_snapshot(
    connection: &mut PgConnection,
    control: &mut PgConnection,
    scope: &PeopleSnapshotScope,
) -> Result<Value, Error> {
    let catalog = permission_catalog()?;
    let manage = can_manage_relationships(scope, catalog);
    let access = load_access_snapshot(connection, control, scope).await?;
    Ok(render_relationships_snapshot(&access, manage))
}
