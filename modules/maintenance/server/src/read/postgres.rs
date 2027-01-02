//! PostgreSQL read adapter for the native Maintenance workspace.
//!
//! The caller owns the retained serializable Holding transaction and the
//! selected `AuthorizedWorkContext`. Work/event/plan tables are Maintenance
//! owned; physical Asset, people and node options are read through the public
//! Assets owner adapter. No command, purchase or independent transaction is
//! created here.
use crate::read::application::{
    MaintenanceDowntimeQuery, MaintenanceReadFuture, MaintenanceReadRepository,
    MaintenanceWorkFilter, MaintenanceWorkPage, encode_work_cursor,
};
use crate::read::domain::{
    MaintenanceAssetOption, MaintenanceDowntimeEvidenceRow, MaintenanceNodeOption,
    MaintenanceOccurrenceRow, MaintenancePersonOption, MaintenancePlanEventRow, MaintenancePlanRow,
    MaintenanceReadActor, MaintenanceWorkEventRow, MaintenanceWorkRow,
};
use erpx_assets_server::public::asset_register::{
    AssetActor, AssetRepository, PgAssetRegister,
};
use erpx_identity_access_server::public::{
    effective_authority::AuthorizedWorkContext,
    operational_worker::{
        OperationalWorkerPermission, RawOperationalWorkerRequest, inspect_operational_worker_raw,
    },
};
use erpx_inventory_server::public::native_service_spares::{
    PgServiceSparesStockPort, ServiceSparesActor, read_service_spares_pg,
};
use erpx_platform_runtime_server::public::http_support::Value;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::collections::HashMap;

type Error = PgTransactionError<BusinessError>;

const WORK_LIMIT: i64 = 2_000;
const PLAN_LIMIT: i64 = 300;
const HISTORY_LIMIT: i64 = 500;
const OCCURRENCES_SQL: &str = "SELECT o.id,o.plan_id,o.plan_version,o.work_order_id,o.due_local,o.due_at,\
 o.source_asset_version,o.generated_by,o.generated_at,o.definition_json,w.status,w.version work_version \
 FROM maintenance_preventive_occurrences o \
 JOIN maintenance_preventive_plans p ON p.id=o.plan_id AND p.company_id=$2 \
 JOIN maintenance_work_orders w ON w.id=o.work_order_id AND w.company_id=p.company_id \
 WHERE o.plan_id=$1 ORDER BY o.due_at DESC LIMIT $3";
const CONSUMPTIONS_WORK_SCOPE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM maintenance_work_orders WHERE id=$1 AND company_id=$2 AND ($3::text IS NULL OR branch_id=$3) AND ($4::text IS NULL OR department_id=$4))";
const HISTORY_SQL: &str = "SELECT e.id,e.work_order_id,e.version,e.action,e.actor_id,e.reason,e.status,\
 e.owner_id,e.scheduled_at,e.downtime_started_at,e.downtime_ended_at,e.created_at \
 FROM maintenance_work_events e JOIN maintenance_work_orders w \
 ON w.id=e.work_order_id AND w.company_id=$2 AND ($3::text IS NULL OR w.branch_id=$3) \
 AND ($4::text IS NULL OR w.department_id=$4) \
 WHERE e.work_order_id=$1 ORDER BY e.version LIMIT $5";
const PLAN_HISTORY_SQL: &str = "SELECT e.id,e.plan_id,e.version,e.action,e.actor_id,e.reason,e.created_at \
 FROM maintenance_preventive_events e JOIN maintenance_preventive_plans p \
 ON p.id=e.plan_id AND p.company_id=$2 AND ($3::text IS NULL OR p.branch_id=$3) \
 AND ($4::text IS NULL OR p.department_id=$4) \
 WHERE e.plan_id=$1 ORDER BY e.version LIMIT $5";
const WORK_DETAIL_SQL: &str = "SELECT w.id,w.company_id,w.branch_id,w.department_id,w.asset_id,w.title,w.priority,\
                 w.status,w.owner_id,w.scheduled_at,w.downtime_started_at,w.downtime_ended_at,\
                 w.blocked_reason,w.completion_evidence,w.resulting_condition,w.version,w.created_by,\
                 w.created_at,w.updated_at,a.code asset_code,a.name asset_name \
                 FROM maintenance_work_orders w \
                 LEFT JOIN operational_assets a ON a.id=w.asset_id AND a.company_id=w.company_id \
                 WHERE w.id=$1 AND w.company_id=$2 \
                 AND ($3::text IS NULL OR w.branch_id=$3) AND ($4::text IS NULL OR w.department_id=$4)";
const DOWNTIME_SQL: &str = "SELECT w.id,w.version::text version,w.status,w.title,a.code asset_code,a.name asset_name,\
                 w.downtime_started_at::text downtime_started_at,w.downtime_ended_at::text downtime_ended_at \
                 FROM maintenance_work_orders w \
                 JOIN operational_assets a ON a.id=w.asset_id AND a.company_id=w.company_id \
                 WHERE w.company_id=$1 AND ($2::text IS NULL OR w.branch_id=$2) \
                 AND ($3::text IS NULL OR w.department_id=$3) \
                 AND w.status IN ('completed','cancelled') \
                 AND w.downtime_started_at IS NOT NULL AND w.downtime_ended_at IS NOT NULL \
                 AND w.downtime_ended_at > w.downtime_started_at \
                 AND w.downtime_started_at < $4 AND w.downtime_ended_at > $5 \
                 AND ($6::text IS NULL OR position(lower($6::text) in lower(concat_ws(' ',w.title,a.code,a.name)))>0) \
                 AND ($7::bigint IS NULL OR (w.downtime_ended_at,w.id COLLATE \"C\")<($7::bigint,$8::text COLLATE \"C\")) \
                 AND ($9::text IS NULL OR w.id=$9::text) \
                 ORDER BY w.downtime_ended_at DESC,w.id COLLATE \"C\" DESC LIMIT $10";

fn read_limit(code: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        code,
        "This Maintenance read exceeds the bounded workspace size. Narrow the current scope.",
    )
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MAINTENANCE_READ_UNAVAILABLE",
        "The native Maintenance read source is unavailable.",
    )
}
fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Review the current workspace and role.",
    )
}
async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("MAINTENANCE_READ_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("MAINTENANCE_READ_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

pub struct PgMaintenanceRead<'a> {
    connection: &'a mut PgConnection,
    current: &'a AuthorizedWorkContext,
    now: TimestampMillis,
    eligibility: HashMap<(String, String, String, Option<String>), bool>,
}
impl<'a> PgMaintenanceRead<'a> {
    pub fn new(
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> Self {
        Self {
            connection,
            current,
            now,
            eligibility: HashMap::new(),
        }
    }

    fn scope(&self) -> (String, Option<String>, Option<String>) {
        let workspace = self.current.selection().workspace();
        (
            workspace.company_id.as_str().to_owned(),
            workspace.branch_id.as_ref().map(RecordId::as_str).map(str::to_owned),
            workspace.department_id.as_ref().map(RecordId::as_str).map(str::to_owned),
        )
    }

    fn asset_actor(&self) -> AssetActor {
        let workspace = self.current.selection().workspace();
        AssetActor {
            user_id: self.current.user_id().clone(),
            company_id: workspace.company_id.clone(),
            branch_id: workspace.branch_id.clone(),
            department_id: workspace.department_id.clone(),
            permissions: self.current.command_iam_metadata().permissions.clone(),
            modules: self.current.modules().to_vec(),
        }
    }

    fn work_row(&self, row: &sqlx::postgres::PgRow) -> Result<MaintenanceWorkRow, Error> {
        Ok(MaintenanceWorkRow {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            asset_id: row.try_get("asset_id")?,
            title: row.try_get("title")?,
            priority: row.try_get("priority")?,
            status: row.try_get("status")?,
            owner_id: row.try_get("owner_id")?,
            scheduled_at: row.try_get("scheduled_at")?,
            downtime_started_at: row.try_get("downtime_started_at")?,
            downtime_ended_at: row.try_get("downtime_ended_at")?,
            blocked_reason: row.try_get("blocked_reason")?,
            completion_evidence: row.try_get("completion_evidence")?,
            resulting_condition: row.try_get("resulting_condition")?,
            version: row.try_get("version")?,
            created_by: row.try_get("created_by")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            asset_code: row
                .try_get::<Option<String>, _>("asset_code")?
                .unwrap_or_default(),
            asset_name: row
                .try_get::<Option<String>, _>("asset_name")?
                .unwrap_or_default(),
            owner_name: None,
            owner_eligible: 0,
            can_review: 0,
        })
    }

    fn plan_row(&self, row: &sqlx::postgres::PgRow) -> Result<MaintenancePlanRow, Error> {
        Ok(MaintenancePlanRow {
            id: row.try_get("id")?,
            company_id: row.try_get("company_id")?,
            branch_id: row.try_get("branch_id")?,
            department_id: row.try_get("department_id")?,
            asset_id: row.try_get("asset_id")?,
            title: row.try_get("title")?,
            priority: row.try_get("priority")?,
            owner_id: row.try_get("owner_id")?,
            interval_days: row.try_get("interval_days")?,
            time_zone: row.try_get("time_zone")?,
            first_due_local: row.try_get("first_due_local")?,
            next_due_local: row.try_get("next_due_local")?,
            next_due_at: row.try_get("next_due_at")?,
            lead_days: row.try_get("lead_days")?,
            status: row.try_get("status")?,
            version: row.try_get("version")?,
            created_by: row.try_get("created_by")?,
            edited_by: row.try_get("edited_by")?,
            approved_by: row.try_get("approved_by")?,
            approved_at: row.try_get("approved_at")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            asset_code: row
                .try_get::<Option<String>, _>("asset_code")?
                .unwrap_or_default(),
            asset_name: row
                .try_get::<Option<String>, _>("asset_name")?
                .unwrap_or_default(),
            owner_name: None,
            owner_eligible: 0,
        })
    }
}

impl MaintenanceReadRepository for PgMaintenanceRead<'_> {
    type Error = Error;

    fn works(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenanceWorkRow>, Error> {
        Box::pin(async move {
            let (company, branch, department) = self.scope();
            let rows = sqlx::query(
                "SELECT w.id,w.company_id,w.branch_id,w.department_id,w.asset_id,w.title,w.priority,\
                 w.status,w.owner_id,w.scheduled_at,w.downtime_started_at,w.downtime_ended_at,\
                 w.blocked_reason,w.completion_evidence,w.resulting_condition,w.version,w.created_by,\
                 w.created_at,w.updated_at,a.code asset_code,a.name asset_name \
                 FROM maintenance_work_orders w \
                 LEFT JOIN operational_assets a ON a.id=w.asset_id AND a.company_id=w.company_id \
                 WHERE w.company_id=$1 \
                 AND ($2::text IS NULL OR w.branch_id=$2) AND ($3::text IS NULL OR w.department_id=$3) \
                 ORDER BY w.updated_at DESC,w.id LIMIT $4",
            )
            .bind(&company)
            .bind(&branch)
            .bind(&department)
            .bind(WORK_LIMIT + 1)
            .fetch_all(&mut *self.connection)
            .await?;
            if i64::try_from(rows.len()).unwrap_or(i64::MAX) > WORK_LIMIT {
                return Err(read_limit("MAINTENANCE_READ_LIMIT").into());
            }
            rows.iter().map(|row| self.work_row(row)).collect()
        })
    }

    fn works_filtered<'a>(
        &'a mut self,
        filter: &'a MaintenanceWorkFilter,
    ) -> MaintenanceReadFuture<'a, MaintenanceWorkPage, Self::Error> {
        Box::pin(async move {
            let (company, branch, department) = self.scope();
            if !filter.paged {
                let rows = sqlx::query(
                    "SELECT w.id,w.company_id,w.branch_id,w.department_id,w.asset_id,w.title,w.priority,\
                     w.status,w.owner_id,w.scheduled_at,w.downtime_started_at,w.downtime_ended_at,\
                     w.blocked_reason,w.completion_evidence,w.resulting_condition,w.version,w.created_by,\
                     w.created_at,w.updated_at,a.code asset_code,a.name asset_name \
                     FROM maintenance_work_orders w \
                     LEFT JOIN operational_assets a ON a.id=w.asset_id AND a.company_id=w.company_id \
                     WHERE w.company_id=$1 \
                     AND ($2::text IS NULL OR w.branch_id=$2) AND ($3::text IS NULL OR w.department_id=$3) \
                     ORDER BY w.updated_at DESC,w.id LIMIT $4",
                )
                .bind(&company)
                .bind(&branch)
                .bind(&department)
                .bind(WORK_LIMIT + 1)
                .fetch_all(&mut *self.connection)
                .await?;
                if i64::try_from(rows.len()).unwrap_or(i64::MAX) > WORK_LIMIT {
                    return Err(read_limit("MAINTENANCE_READ_LIMIT").into());
                }
                return Ok(MaintenanceWorkPage {
                    items: rows.iter().map(|row| self.work_row(row)).collect::<Result<Vec<_>, _>>()?,
                    next_cursor: None,
                    has_more: false,
                });
            }
            let (cursor_at, cursor_id): (Option<i64>, Option<String>) = match filter.cursor_point() {
                Some((at, id)) => (Some(at), Some(id)),
                None => (None, None),
            };
            let rows = sqlx::query(
                "SELECT w.id,w.company_id,w.branch_id,w.department_id,w.asset_id,w.title,w.priority,\
                 w.status,w.owner_id,w.scheduled_at,w.downtime_started_at,w.downtime_ended_at,\
                 w.blocked_reason,w.completion_evidence,w.resulting_condition,w.version,w.created_by,\
                 w.created_at,w.updated_at,a.code asset_code,a.name asset_name \
                 FROM maintenance_work_orders w \
                 LEFT JOIN operational_assets a ON a.id=w.asset_id AND a.company_id=w.company_id \
                 WHERE w.company_id=$1 \
                 AND ($2::text IS NULL OR w.branch_id=$2) AND ($3::text IS NULL OR w.department_id=$3) \
                 AND ($5::bigint IS NULL OR w.updated_at<$5 OR (w.updated_at=$5 AND w.id>$6)) \
                 ORDER BY w.updated_at DESC,w.id LIMIT $4",
            )
            .bind(&company)
            .bind(&branch)
            .bind(&department)
            .bind(WORK_LIMIT + 1)
            .bind(cursor_at)
            .bind(cursor_id)
            .fetch_all(&mut *self.connection)
            .await?;
            let has_more = i64::try_from(rows.len()).unwrap_or(i64::MAX) > WORK_LIMIT;
            let mut items = rows
                .iter()
                .map(|row| self.work_row(row))
                .collect::<Result<Vec<_>, _>>()?;
            let next_cursor = if has_more {
                items.truncate(WORK_LIMIT as usize);
                match items.last() {
                    Some(row) => {
                        let cursor = encode_work_cursor(row.updated_at, &row.id);
                        if cursor.chars().count() > 200 {
                            return Err(read_limit("MAINTENANCE_READ_LIMIT").into());
                        }
                        Some(cursor)
                    }
                    None => None,
                }
            } else {
                None
            };
            Ok(MaintenanceWorkPage {
                items,
                next_cursor,
                has_more,
            })
        })
    }

    fn occupied_asset_ids(
        &mut self,
    ) -> MaintenanceReadFuture<'_, Vec<String>, Self::Error> {
        Box::pin(async move {
            let (company, branch, department) = self.scope();
            let rows: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT w.asset_id FROM maintenance_work_orders w \
                 WHERE w.company_id=$1 \
                 AND ($2::text IS NULL OR w.branch_id=$2) AND ($3::text IS NULL OR w.department_id=$3) \
                 AND w.status NOT IN ('completed','cancelled')",
            )
            .bind(&company)
            .bind(&branch)
            .bind(&department)
            .fetch_all(&mut *self.connection)
            .await?;
            Ok(rows)
        })
    }

    fn work<'a>(
        &'a mut self,
        id: &'a str,
    ) -> MaintenanceReadFuture<'a, Option<MaintenanceWorkRow>, Error> {
        Box::pin(async move {
            let (company, branch, department) = self.scope();
            let row = sqlx::query(
                WORK_DETAIL_SQL,
            )
            .bind(id)
            .bind(&company)
            .bind(&branch)
            .bind(&department)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref().map(|row| self.work_row(row)).transpose()
        })
    }

    fn history<'a>(
        &'a mut self,
        id: &'a str,
    ) -> MaintenanceReadFuture<'a, Vec<MaintenanceWorkEventRow>, Error> {
        Box::pin(async move {
            let (company, branch, department) = self.scope();
            let rows = sqlx::query(HISTORY_SQL)
            .bind(id)
            .bind(&company)
            .bind(&branch)
            .bind(&department)
            .bind(HISTORY_LIMIT + 1)
            .fetch_all(&mut *self.connection)
            .await?;
            if i64::try_from(rows.len()).unwrap_or(i64::MAX) > HISTORY_LIMIT {
                return Err(read_limit("MAINTENANCE_HISTORY_LIMIT").into());
            }
            rows.iter()
                .map(|row| {
                    Ok(MaintenanceWorkEventRow {
                        id: row.try_get("id")?,
                        work_order_id: row.try_get("work_order_id")?,
                        version: row.try_get("version")?,
                        action: row.try_get("action")?,
                        actor_id: row.try_get("actor_id")?,
                        reason: row.try_get("reason")?,
                        status: row.try_get("status")?,
                        owner_id: row.try_get("owner_id")?,
                        scheduled_at: row.try_get("scheduled_at")?,
                        downtime_started_at: row.try_get("downtime_started_at")?,
                        downtime_ended_at: row.try_get("downtime_ended_at")?,
                        created_at: row.try_get("created_at")?,
                    })
                })
                .collect()
        })
    }

    fn plans(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenancePlanRow>, Error> {
        Box::pin(async move {
            let (company, branch, department) = self.scope();
            let rows = sqlx::query(
                "SELECT p.id,p.company_id,p.branch_id,p.department_id,p.asset_id,p.title,p.priority,\
                 p.owner_id,p.interval_days,p.time_zone,p.first_due_local,p.next_due_local,p.next_due_at,\
                 p.lead_days,p.status,p.version,p.created_by,p.edited_by,p.approved_by,p.approved_at,\
                 p.created_at,p.updated_at,a.code asset_code,a.name asset_name \
                 FROM maintenance_preventive_plans p \
                 LEFT JOIN operational_assets a ON a.id=p.asset_id AND a.company_id=p.company_id \
                 WHERE p.company_id=$1 \
                 AND ($2::text IS NULL OR p.branch_id=$2) AND ($3::text IS NULL OR p.department_id=$3) \
                 ORDER BY p.next_due_at,p.id LIMIT $4",
            )
            .bind(&company)
            .bind(&branch)
            .bind(&department)
            .bind(PLAN_LIMIT + 1)
            .fetch_all(&mut *self.connection)
            .await?;
            if i64::try_from(rows.len()).unwrap_or(i64::MAX) > PLAN_LIMIT {
                return Err(read_limit("MAINTENANCE_PLAN_LIMIT").into());
            }
            rows.iter().map(|row| self.plan_row(row)).collect()
        })
    }

    fn plan<'a>(
        &'a mut self,
        id: &'a str,
    ) -> MaintenanceReadFuture<'a, Option<MaintenancePlanRow>, Error> {
        Box::pin(async move {
            let (company, branch, department) = self.scope();
            let row = sqlx::query(
                "SELECT p.id,p.company_id,p.branch_id,p.department_id,p.asset_id,p.title,p.priority,\
                 p.owner_id,p.interval_days,p.time_zone,p.first_due_local,p.next_due_local,p.next_due_at,\
                 p.lead_days,p.status,p.version,p.created_by,p.edited_by,p.approved_by,p.approved_at,\
                 p.created_at,p.updated_at,a.code asset_code,a.name asset_name \
                 FROM maintenance_preventive_plans p \
                 LEFT JOIN operational_assets a ON a.id=p.asset_id AND a.company_id=p.company_id \
                 WHERE p.id=$1 AND p.company_id=$2 \
                 AND ($3::text IS NULL OR p.branch_id=$3) AND ($4::text IS NULL OR p.department_id=$4)",
            )
            .bind(id)
            .bind(&company)
            .bind(&branch)
            .bind(&department)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.as_ref().map(|row| self.plan_row(row)).transpose()
        })
    }

    fn plan_history<'a>(
        &'a mut self,
        id: &'a str,
    ) -> MaintenanceReadFuture<'a, Vec<MaintenancePlanEventRow>, Error> {
        Box::pin(async move {
            let (company, branch, department) = self.scope();
            let rows = sqlx::query(PLAN_HISTORY_SQL)
            .bind(id)
            .bind(&company)
            .bind(&branch)
            .bind(&department)
            .bind(HISTORY_LIMIT + 1)
            .fetch_all(&mut *self.connection)
            .await?;
            if i64::try_from(rows.len()).unwrap_or(i64::MAX) > HISTORY_LIMIT {
                return Err(read_limit("MAINTENANCE_PLAN_HISTORY_LIMIT").into());
            }
            rows.iter()
                .map(|row| {
                    Ok(MaintenancePlanEventRow {
                        id: row.try_get("id")?,
                        plan_id: row.try_get("plan_id")?,
                        version: row.try_get("version")?,
                        action: row.try_get("action")?,
                        actor_id: row.try_get("actor_id")?,
                        reason: row.try_get("reason")?,
                        created_at: row.try_get("created_at")?,
                    })
                })
                .collect()
        })
    }

    fn occurrences<'a>(
        &'a mut self,
        id: &'a str,
    ) -> MaintenanceReadFuture<'a, Vec<MaintenanceOccurrenceRow>, Error> {
        Box::pin(async move {
            let rows = sqlx::query(OCCURRENCES_SQL)
            .bind(id)
            .bind(self.scope().0)
            .bind(HISTORY_LIMIT + 1)
            .fetch_all(&mut *self.connection)
            .await?;
            if i64::try_from(rows.len()).unwrap_or(i64::MAX) > HISTORY_LIMIT {
                return Err(read_limit("MAINTENANCE_OCCURRENCE_LIMIT").into());
            }
            rows.iter()
                .map(|row| {
                    Ok(MaintenanceOccurrenceRow {
                        id: row.try_get("id")?,
                        plan_id: row.try_get("plan_id")?,
                        plan_version: row.try_get("plan_version")?,
                        work_order_id: row.try_get("work_order_id")?,
                        due_local: row.try_get("due_local")?,
                        due_at: row.try_get("due_at")?,
                        source_asset_version: row.try_get("source_asset_version")?,
                        generated_by: row.try_get("generated_by")?,
                        generated_at: row.try_get("generated_at")?,
                        status: row.try_get("status")?,
                        work_version: row.try_get("work_version")?,
                        definition_json: row
                            .try_get::<Value, _>("definition_json")?
                            .to_string(),
                    })
                })
                .collect()
        })
    }

    fn assets(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenanceAssetOption>, Error> {
        Box::pin(async move {
            let actor = self.asset_actor();
            let mut register = PgAssetRegister::new(self.connection, actor);
            let workspace = register.workspace(false).await?;
            Ok(workspace
                .items
                .into_iter()
                .filter(|asset| {
                    matches!(
                        asset.lifecycle_status.as_str(),
                        "registered" | "in_service" | "maintenance"
                    )
                })
                .map(|asset| MaintenanceAssetOption {
                    id: asset.id,
                    code: asset.code,
                    name: asset.name,
                    version: asset.version,
                    condition: asset.condition,
                    lifecycle_status: asset.lifecycle_status,
                })
                .collect())
        })
    }

    fn people(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenancePersonOption>, Error> {
        Box::pin(async move {
            let actor = self.asset_actor();
            let mut register = PgAssetRegister::new(self.connection, actor);
            let workspace = register.workspace(false).await?;
            Ok(workspace
                .people
                .into_iter()
                .map(|person| MaintenancePersonOption {
                    id: person.id,
                    name: person.name,
                })
                .collect())
        })
    }

    fn nodes(&mut self) -> MaintenanceReadFuture<'_, Vec<MaintenanceNodeOption>, Error> {
        Box::pin(async move {
            let actor = self.asset_actor();
            let mut register = PgAssetRegister::new(self.connection, actor);
            let workspace = register.workspace(false).await?;
            Ok(workspace
                .nodes
                .into_iter()
                .map(|node| MaintenanceNodeOption {
                    id: node.id,
                    kind: node.kind,
                    display_name: node.display_name,
                    branch_id: node.branch_id,
                })
                .collect())
        })
    }

    fn eligible<'a>(
        &'a mut self,
        user_id: &'a str,
        permission: &'a str,
        branch_id: &'a str,
        department_id: Option<&'a str>,
    ) -> MaintenanceReadFuture<'a, bool, Error> {
        Box::pin(async move {
            let key = (
                user_id.to_owned(),
                permission.to_owned(),
                branch_id.to_owned(),
                department_id.map(str::to_owned),
            );
            if let Some(value) = self.eligibility.get(&key) {
                return Ok(*value);
            }
            let permission = match permission {
                "records.write" => OperationalWorkerPermission::Write,
                "records.review" => OperationalWorkerPermission::Review,
                _ => return Err(unavailable().into()),
            };
            let branch = RecordId::new(branch_id).map_err(|_| unavailable())?;
            let department = department_id
                .map(RecordId::new)
                .transpose()
                .map_err(|_| unavailable())?;
            let company = self.current.selection().workspace().company_id.clone();
            let worker = inspect_operational_worker_raw(
                &mut *self.connection,
                RawOperationalWorkerRequest {
                    company_id: company,
                    user_id: user_id.to_owned(),
                    branch_id: branch,
                    department_id: department,
                    permission,
                },
                self.now,
            )
            .await?;
            let value = worker.is_eligible();
            self.eligibility.insert(key, value);
            Ok(value)
        })
    }

    fn downtime(
        &mut self,
        query: &MaintenanceDowntimeQuery,
    ) -> MaintenanceReadFuture<'_, Vec<MaintenanceDowntimeEvidenceRow>, Error> {
        let from = query.from;
        let to = query.to;
        let text = (!query.query.is_empty()).then(|| query.query.clone());
        let record_id = query.record_id.clone();
        let cursor = query.cursor.clone();
        let limit = if record_id.is_some() {
            1
        } else {
            i64::from(query.limit).saturating_add(1).clamp(1, 51)
        };
        Box::pin(async move {
            let (company, branch, department) = self.scope();
            let rows = sqlx::query(
                DOWNTIME_SQL,
            )
            .bind(&company)
            .bind(&branch)
            .bind(&department)
            .bind(to)
            .bind(from)
            .bind(text.as_deref())
            .bind(cursor.as_ref().map(|cursor| cursor.ended_at))
            .bind(cursor.as_ref().map(|cursor| cursor.id.as_str()))
            .bind(record_id.as_deref())
            .bind(limit)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.iter().map(downtime_row).collect()
        })
    }

    fn consumptions<'a>(
        &'a mut self,
        id: &'a str,
    ) -> MaintenanceReadFuture<'a, Vec<Value>, Error> {
        Box::pin(async move {
            let (company, branch, department) = self.scope();
            let work_id = id.to_owned();
            let scoped: bool = sqlx::query_scalar(CONSUMPTIONS_WORK_SCOPE_SQL)
                .bind(work_id.clone())
                .bind(&company)
                .bind(&branch)
                .bind(&department)
                .fetch_one(&mut *self.connection)
                .await?;
            if !scoped {
                return Ok(Vec::new());
            }
            let statement = crate::command_plan::native_read_sql::plan_statement(
                crate::command_plan::native_read_sql::MAINTENANCE_RD_WORK_CONSUMPTIONS,
            )
            .ok_or_else(|| Error::from(unavailable()))?;
            let numbered = statement.sql.replace('?', "$1");
            let sql = format!(
                "SELECT COALESCE(jsonb_agg(to_jsonb(__consumption) ORDER BY __consumption.created_at,__consumption.id),'[]'::jsonb)::text FROM ({numbered}) __consumption"
            );
            let text: String = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
                .bind(work_id)
                .fetch_one(&mut *self.connection)
                .await?;
            serde_json::from_str(&text).map_err(|_| Error::from(unavailable()))
        })
    }

    fn spares<'a>(
        &'a mut self,
        branch_id: &'a str,
    ) -> MaintenanceReadFuture<'a, Value, Error> {
        let branch_id = branch_id.to_owned();
        Box::pin(async move {
            let actor = ServiceSparesActor {
                company_id: self.scope().0,
            };
            let port = PgServiceSparesStockPort::new();
            let data = read_service_spares_pg(
                &mut *self.connection,
                &actor,
                &branch_id,
                &port,
            )
            .await?;
            Ok(data.into_value())
        })
    }
}

/// Open the actual owner read on the caller's already-retained serializable
/// transaction. No transaction is begun or committed here.
pub async fn read_maintenance_workspace(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
) -> Result<crate::read::domain::MaintenanceWorkspace, Error> {
    serializable(c).await?;
    if now.get() >= current.expires_at() {
        return Err(changed().into());
    }
    let mut repository = PgMaintenanceRead::new(&mut *c, current, now);
    crate::read::application::maintenance_workspace(
        &crate::read::domain::MaintenanceReadActor {
            user_id: current.user_id().clone(),
            company_id: current.selection().workspace().company_id.clone(),
            branch_id: current.selection().workspace().branch_id.clone(),
            department_id: current.selection().workspace().department_id.clone(),
            permissions: current.command_iam_metadata().permissions.clone(),
            modules: current.modules().to_vec(),
            expires_at: current.expires_at(),
        },
        &mut repository,
        now,
    )
    .await
}

pub async fn read_maintenance_workspace_page(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
    cursor: Option<&str>,
) -> Result<crate::read::domain::MaintenanceWorkspace, Error> {
    serializable(c).await?;
    if now.get() >= current.expires_at() {
        return Err(changed().into());
    }
    let filter = MaintenanceWorkFilter::default().with_cursor(cursor)?;
    let mut repository = PgMaintenanceRead::new(&mut *c, current, now);
    crate::read::application::maintenance_workspace_filtered(
        &crate::read::domain::MaintenanceReadActor {
            user_id: current.user_id().clone(),
            company_id: current.selection().workspace().company_id.clone(),
            branch_id: current.selection().workspace().branch_id.clone(),
            department_id: current.selection().workspace().department_id.clone(),
            permissions: current.command_iam_metadata().permissions.clone(),
            modules: current.modules().to_vec(),
            expires_at: current.expires_at(),
        },
        &mut repository,
        &filter,
        now,
    )
    .await
}

pub async fn read_maintenance_detail(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    id: &str,
    now: TimestampMillis,
) -> Result<crate::read::domain::MaintenanceDetail, Error> {
    serializable(c).await?;
    if now.get() >= current.expires_at() {
        return Err(changed().into());
    }
    let mut repository = PgMaintenanceRead::new(&mut *c, current, now);
    crate::read::application::maintenance_detail(
        &crate::read::domain::MaintenanceReadActor {
            user_id: current.user_id().clone(),
            company_id: current.selection().workspace().company_id.clone(),
            branch_id: current.selection().workspace().branch_id.clone(),
            department_id: current.selection().workspace().department_id.clone(),
            permissions: current.command_iam_metadata().permissions.clone(),
            modules: current.modules().to_vec(),
            expires_at: current.expires_at(),
        },
        &mut repository,
        id,
        now,
    )
    .await
}

pub async fn read_maintenance_plans(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
) -> Result<Vec<crate::read::domain::MaintenancePlanRow>, Error> {
    serializable(c).await?;
    if now.get() >= current.expires_at() {
        return Err(changed().into());
    }
    let mut repository = PgMaintenanceRead::new(&mut *c, current, now);
    crate::read::application::maintenance_plans(
        &crate::read::domain::MaintenanceReadActor {
            user_id: current.user_id().clone(),
            company_id: current.selection().workspace().company_id.clone(),
            branch_id: current.selection().workspace().branch_id.clone(),
            department_id: current.selection().workspace().department_id.clone(),
            permissions: current.command_iam_metadata().permissions.clone(),
            modules: current.modules().to_vec(),
            expires_at: current.expires_at(),
        },
        &mut repository,
        now,
    )
    .await
}

pub async fn read_maintenance_plan_detail(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    id: &str,
    now: TimestampMillis,
) -> Result<crate::read::domain::MaintenancePlanDetail, Error> {
    serializable(c).await?;
    if now.get() >= current.expires_at() {
        return Err(changed().into());
    }
    let mut repository = PgMaintenanceRead::new(&mut *c, current, now);
    crate::read::application::maintenance_plan_detail(
        &crate::read::domain::MaintenanceReadActor {
            user_id: current.user_id().clone(),
            company_id: current.selection().workspace().company_id.clone(),
            branch_id: current.selection().workspace().branch_id.clone(),
            department_id: current.selection().workspace().department_id.clone(),
            permissions: current.command_iam_metadata().permissions.clone(),
            modules: current.modules().to_vec(),
            expires_at: current.expires_at(),
        },
        &mut repository,
        id,
        now,
    )
    .await
}

/// Exact scope check for a configured HTTP target. It is data only.
pub fn require_read_scope(
    current: &AuthorizedWorkContext,
    company: &CompanyId,
) -> Result<(), BusinessError> {
    if &current.selection().workspace().company_id != company {
        return Err(changed());
    }
    Ok(())
}

fn downtime_row(
    row: &sqlx::postgres::PgRow,
) -> Result<MaintenanceDowntimeEvidenceRow, Error> {
    Ok(MaintenanceDowntimeEvidenceRow {
        id: row.try_get("id")?,
        version: row.try_get("version")?,
        status: row.try_get("status")?,
        title: row.try_get("title")?,
        asset_code: row.try_get("asset_code")?,
        asset_name: row.try_get("asset_name")?,
        downtime_started_at: row.try_get("downtime_started_at")?,
        downtime_ended_at: row.try_get("downtime_ended_at")?,
    })
}

#[derive(Clone, Debug)]
pub struct MaintenanceDowntimeEvidenceProof {
    actor: MaintenanceReadActor,
}

impl MaintenanceDowntimeEvidenceProof {
    pub fn from_authorized_work_context(current: &AuthorizedWorkContext) -> Self {
        Self {
            actor: MaintenanceReadActor {
                user_id: current.user_id().clone(),
                company_id: current.selection().workspace().company_id.clone(),
                branch_id: current.selection().workspace().branch_id.clone(),
                department_id: current.selection().workspace().department_id.clone(),
                permissions: current.command_iam_metadata().permissions.clone(),
                modules: current.modules().to_vec(),
                expires_at: current.expires_at(),
            },
        }
    }
}

pub async fn read_maintenance_downtime_evidence_for_proof(
    c: &mut PgConnection,
    proof: &MaintenanceDowntimeEvidenceProof,
    query: &MaintenanceDowntimeQuery,
    now: TimestampMillis,
) -> Result<Vec<MaintenanceDowntimeEvidenceRow>, Error> {
    serializable(c).await?;
    let actor = &proof.actor;
    actor.require_read(now).map_err(Error::from)?;
    let limit = if query.record_id.is_some() {
        1
    } else {
        i64::from(query.limit).saturating_add(1).clamp(1, 51)
    };
    let rows = sqlx::query(DOWNTIME_SQL)
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
        .bind(actor.department_id.as_ref().map(|value| value.as_str()))
        .bind(query.to)
        .bind(query.from)
        .bind((!query.query.is_empty()).then_some(query.query.as_str()))
        .bind(query.cursor.as_ref().map(|cursor| cursor.ended_at))
        .bind(query.cursor.as_ref().map(|cursor| cursor.id.as_str()))
        .bind(query.record_id.as_deref())
        .bind(limit)
        .fetch_all(&mut *c)
        .await?;
    rows.iter().map(downtime_row).collect()
}

/// Open the Executive/Work downtime evidence read on the caller's retained
/// serializable transaction. No write, purchase or independent transaction.
pub async fn read_maintenance_downtime_evidence(
    c: &mut PgConnection,
    current: &AuthorizedWorkContext,
    query: &MaintenanceDowntimeQuery,
    now: TimestampMillis,
) -> Result<Vec<MaintenanceDowntimeEvidenceRow>, Error> {
    serializable(c).await?;
    if now.get() >= current.expires_at() {
        return Err(changed().into());
    }
    let mut repository = PgMaintenanceRead::new(&mut *c, current, now);
    crate::read::application::maintenance_downtime_evidence(
        &crate::read::domain::MaintenanceReadActor {
            user_id: current.user_id().clone(),
            company_id: current.selection().workspace().company_id.clone(),
            branch_id: current.selection().workspace().branch_id.clone(),
            department_id: current.selection().workspace().department_id.clone(),
            permissions: current.command_iam_metadata().permissions.clone(),
            modules: current.modules().to_vec(),
            expires_at: current.expires_at(),
        },
        &mut repository,
        query,
        now,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occurrences_sql_scopes_work_join_to_plan_company() {
        assert!(OCCURRENCES_SQL.contains("p.id=o.plan_id AND p.company_id=$2"));
        assert!(OCCURRENCES_SQL.contains("w.id=o.work_order_id AND w.company_id=p.company_id"));
        assert!(!OCCURRENCES_SQL.contains("w.id=o.work_order_id WHERE"));
    }

    #[test]
    fn history_sql_enforces_tenant_and_workspace_scope() {
        assert!(HISTORY_SQL.contains("w.company_id=$2"));
        assert!(HISTORY_SQL.contains("($3::text IS NULL OR w.branch_id=$3)"));
        assert!(HISTORY_SQL.contains("($4::text IS NULL OR w.department_id=$4)"));
        assert!(PLAN_HISTORY_SQL.contains("p.company_id=$2"));
        assert!(PLAN_HISTORY_SQL.contains("($3::text IS NULL OR p.branch_id=$3)"));
        assert!(PLAN_HISTORY_SQL.contains("($4::text IS NULL OR p.department_id=$4)"));
    }

    #[test]
    fn consumptions_scope_sql_enforces_tenant_and_workspace_scope() {
        assert!(CONSUMPTIONS_WORK_SCOPE_SQL.contains("company_id=$2"));
        assert!(CONSUMPTIONS_WORK_SCOPE_SQL.contains("($3::text IS NULL OR branch_id=$3)"));
        assert!(CONSUMPTIONS_WORK_SCOPE_SQL.contains("($4::text IS NULL OR department_id=$4)"));
    }
    #[test]
    fn downtime_sql_enforces_tenant_scope_and_evidence_predicates() {
        assert!(DOWNTIME_SQL.contains("w.company_id=$1"));
        assert!(DOWNTIME_SQL.contains("($2::text IS NULL OR w.branch_id=$2)"));
        assert!(DOWNTIME_SQL.contains("($3::text IS NULL OR w.department_id=$3)"));
        assert!(DOWNTIME_SQL.contains("w.status IN ('completed','cancelled')"));
        assert!(DOWNTIME_SQL.contains("w.downtime_started_at IS NOT NULL AND w.downtime_ended_at IS NOT NULL"));
        assert!(DOWNTIME_SQL.contains("w.downtime_ended_at > w.downtime_started_at"));
        assert!(DOWNTIME_SQL.contains("w.downtime_started_at < $4 AND w.downtime_ended_at > $5"));
        assert!(DOWNTIME_SQL.contains("($7::bigint IS NULL OR (w.downtime_ended_at,w.id COLLATE \"C\")<($7::bigint,$8::text COLLATE \"C\"))"));
        assert!(DOWNTIME_SQL.contains("($9::text IS NULL OR w.id=$9::text)"));
        assert!(DOWNTIME_SQL.contains("ORDER BY w.downtime_ended_at DESC,w.id COLLATE \"C\" DESC LIMIT $10"));
    }

    #[test]
    fn work_detail_sql_preserves_blocked_and_downtime_fields() {
        assert!(WORK_DETAIL_SQL.contains("WHERE w.id=$1 AND w.company_id=$2"));
        assert!(WORK_DETAIL_SQL.contains("($3::text IS NULL OR w.branch_id=$3)"));
        assert!(WORK_DETAIL_SQL.contains("($4::text IS NULL OR w.department_id=$4)"));
        assert!(WORK_DETAIL_SQL.contains("w.downtime_started_at,w.downtime_ended_at,"));
        assert!(WORK_DETAIL_SQL.contains("w.blocked_reason,w.completion_evidence,w.resulting_condition"));
    }
}
