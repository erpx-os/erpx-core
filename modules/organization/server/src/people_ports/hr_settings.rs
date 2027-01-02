//! Pg-backed Organization ports for people-payroll HR settings
//! (`native_r3_people_hr_settings`): `leave_defaults`
//! (`defaultCatalog(actor).leave`), `organization`
//! (`organizationOverview` people-core slice) and `directory_options`
//! (`directoryOptions` editor nodes). The first two execute the landed
//! [`super::core_facts`] reads on an acquired holding
//! connection; directory nodes execute the retained
//! `people_directory_nodes` plan (`organization_owner_write`
//! `PEOPLE_DIRECTORY_NODES`, `$n` renumbering of the retained `?`
//! binds `[company, branch, branch, department, department]`) on
//! `organization_nodes`. Persistence failures map to the
//! people-payroll HR-settings unavailable error so the route envelope
//! keeps one 503 code.

use crate::people_ports::core_facts as people_core_facts;
use erpx_people_payroll_server::public::native_r3_people_hr_settings::{
    DirectoryOptionsPort, HrSettingsActor, HrSettingsFuture, LeaveDefaultsPort, OrganizationPort,
    unavailable,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::Row;

/// Retained `people_directory_nodes` statement with `$n` binds:
/// company, then the branch/department scope windows duplicated as in
/// the retained `readDirectoryOptionsNodes` call. Explicit columns
/// replace `SELECT *` only where the retained plan already lists them.
pub const SQL_PEOPLE_DIRECTORY_NODES_PG: &str = "SELECT id,kind,display_name,branch_id FROM organization_nodes WHERE company_id=$1 AND status='active' AND kind IN ('branch','department') AND ($2::text IS NULL OR branch_id=$3) AND ($4::text IS NULL OR kind='branch' OR id=$5) ORDER BY display_name";

async fn acquire(pool: &DatabasePool) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, BusinessError> {
    pool.raw().acquire().await.map_err(|_| unavailable())
}

/// Organization `defaultCatalog(actor).leave` for the `levels` topic.
pub struct PgHrSettingsLeaveDefaults {
    pool: DatabasePool,
}

impl PgHrSettingsLeaveDefaults {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl LeaveDefaultsPort for PgHrSettingsLeaveDefaults {
    fn leave_defaults<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Value> {
        let company = actor.company_id.clone();
        Box::pin(async move {
            let mut connection = acquire(&self.pool).await?;
            people_core_facts::leave_defaults(&mut connection, &company)
                .await
                .map_err(|_| unavailable())
        })
    }
}

/// Organization overview object (`templates`, `nodes`, `positions`,
/// `levels`) for the `templates` / `position` topics and the editor
/// branch. Company-wide window, as landed for people-core; the
/// retained overview's actor-windowed people/change-queue facts stay
/// with their owners (see `people_core_facts` module docs).
pub struct PgHrSettingsOrganization {
    pool: DatabasePool,
}

impl PgHrSettingsOrganization {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl OrganizationPort for PgHrSettingsOrganization {
    fn overview<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Value> {
        let company = actor.company_id.clone();
        let branch = actor.branch_id.clone();
        let department = actor.department_id.clone();
        Box::pin(async move {
            let mut connection = acquire(&self.pool).await?;
            people_core_facts::organization_overview_windowed(
                &mut connection,
                &company,
                branch.as_deref(),
                department.as_deref(),
            )
            .await
            .map_err(|_| unavailable())
        })
    }
}

/// Retained `directoryOptions(actor)` editor nodes: active branch and
/// department nodes inside the actor branch/department windows, in
/// retained `display_name` order, as a bare row array.
pub struct PgHrSettingsDirectoryOptions {
    pool: DatabasePool,
}

impl PgHrSettingsDirectoryOptions {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl DirectoryOptionsPort for PgHrSettingsDirectoryOptions {
    fn options<'a>(&'a self, actor: &'a HrSettingsActor) -> HrSettingsFuture<'a, Value> {
        let company = actor.company_id.clone();
        let branch = actor.branch_id.clone();
        let department = actor.department_id.clone();
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_PEOPLE_DIRECTORY_NODES_PG))
                .bind(&company)
                .bind(branch.as_deref())
                .bind(branch.as_deref())
                .bind(department.as_deref())
                .bind(department.as_deref())
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut nodes = Vec::with_capacity(rows.len());
            for row in &rows {
                nodes.push(json!({
                    "id": row.try_get::<String, _>("id").map_err(|_| unavailable())?,
                    "kind": row.try_get::<String, _>("kind").map_err(|_| unavailable())?,
                    "display_name": row.try_get::<String, _>("display_name").map_err(|_| unavailable())?,
                    "branch_id": row.try_get::<Option<String>, _>("branch_id").map_err(|_| unavailable())?,
                }));
            }
            Ok(Value::Array(nodes))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_nodes_sql_keeps_retained_binds_and_windows() {
        assert!(SQL_PEOPLE_DIRECTORY_NODES_PG.contains("company_id=$1"));
        assert!(SQL_PEOPLE_DIRECTORY_NODES_PG.contains("status='active'"));
        assert!(SQL_PEOPLE_DIRECTORY_NODES_PG.contains("kind IN ('branch','department')"));
        assert!(SQL_PEOPLE_DIRECTORY_NODES_PG.contains("$2::text IS NULL OR branch_id=$3"));
        assert!(SQL_PEOPLE_DIRECTORY_NODES_PG
            .contains("$4::text IS NULL OR kind='branch' OR id=$5"));
        assert!(SQL_PEOPLE_DIRECTORY_NODES_PG.ends_with("ORDER BY display_name"));
        assert!(!SQL_PEOPLE_DIRECTORY_NODES_PG.contains('?'));
    }
}
