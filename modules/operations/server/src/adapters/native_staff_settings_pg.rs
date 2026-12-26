//! sqlx/Postgres execution for the native staff-settings commands.
//!
//! One serializable Holding transaction owns the owner row, the shared command
//! receipt, the guard assertions and audit/outbox. Any missing cross-owner
//! witness refuses the command; there is no partial write.

use super::native_staff_settings::*;
use crate::application::staff_settings::{
    AssignLevelPlan, SaveLevelPlan, SetHeadPlan, StaffSettingsActor, StaffSettingsFuture,
    StaffSettingsReceipt, StaffSettingsStore,
};
use crate::application::staff_settings::{DEPARTMENT_HEAD, LEVEL_ASSIGN, LEVEL_CREATE, LEVEL_UPDATE};
use crate::application::staff_settings_org::{
    HeadAppointmentRequest, LeaveDefaultRequest, NoStaffOrganizationPort, StaffOrganizationPort,
    StaffOrganizationRequest,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{Acquire, Connection, PgConnection};
use std::{sync::Arc, time::{SystemTime, UNIX_EPOCH}};

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn error(error: sqlx::Error) -> BusinessError {
    let state = error
        .as_database_error()
        .and_then(|value| value.code())
        .map(|code| code.to_string());
    match state.as_deref() {
        // Unique/CAS conflicts are version conflicts, never silent replays.
        Some("23505") | Some("40001") | Some("40P01") => version_conflict(),
        _ => unavailable(),
    }
}

async fn unit(connection: &mut PgConnection) -> Result<(), BusinessError> {
    if !connection.is_in_transaction() {
        return Err(unavailable());
    }
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *connection)
        .await
        .map_err(error)?;
    for sql in [
        "LOCK TABLE staff_levels,hr_engagements,staff_level_history,authority_seats,\
         department_heads IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    ] {
        sqlx::query(sql)
            .execute(&mut *connection)
            .await
            .map_err(error)?;
    }
    Ok(())
}

async fn organization_snapshot(
    connection: &mut PgConnection,
    company: &str,
) -> Result<String, BusinessError> {
    sqlx::query_scalar::<_, String>(ORGANIZATION_SNAPSHOT_SQL)
        .bind(company)
        .fetch_one(&mut *connection)
        .await
        .map_err(error)
}

/// Retained `organizationGuard` assertion: the graph snapshot observed inside
/// the command unit must still be the snapshot captured before owner writes.
async fn assert_snapshot(
    connection: &mut PgConnection,
    key: &str,
    company: &str,
    snapshot: &str,
) -> Result<(), BusinessError> {
    // The embedded graph literal is renumbered so its Company bind stays
    // distinct from the command key and the captured snapshot binds.
    let graph = ORGANIZATION_SNAPSHOT_SQL.replace("$1", "$3");
    let sql = format!(
        "INSERT INTO command_assertions(command_id,step,ok) \
         SELECT $1,'organization-snapshot',CASE WHEN (({})::jsonb=$2::jsonb) THEN 1 ELSE 0 END",
        graph
    );
    let inserted = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(key)
        .bind(snapshot)
        .bind(company)
        .execute(&mut *connection)
        .await;
    match inserted {
        Ok(result) if result.rows_affected() == 1 => Ok(()),
        Ok(_) => Err(version_conflict()),
        Err(failure) => Err(error(failure)),
    }
}

#[allow(clippy::too_many_arguments)]
async fn ledger(
    connection: &mut PgConnection,
    actor: &StaffSettingsActor,
    operation: &str,
    key: &str,
    record_id: &str,
    version: i64,
    fingerprint: &str,
    body: Value,
    at: i64,
) -> Result<(), BusinessError> {
    let result = serde_json::to_string(&serde_json::json!({
        "id": record_id, "version": version, "operation": operation,
    }))
    .map_err(|_| unavailable())?;
    let authority = serde_json::json!({
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "userId": actor.user_id,
        "assignmentId": actor.assignment_id,
    })
    .to_string();
    let inserted = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
         result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(actor.user_id.as_str())
    .bind(fingerprint)
    .bind(record_id)
    .bind(&result)
    .bind(at)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(error)?
    .rows_affected();
    if inserted != 1 {
        return Err(idempotency_conflict());
    }
    let aggregate = operation.split('.').take(2).collect::<Vec<_>>().join("_");
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,\
         record_id,record_version,purpose,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    )
    .bind(format!("operations-staff-audit-{key}"))
    .bind(key)
    .bind(actor.user_id.as_str())
    .bind(actor.assignment_id.as_str())
    .bind(operation)
    .bind(&aggregate)
    .bind(record_id)
    .bind(version)
    .bind(operation)
    .bind(at)
    .execute(&mut *connection)
    .await
    .map_err(error)?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,\
         aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("operations-staff-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(&aggregate)
    .bind(record_id)
    .bind(version)
    .bind(
        serde_json::json!({
            "id": record_id,
            "companyId": actor.company_id,
            "branchId": actor.branch_id,
            "departmentId": actor.department_id,
            "version": version,
            "input": body,
        })
        .to_string(),
    )
    .bind(at)
    .execute(&mut *connection)
    .await
    .map_err(error)?;
    Ok(())
}

pub struct PgStaffSettingsStore {
    pool: DatabasePool,
    organization: Arc<dyn StaffOrganizationPort>,
}

impl PgStaffSettingsStore {
    /// Fail-closed when no composed Organization port is supplied.
    pub fn new(pool: DatabasePool) -> Self {
        Self::with_organization(pool, Arc::new(NoStaffOrganizationPort))
    }

    pub fn with_organization(
        pool: DatabasePool,
        organization: Arc<dyn StaffOrganizationPort>,
    ) -> Self {
        Self { pool, organization }
    }
}

impl StaffSettingsStore for PgStaffSettingsStore {
    fn replay<'a>(&'a self, key: &'a str) -> StaffSettingsFuture<'a, Option<StaffSettingsReceipt>> {
        let pool = self.pool.clone();
        let key = key.to_owned();
        Box::pin(async move {
            let row: Option<(String, String, Option<String>)> = sqlx::query_as(
                "SELECT operation,record_id,result_json FROM command_receipts WHERE command_id=$1",
            )
            .bind(key.as_str())
            .fetch_optional(pool.raw())
            .await
            .map_err(error)?;
            let Some((operation, record_id, Some(result))) = row else {
                return Ok(None);
            };
            let result: Value = serde_json::from_str(&result).map_err(|_| unavailable())?;
            let version = result
                .get("version")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?;
            Ok(Some(StaffSettingsReceipt {
                operation: match operation.as_str() {
                    LEVEL_CREATE => LEVEL_CREATE,
                    LEVEL_UPDATE => LEVEL_UPDATE,
                    LEVEL_ASSIGN => LEVEL_ASSIGN,
                    DEPARTMENT_HEAD => DEPARTMENT_HEAD,
                    _ => return Err(idempotency_conflict()),
                },
                id: record_id,
                version,
            }))
        })
    }

    fn save_level<'a>(
        &'a self,
        actor: &'a StaffSettingsActor,
        plan: SaveLevelPlan,
    ) -> StaffSettingsFuture<'a, StaffSettingsReceipt> {
        let pool = self.pool.clone();
        Box::pin(async move {
            if !valid_id(&plan.record_id) {
                return Err(unavailable());
            }
            let operation = plan.operation;
            let body = serde_json::json!({
                "code": plan.code,
                "name": plan.name,
                "rank": plan.rank,
                "levelNumber": plan.level_number,
                "active": plan.active,
                "expectedVersion": plan.expected_version,
            });
            let hash = fingerprint(operation, &plan.record_id, &body);
            let mut connection = pool.raw().acquire().await.map_err(error)?;
            let mut tx = connection.begin().await.map_err(error)?;
            unit(&mut tx).await?;
            let snapshot = organization_snapshot(&mut tx, &actor.company_id).await?;
            assert_snapshot(&mut tx, &plan.key, &actor.company_id, &snapshot).await?;
            let at = now();
            let version = if operation == LEVEL_CREATE {
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM staff_levels WHERE id=$1 AND company_id=$2)",
                )
                .bind(&plan.record_id)
                .bind(actor.company_id.as_str())
                .fetch_one(&mut *tx)
                .await
                .map_err(error)?;
                if exists {
                    return Err(version_conflict());
                }
                sqlx::query(
                    "INSERT INTO staff_levels(id,company_id,code,name,rank,level_number,active,\
                     version,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,1,$8,$8)",
                )
                .bind(&plan.record_id)
                .bind(actor.company_id.as_str())
                .bind(&plan.code)
                .bind(&plan.name)
                .bind(plan.rank)
                .bind(plan.level_number)
                .bind(if plan.active { 1_i64 } else { 0_i64 })
                .bind(at)
                .execute(&mut *tx)
                .await
                .map_err(error)?;
                1
            } else {
                let row: Option<(Option<i32>, i64)> = sqlx::query_as(LEVEL_SELECT_SQL)
                    .bind(&plan.record_id)
                    .bind(actor.company_id.as_str())
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(error)?;
                let Some((previous_number, current_version)) = row else {
                    return Err(version_conflict());
                };
                if current_version != plan.expected_version {
                    return Err(version_conflict());
                }
                if previous_number.is_some()
                    && plan.level_number.is_some()
                    && previous_number.map(i64::from) != plan.level_number
                {
                    return Err(immutable_level_number());
                }
                if !plan.active {
                    let in_use: bool = sqlx::query_scalar(LEVEL_IN_USE_SQL)
                        .bind(actor.company_id.as_str())
                        .bind(&plan.record_id)
                        .fetch_one(&mut *tx)
                        .await
                        .map_err(error)?;
                    if in_use {
                        return Err(level_in_use());
                    }
                }
                let updated = sqlx::query(
                    "UPDATE staff_levels SET code=$1,name=$2,rank=$3,level_number=$4,active=$5,\
                     version=version+1,updated_at=$6 WHERE id=$7 AND company_id=$8 AND version=$9",
                )
                .bind(&plan.code)
                .bind(&plan.name)
                .bind(plan.rank)
                .bind(plan.level_number)
                .bind(if plan.active { 1_i64 } else { 0_i64 })
                .bind(at)
                .bind(&plan.record_id)
                .bind(actor.company_id.as_str())
                .bind(plan.expected_version)
                .execute(&mut *tx)
                .await
                .map_err(error)?;
                if updated.rows_affected() != 1 {
                    return Err(version_conflict());
                }
                plan.expected_version + 1
            };
            ledger(
                &mut tx,
                actor,
                operation,
                &plan.key,
                &plan.record_id,
                version,
                &hash,
                body,
                at,
            )
            .await?;
            tx.commit().await.map_err(error)?;
            Ok(StaffSettingsReceipt {
                operation,
                id: plan.record_id,
                version,
            })
        })
    }

    fn assign_level<'a>(
        &'a self,
        actor: &'a StaffSettingsActor,
        plan: AssignLevelPlan,
    ) -> StaffSettingsFuture<'a, StaffSettingsReceipt> {
        let pool = self.pool.clone();
        let organization = self.organization.clone();
        Box::pin(async move {
            if !valid_id(&plan.engagement_id) || !valid_id(&plan.level_id) {
                return Err(unavailable());
            }
            let body = serde_json::json!({
                "levelId": plan.level_id,
                "expectedVersion": plan.expected_version,
                "reason": plan.reason,
            });
            let hash = fingerprint(LEVEL_ASSIGN, &plan.engagement_id, &body);
            let mut connection = pool.raw().acquire().await.map_err(error)?;
            let mut tx = connection.begin().await.map_err(error)?;
            unit(&mut tx).await?;
            let snapshot = organization_snapshot(&mut tx, &actor.company_id).await?;
            assert_snapshot(&mut tx, &plan.key, &actor.company_id, &snapshot).await?;
            let row: Option<(Option<String>, Option<String>, i64, String)> = sqlx::query_as(
                "SELECT position_id,level_id,version,status FROM hr_engagements \
                 WHERE id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(&plan.engagement_id)
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error)?;
            let Some((position_id, previous_level, current_version, engagement_status)) = row else {
                return Err(engagement_not_found());
            };
            if current_version != plan.expected_version {
                return Err(version_conflict());
            }
            let at = now();
            // Retained `validateStaffOrganization` is always called when the
            // engagement is positioned; `requireActive` follows its status.
            if position_id.is_some() {
                organization
                    .validate_staff(
                        &mut tx,
                        StaffOrganizationRequest {
                            company_id: actor.company_id.as_str(),
                            engagement_id: plan.engagement_id.as_str(),
                            level_id: plan.level_id.as_str(),
                            require_active: engagement_status == "active",
                            now: at,
                        },
                    )
                    .await?;
            }
            let active: i64 = sqlx::query_scalar(
                "SELECT active FROM staff_levels WHERE id=$1 AND company_id=$2",
            )
            .bind(&plan.level_id)
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error)?
            .ok_or_else(level_inactive)?;
            if active != 1 {
                return Err(level_inactive());
            }
            // The Organization leave branch stages the retained recommendation
            // statements in this transaction, including the prior assignment.
            organization
                .stage_leave_default(
                    &mut tx,
                    LeaveDefaultRequest {
                        company_id: actor.company_id.as_str(),
                        engagement_id: plan.engagement_id.as_str(),
                        level_id: plan.level_id.as_str(),
                        prior_level_id: previous_level.as_deref(),
                        command_key: plan.key.as_str(),
                        actor_id: actor.user_id.as_str(),
                        now: at,
                    },
                )
                .await?;
            if previous_level.as_deref() != Some(plan.level_id.as_str()) {
                sqlx::query(
                    "INSERT INTO staff_level_history(id,engagement_id,previous_level_id,level_id,\
                     actor_id,reason,command_id,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
                )
                .bind(format!("level-history-{}", plan.key))
                .bind(&plan.engagement_id)
                .bind(previous_level.as_deref())
                .bind(&plan.level_id)
                .bind(actor.user_id.as_str())
                .bind(&plan.reason)
                .bind(&plan.key)
                .bind(at)
                .execute(&mut *tx)
                .await
                .map_err(error)?;
            }
            let updated = sqlx::query(
                "UPDATE hr_engagements SET level_id=$1,version=version+1,updated_at=$2 \
                 WHERE id=$3 AND company_id=$4 AND version=$5",
            )
            .bind(&plan.level_id)
            .bind(at)
            .bind(&plan.engagement_id)
            .bind(actor.company_id.as_str())
            .bind(plan.expected_version)
            .execute(&mut *tx)
            .await
            .map_err(error)?;
            if updated.rows_affected() != 1 {
                return Err(version_conflict());
            }
            let version = plan.expected_version + 1;
            ledger(
                &mut tx,
                actor,
                LEVEL_ASSIGN,
                &plan.key,
                &plan.engagement_id,
                version,
                &hash,
                body,
                at,
            )
            .await?;
            tx.commit().await.map_err(error)?;
            Ok(StaffSettingsReceipt {
                operation: LEVEL_ASSIGN,
                id: plan.engagement_id,
                version,
            })
        })
    }

    fn set_department_head<'a>(
        &'a self,
        actor: &'a StaffSettingsActor,
        plan: SetHeadPlan,
    ) -> StaffSettingsFuture<'a, StaffSettingsReceipt> {
        let pool = self.pool.clone();
        let organization = self.organization.clone();
        Box::pin(async move {
            if !valid_id(&plan.department_id) || !valid_id(&plan.person_id) {
                return Err(unavailable());
            }
            let body = serde_json::json!({
                "personId": plan.person_id,
                "expectedVersion": plan.expected_version,
                "reason": plan.reason,
            });
            let hash = fingerprint(DEPARTMENT_HEAD, &plan.department_id, &body);
            let mut connection = pool.raw().acquire().await.map_err(error)?;
            let mut tx = connection.begin().await.map_err(error)?;
            unit(&mut tx).await?;
            let _department: i32 = sqlx::query_scalar(DEPARTMENT_SELECT_SQL)
                .bind(&plan.department_id)
                .bind(actor.company_id.as_str())
                .fetch_optional(&mut *tx)
                .await
                .map_err(error)?
                .ok_or_else(head_unavailable)?;
            let active: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM hr_people p JOIN hr_engagements e \
                 ON e.person_id=p.id AND e.company_id=p.company_id \
                 WHERE p.id=$1 AND p.company_id=$2 AND p.status='active' \
                 AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL AND e.status='active')",
            )
            .bind(&plan.person_id)
            .bind(actor.company_id.as_str())
            .fetch_one(&mut *tx)
            .await
            .map_err(error)?;
            if !active {
                return Err(head_unavailable());
            }
            let current: Option<i32> = sqlx::query_scalar(
                "SELECT version FROM authority_seats WHERE company_id=$1 AND kind='head' AND scope_id=$2",
            )
            .bind(actor.company_id.as_str())
            .bind(&plan.department_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error)?;
            if plan.expected_version == 0 {
                if current.is_some() {
                    return Err(version_conflict());
                }
            } else if current != Some(plan.expected_version as i32) {
                return Err(version_conflict());
            }
            let version = plan.expected_version + 1;
            let at = now();
            let seat = sqlx::query(
                "INSERT INTO authority_seats(company_id,kind,scope_id,version,position_id,person_id,effective_at) \
                 VALUES($1,'head',$2,$3,NULL,$4,$5) \
                 ON CONFLICT(company_id,kind,scope_id) DO UPDATE SET version=$3,person_id=$4,\
                 position_id=NULL,effective_at=$5",
            )
            .bind(actor.company_id.as_str())
            .bind(&plan.department_id)
            .bind(version as i32)
            .bind(&plan.person_id)
            .bind(at)
            .execute(&mut *tx)
            .await
            .map_err(error)?;
            if seat.rows_affected() != 1 {
                return Err(version_conflict());
            }
            sqlx::query(
                "INSERT INTO department_heads(department_id,company_id,person_id,version,updated_by,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6) \
                 ON CONFLICT(department_id) DO UPDATE SET person_id=$3,version=$4,updated_by=$5,updated_at=$6",
            )
            .bind(&plan.department_id)
            .bind(actor.company_id.as_str())
            .bind(&plan.person_id)
            .bind(version)
            .bind(actor.user_id.as_str())
            .bind(at)
            .execute(&mut *tx)
            .await
            .map_err(error)?;
            organization
                .record_head_appointment(
                    &mut tx,
                    HeadAppointmentRequest {
                        company_id: actor.company_id.as_str(),
                        department_id: plan.department_id.as_str(),
                        person_id: plan.person_id.as_str(),
                        user_id: actor.user_id.as_str(),
                        assignment_id: actor.assignment_id.as_str(),
                        command_key: plan.key.as_str(),
                        reason: plan.reason.as_str(),
                        version,
                        now: at,
                    },
                )
                .await?;
            ledger(
                &mut tx,
                actor,
                DEPARTMENT_HEAD,
                &plan.key,
                &plan.department_id,
                version,
                &hash,
                body,
                at,
            )
            .await?;
            tx.commit().await.map_err(error)?;
            Ok(StaffSettingsReceipt {
                operation: DEPARTMENT_HEAD,
                id: plan.department_id,
                version,
            })
        })
    }
}
