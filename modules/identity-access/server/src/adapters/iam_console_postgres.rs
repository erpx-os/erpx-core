//! PostgreSQL adapter for the IAM console slice (overview/my-access
//! reads, audit, inspector facts, grant/mapping/migration/emergency
//! commands, evidence lock/advance).
//!
//! Statements mirror the registered control plans verbatim with
//! `$n` binds (`pc_iam_assignments_*`, `pc_iam_audit_feed`,
//! `pc_iam_recent_audit`, `pc_iam_migrations_page`,
//! `pc_iam_service_nodes`, `pc_iam_reviews_*`, `pc_iam_mappings_*`,
//! `pc_campaign_items_json`, `pc_user_id_name_email_json`,
//! `pc_mfa_enabled`, `pc_assignment_active_probe`,
//! `pc_my_access_assignments`, `pc_platform_self_assignments`,
//! `pc_inspector_member_*`, `pc_known_directory_group`,
//! `pc_directory_mapping_preview`, `pc_fresh_reviewed_connection`,
//! `pc_migration_unlinked_identity`, `pc_protected_migration_identity`,
//! `pc_platform_identity_probe`, `pc_user_id_attribute`,
//! `pc_recovery_owner_*`, `pc_member_for_share`,
//! `pc_migration_mfa_probe`, `pc_same_person_query`); writes execute
//! the generated identity writes `w_79a0164b4d68` (review insert) and
//! `w_ec0f720aa686` (migration batch) and reuse the `iam_grants`
//! validate/insert policy. Session-list and lane-11 directory-config
//! shaping remain composition transports (no SQL fallback), and the
//! files attachment preparation behind evidence binding is a
//! composition port; both fail closed here rather than falling back.
use super::control_read_plan::{
    SQL_DIRECTORY_MAPPING_PREVIEW, SQL_FRESH_REVIEWED_CONNECTION, SQL_KNOWN_DIRECTORY_GROUP,
    SQL_MIGRATION_UNLINKED_IDENTITY, SQL_PROTECTED_MIGRATION_IDENTITY, SQL_RECOVERY_OWNER_COMPANY,
    SQL_RECOVERY_OWNER_PLATFORM, SQL_SAME_PERSON_QUERY, SQL_SYSTEM_EVIDENCE_LOCK_IAM_MIGRATION,
    SQL_SYSTEM_EVIDENCE_LOCK_IAM_REVIEW, SQL_SYSTEM_EVIDENCE_UPDATE_IAM_MIGRATION,
    SQL_SYSTEM_EVIDENCE_UPDATE_IAM_REVIEW,
};
use super::iam_grants::{IamGrantActor, parse_iam_grant_input, validate_iam_grant};
use super::identity_write_generated::generated_sql;
use crate::application::iam_console::{
    EvidencePrepare, IamConsoleCommandPorts, IamConsoleFuture, IamConsoleReadPorts,
    IamEvidencePorts, IamInspectorPorts, IamMyAccessPorts, iam_overview,
};
use crate::domain::iam_console::{
    AuditCursor, EvidenceTarget, IamConsoleActor, assert_company_scope, authorize,
    company_scope_required, require_fresh, text_of,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sqlx::{Column, PgConnection, Row};
use std::time::{SystemTime, UNIX_EPOCH};

type Biz = BusinessError;

fn biz(error: PgTransactionError<Biz>) -> Biz {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(error) => {
            tracing::warn!(
                code = error.code,
                sql_state = error.sql_state(),
                "iam console persistence failed"
            );
            BusinessError::new(
                FailureKind::Unavailable,
                "IAM_CONSOLE_PERSISTENCE_UNAVAILABLE",
                "Identity storage is unavailable.",
            )
        }
    }
}

fn unavailable(code: &'static str, message: &'static str) -> Biz {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn row_value(row: &sqlx::postgres::PgRow) -> Value {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name().to_owned();
        let value = if let Ok(v) = row.try_get::<Value, _>(name.as_str()) {
            v
        } else if let Ok(v) = row.try_get::<String, _>(name.as_str()) {
            Value::String(v)
        } else if let Ok(v) = row.try_get::<i64, _>(name.as_str()) {
            Value::Number(v.into())
        } else if let Ok(v) = row.try_get::<f64, _>(name.as_str()) {
            serde_json::Number::from_f64(v)
                .map(Value::Number)
                .unwrap_or(Value::Null)
        } else if let Ok(v) = row.try_get::<bool, _>(name.as_str()) {
            Value::Bool(v)
        } else {
            Value::Null
        };
        object.insert(name, value);
    }
    Value::Object(object)
}

fn rows_value(rows: Vec<sqlx::postgres::PgRow>) -> Vec<Value> {
    rows.iter().map(row_value).collect()
}

const ASSIGNMENTS_TAIL: &str = "m.status identity_status,m.login_policy,m.person_id,m.connection_id,m.version identity_version,mp.group_id,mapping_group.name group_name,mp.connection_id mapping_connection_id,i.enabled directory_enabled,i.observed_at,c.status connection_status FROM assignments a LEFT JOIN iam_members m ON m.user_id=a.user_id AND m.company_id=$1 LEFT JOIN iam_identities i ON i.id=m.identity_id LEFT JOIN iam_connections c ON c.id=m.connection_id LEFT JOIN iam_mappings mp ON a.source='directory' AND mp.id=a.source_id AND mp.company_id=a.company_id LEFT JOIN iam_groups mapping_group ON mapping_group.connection_id=mp.connection_id AND mapping_group.external_id=mp.group_id";

const ASSIGNMENTS_TAIL_PLATFORM: &str = "m.status identity_status,m.login_policy,m.person_id,m.connection_id,m.version identity_version,mp.group_id,mapping_group.name group_name,mp.connection_id mapping_connection_id,i.enabled directory_enabled,i.observed_at,c.status connection_status FROM platform_assignments a LEFT JOIN iam_members m ON m.user_id=a.user_id AND m.company_id=$1 LEFT JOIN iam_identities i ON i.id=m.identity_id LEFT JOIN iam_connections c ON c.id=m.connection_id LEFT JOIN iam_mappings mp ON a.source='directory' AND mp.id=a.source_id AND mp.company_id='platform' LEFT JOIN iam_groups mapping_group ON mapping_group.connection_id=mp.connection_id AND mapping_group.external_id=mp.group_id";

const CAMPAIGN_ITEMS_SQL: &str = "SELECT i.* FROM iam_access_review_items i JOIN iam_access_review_campaigns c ON c.id=i.campaign_id AND c.company_id=i.company_id WHERE c.company_id=$1 AND c.id IN (SELECT jsonb_array_elements_text($2::jsonb)) ORDER BY c.created_at DESC,i.user_id,i.role";
const ROLE_IDS_SQL: &str = "SELECT DISTINCT r.id FROM iam_roles r WHERE r.company_id IN ('*',$1) AND r.status='active' ORDER BY r.id";

const ROLE_SQL: &str = "SELECT r.id,r.name,r.published_revision revision,v.permissions_json permissions,v.grantable_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=$1 AND r.company_id IN ('*',$2) AND r.status='active' ORDER BY CASE WHEN r.company_id=$2 THEN 0 ELSE 1 END LIMIT 1";

/// Holding-database console adapter. `control` is the Control DB
/// connection for account/MFA/platform-identity reads when the
/// composition layer holds both units; holding-only reads fall back
/// to the holding connection inside the same adapter instance.
pub struct PgIamConsole<'c> {
    connection: &'c mut PgConnection,
    control: Option<&'c mut PgConnection>,
}

impl<'c> PgIamConsole<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self {
            connection,
            control: None,
        }
    }
    pub fn with_control(connection: &'c mut PgConnection, control: &'c mut PgConnection) -> Self {
        Self {
            connection,
            control: Some(control),
        }
    }
    fn control_conn(&mut self) -> &mut PgConnection {
        match self.control.as_mut() {
            Some(connection) => connection,
            None => self.connection,
        }
    }
    fn grant_actor(actor: &IamConsoleActor) -> IamGrantActor {
        IamGrantActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            scope_kind: actor.scope_kind.clone(),
            scope_node_id: actor.scope_node_id.clone(),
            platform: actor.platform,
            grantable_permissions: actor.grantable_permissions.clone(),
        }
    }
}

impl IamConsoleReadPorts for PgIamConsole<'_> {
    fn ready_control<'a>(&'a mut self) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
    fn role_ids<'a>(&'a mut self, company_id: &'a str) -> IamConsoleFuture<'a, Vec<String>> {
        Box::pin(async move {
            let rows = sqlx::query(ROLE_IDS_SQL)
                .bind(company_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(rows
                .iter()
                .map(|r| r.try_get::<String, _>("id").unwrap_or_default())
                .collect())
        })
    }
    fn role<'a>(
        &'a mut self,
        company_id: &'a str,
        id: &'a str,
    ) -> IamConsoleFuture<'a, Option<Value>> {
        Box::pin(async move {
            let row = sqlx::query(ROLE_SQL)
                .bind(id)
                .bind(company_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(row.map(|r| row_value(&r)))
        })
    }
    fn audit_page<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        needle: &'a str,
        after: Option<&'a AuditCursor>,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let sql = "SELECT * FROM iam_audit WHERE company_id=$1 AND (action ILIKE $2 OR actor_id ILIKE $3 OR target_id ILIKE $4) AND ($5::bigint IS NULL OR created_at<$6 OR (created_at=$7 AND id<$8)) ORDER BY created_at DESC,id DESC LIMIT 101";
            let created = after.map(|c| c.created_at);
            let after_id = after.map(|c| c.id.as_str());
            let rows = sqlx::query(sql)
                .bind(&actor.company_id)
                .bind(needle)
                .bind(needle)
                .bind(needle)
                .bind(created)
                .bind(created)
                .bind(created)
                .bind(after_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn assignments<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        self_scope: bool,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let self_user: Option<&str> = if self_scope {
                Some(actor.user_id.as_str())
            } else {
                None
            };
            let (sql, rows) = if actor.platform {
                let sql = format!(
                    "SELECT a.*,'platform' AS company_id,'platform' AS scope_kind,NULL AS scope_node_id,NULL AS branch_id,{ASSIGNMENTS_TAIL_PLATFORM} WHERE true AND ($2::text IS NULL OR a.user_id=$3) ORDER BY a.user_id,a.role"
                );
                let built = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                    .bind(&actor.company_id)
                    .bind(self_user)
                    .bind(self_user)
                    .fetch_all(&mut *self.connection)
                    .await
                    .map_err(PgTransactionError::from)
                    .map_err(biz)?;
                (sql, built)
            } else if actor.scope_kind == "holding" {
                let sql = format!(
                    "SELECT a.*,{ASSIGNMENTS_TAIL} WHERE a.company_id=$1 AND ($2::text IS NULL OR a.user_id=$3) ORDER BY a.user_id,a.role"
                );
                let built = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                    .bind(&actor.company_id)
                    .bind(self_user)
                    .bind(self_user)
                    .fetch_all(&mut *self.connection)
                    .await
                    .map_err(PgTransactionError::from)
                    .map_err(biz)?;
                (sql, built)
            } else {
                let sql = format!(
                    "SELECT a.*,{ASSIGNMENTS_TAIL} WHERE a.company_id=$1 AND ($2::text IS NULL OR a.user_id=$3) AND (a.scope_node_id=$4 OR a.scope_node_id IN (SELECT id FROM organization_nodes WHERE branch_id=$5 AND company_id=$6)) ORDER BY a.user_id,a.role"
                );
                let built = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                    .bind(&actor.company_id)
                    .bind(self_user)
                    .bind(self_user)
                    .bind(actor.scope_node_id.as_deref())
                    .bind(actor.scope_node_id.as_deref())
                    .bind(&actor.company_id)
                    .fetch_all(&mut *self.connection)
                    .await
                    .map_err(PgTransactionError::from)
                    .map_err(biz)?;
                (sql, built)
            };
            let _ = sql;
            Ok(rows_value(rows))
        })
    }
    fn people<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            // people_payroll_rd_iam_service_people_scope with $n binds.
            let sql = "SELECT id,user_id,legal_name FROM hr_people WHERE company_id=$1 AND status='active' AND ($2 OR EXISTS(SELECT 1 FROM hr_engagements e WHERE e.person_id=hr_people.id AND e.status='active' AND (e.branch_id=$3 OR e.department_id=$4)))";
            let all_scope = actor.scope_kind == "holding";
            let rows = sqlx::query(sql)
                .bind(&actor.company_id)
                .bind(all_scope)
                .bind(actor.scope_node_id.as_deref())
                .bind(actor.scope_node_id.as_deref())
                .fetch_all(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn nodes<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let sql = "SELECT id,display_name,kind,branch_id FROM organization_nodes WHERE company_id=$1 AND status='active' AND ($2=1 OR id=$3 OR branch_id=$4) ORDER BY kind,display_name";
            let holding_flag = i64::from(actor.scope_kind == "holding");
            let rows = sqlx::query(sql)
                .bind(&actor.company_id)
                .bind(holding_flag)
                .bind(actor.scope_node_id.as_deref())
                .bind(actor.scope_node_id.as_deref())
                .fetch_all(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn migrations<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let rows = sqlx::query("SELECT * FROM iam_migrations WHERE company_id=$1 ORDER BY created_at DESC LIMIT 100")
                .bind(&actor.company_id).fetch_all(&mut *self.connection).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn users<'a>(&'a mut self, ids: &'a [String]) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let encoded = serde_json::to_string(&ids.to_vec()).unwrap_or_else(|_| "[]".to_owned());
            let rows = sqlx::query("SELECT id,name,email FROM \"user\" WHERE id IN (SELECT jsonb_array_elements_text($1::jsonb))")
                .bind(encoded).fetch_all(self.control_conn()).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn mfa_status<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, Option<bool>> {
        Box::pin(async move {
            let row = sqlx::query("SELECT enabled FROM iam_mfa WHERE user_id=$1")
                .bind(&actor.user_id)
                .fetch_optional(self.control_conn())
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(row.and_then(|r| r.try_get::<bool, _>("enabled").ok()))
        })
    }
    fn campaigns<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let rows = sqlx::query("SELECT * FROM iam_access_review_campaigns WHERE company_id=$1 ORDER BY created_at DESC LIMIT 50")
                .bind(&actor.company_id).fetch_all(&mut *self.connection).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn campaign_items<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        campaigns: &'a [Value],
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let ids: Vec<String> = campaigns.iter().map(|c| text_of(c, "id")).collect();
            let encoded = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_owned());
            let rows = sqlx::query(CAMPAIGN_ITEMS_SQL)
                .bind(&actor.company_id).bind(encoded).fetch_all(&mut *self.connection).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn sessions<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move {
            let _ = actor;
            Err(unavailable(
                "NATIVE_SESSION_LIST_REQUIRED",
                "The native session-list service is required for the overview session read.",
            ))
        })
    }
    fn connections<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        can_manage_directory: bool,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let _ = can_manage_directory;
            let rows = sqlx::query("SELECT id,company_id,name,provider,status,version,tested_version,last_sync_at FROM iam_connections WHERE company_id=$1 ORDER BY id")
                .bind(&actor.company_id).fetch_all(&mut *self.connection).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn groups<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let rows = sqlx::query("SELECT g.connection_id,g.external_id,g.name FROM iam_groups g JOIN iam_connections c ON c.id=g.connection_id WHERE c.company_id=$1 ORDER BY g.connection_id,g.external_id")
                .bind(&actor.company_id).fetch_all(&mut *self.connection).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn previews<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let rows = sqlx::query("SELECT p.connection_id,p.version,p.snapshot_json,p.created_at FROM iam_connection_previews p JOIN iam_connections c ON c.id=p.connection_id AND c.version=p.version WHERE c.company_id=$1 ORDER BY p.created_at DESC LIMIT 50")
                .bind(&actor.company_id).fetch_all(&mut *self.connection).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn mappings<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let rows = if ["holding", "platform"].contains(&actor.scope_kind.as_str()) {
                sqlx::query("SELECT * FROM iam_mappings WHERE company_id=$1 ORDER BY id")
                    .bind(&actor.company_id)
                    .fetch_all(&mut *self.connection)
                    .await
                    .map_err(PgTransactionError::from)
                    .map_err(biz)?
            } else {
                sqlx::query("SELECT * FROM iam_mappings WHERE company_id=$1 AND (scope_node_id=$2 OR scope_node_id IN (SELECT id FROM organization_nodes WHERE branch_id=$3 AND company_id=$4)) ORDER BY id")
                    .bind(&actor.company_id).bind(actor.scope_node_id.as_deref()).bind(actor.scope_node_id.as_deref()).bind(&actor.company_id)
                    .fetch_all(&mut *self.connection).await.map_err(PgTransactionError::from).map_err(biz)?
            };
            Ok(rows_value(rows))
        })
    }
    fn identities<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let rows = sqlx::query("SELECT i.id,i.connection_id,i.user_id,i.external_id,i.name,i.enabled FROM iam_identities i JOIN iam_connections c ON c.id=i.connection_id WHERE c.company_id=$1 ORDER BY i.id")
                .bind(&actor.company_id).fetch_all(&mut *self.connection).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn reviews<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let may_review = crate::domain::iam_console::has_permission(
                super::permission_catalog::permission_catalog()
                    .map(|c| c.definitions().to_vec())
                    .unwrap_or_default()
                    .as_slice(),
                actor,
                &crate::domain::iam_console::iam_permission(actor, "iam.review"),
            );
            let scope_flag = i64::from(
                may_review && ["holding", "platform"].contains(&actor.scope_kind.as_str()),
            );
            let may_flag = i64::from(may_review);
            let sql = "SELECT * FROM iam_reviews WHERE company_id=$1 AND ($2=1 OR created_by=$3 OR ($4=1 AND kind IN ('assignment.grant','invitation.authorize','mapping.activate','policy.grant') AND (payload->>'scopeNodeId'=$5 OR payload->>'scopeNodeId' IN (SELECT id FROM organization_nodes WHERE company_id=$6 AND branch_id=$7)))) ORDER BY created_at DESC LIMIT 100";
            let rows = sqlx::query(sql)
                .bind(&actor.company_id)
                .bind(scope_flag)
                .bind(&actor.user_id)
                .bind(may_flag)
                .bind(actor.scope_node_id.as_deref())
                .bind(&actor.company_id)
                .bind(actor.scope_node_id.as_deref())
                .fetch_all(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn recent_audit<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let rows = sqlx::query("SELECT * FROM iam_audit WHERE company_id=$1 ORDER BY created_at DESC,id DESC LIMIT 100")
                .bind(&actor.company_id).fetch_all(&mut *self.connection).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn assignment_active<'a>(
        &'a mut self,
        row_id: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, Option<bool>> {
        Box::pin(async move {
            let row = sqlx::query("SELECT iam_assignment_active($1,$2) active")
                .bind(row_id)
                .bind(now)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(row.and_then(|r| r.try_get::<bool, _>("active").ok()))
        })
    }
}

impl PgIamConsole<'_> {
    /// Retained `w_e130d1b143d2` matrix-export audit row.
    pub async fn record_matrix_export(
        &mut self,
        actor: &IamConsoleActor,
        assignment_ids: &[String],
        rows: usize,
        now: i64,
        new_id: &str,
    ) -> Result<(), Biz> {
        let evidence = serde_json::json!({"assignments": assignment_ids, "rows": rows});
        sqlx::query("INSERT INTO iam_audit(id,company_id,actor_id,assignment_id,action,target_id,evidence,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(new_id).bind(&actor.company_id).bind(&actor.user_id).bind(&actor.assignment_id)
            .bind("matrix.export").bind(&actor.company_id).bind(evidence).bind(now)
            .execute(&mut *self.connection).await.map_err(PgTransactionError::from).map_err(biz)?;
        Ok(())
    }
}

impl IamConsoleCommandPorts for PgIamConsole<'_> {
    fn user_exists<'a>(&'a mut self, user_id: &'a str) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move {
            let row = sqlx::query("SELECT id FROM \"user\" WHERE id=$1")
                .bind(user_id)
                .fetch_optional(self.control_conn())
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(row.is_some())
        })
    }
    fn validate_grant<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        grant: &'a Value,
        parent_id: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move {
            let mut input = parse_iam_grant_input(grant).map_err(biz)?;
            let grant_actor = Self::grant_actor(actor);
            validate_iam_grant(
                &mut *self.connection,
                &grant_actor,
                &mut input,
                parent_id,
                TimestampMillis::new(now),
            )
            .await
            .map_err(biz)?;
            let mut normalized = serde_json::json!({
                "userId": input.user_id,
                "roleId": input.role_id,
                "scopeKind": input.scope_kind,
                "scopeNodeId": input.scope_node_id,
                "validUntil": input.valid_until,
                "reason": input.reason,
            });
            if let Some(revision) = input.expected_role_revision {
                normalized["expectedRoleRevision"] = serde_json::json!(revision);
            }
            Ok(normalized)
        })
    }
    fn insert_review<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        kind: &'a str,
        payload: &'a Value,
        reason: &'a str,
        now: i64,
        new_id: &'a str,
    ) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move {
            let sql = generated_sql("w_79a0164b4d68").ok_or_else(|| {
                unavailable(
                    "IAM_CONSOLE_WRITE_UNREGISTERED",
                    "The review insert write is not registered.",
                )
            })?;
            let person = actor
                .person_id
                .clone()
                .unwrap_or_else(|| actor.user_id.clone());
            let payload_text = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_owned());
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(new_id)
                .bind(&actor.company_id)
                .bind(kind)
                .bind(payload_text)
                .bind(&actor.user_id)
                .bind(person)
                .bind(now)
                .bind(reason)
                .execute(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(
                serde_json::json!({"id": new_id, "status": "pending", "message": "Submitted for independent review."}),
            )
        })
    }
    fn known_group<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        connection_id: &'a str,
        group_id: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move {
            let rows = sqlx::query(SQL_KNOWN_DIRECTORY_GROUP)
                .bind(&actor.company_id)
                .bind(connection_id)
                .bind(group_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(!rows.is_empty())
        })
    }
    fn preview_group_ids<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        connection_id: &'a str,
    ) -> IamConsoleFuture<'a, Vec<String>> {
        Box::pin(async move {
            let row = sqlx::query(SQL_DIRECTORY_MAPPING_PREVIEW)
                .bind(connection_id)
                .bind(&actor.company_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            let mut ids = Vec::new();
            if let Some(row) = row {
                let snapshot: Value = match row.try_get::<Value, _>("snapshot_json") {
                    Ok(value) => value,
                    Err(_) => match row.try_get::<String, _>("snapshot_json") {
                        Ok(text) => serde_json::from_str(&text).unwrap_or(Value::Null),
                        Err(_) => Value::Null,
                    },
                };
                if let Some(groups) = snapshot.get("groups").and_then(Value::as_array) {
                    for group in groups {
                        ids.push(text_of(group, "externalId"));
                    }
                }
            }
            Ok(ids)
        })
    }
    fn fresh_connection<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        connection_id: &'a str,
        observed_now: i64,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move {
            let rows = sqlx::query(SQL_FRESH_REVIEWED_CONNECTION)
                .bind(connection_id)
                .bind(&actor.company_id)
                .bind(observed_now - 300_000)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(!rows.is_empty())
        })
    }
    fn linked_person<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        person_id: &'a str,
        local_user_id: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move {
            let rows = sqlx::query("SELECT id FROM hr_people WHERE id=$1 AND company_id=$2 AND user_id=$3 AND status='active'")
                .bind(person_id).bind(&actor.company_id).bind(local_user_id)
                .fetch_all(&mut *self.connection).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(!rows.is_empty())
        })
    }
    fn unlinked_identity<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        identity_id: &'a str,
        connection_id: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move {
            let rows = sqlx::query(SQL_MIGRATION_UNLINKED_IDENTITY)
                .bind(identity_id)
                .bind(&actor.company_id)
                .bind(connection_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(!rows.is_empty())
        })
    }
    fn same_person<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        user_id: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move {
            let same = sqlx::query_scalar::<_, bool>(SQL_SAME_PERSON_QUERY)
                .bind(user_id)
                .bind(&actor.user_id)
                .bind(&actor.company_id)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(same)
        })
    }
    fn protected_identity<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        user_id: &'a str,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move {
            let rows = sqlx::query(SQL_PROTECTED_MIGRATION_IDENTITY)
                .bind(&actor.company_id)
                .bind(user_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(!rows.is_empty())
        })
    }
    fn platform_identity<'a>(&'a mut self, user_id: &'a str) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT 1 FROM platform_assignments WHERE user_id=$1 AND revoked_at IS NULL",
            )
            .bind(user_id)
            .fetch_all(self.control_conn())
            .await
            .map_err(PgTransactionError::from)
            .map_err(biz)?;
            Ok(!rows.is_empty())
        })
    }
    fn insert_migration_batch<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        id: &'a str,
        connection_id: &'a str,
        users_json: &'a Value,
        now: i64,
    ) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move {
            let sql = generated_sql("w_ec0f720aa686").ok_or_else(|| {
                unavailable(
                    "IAM_CONSOLE_WRITE_UNREGISTERED",
                    "The migration batch write is not registered.",
                )
            })?;
            let encoded = serde_json::to_string(users_json).unwrap_or_else(|_| "[]".to_owned());
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(id)
                .bind(&actor.company_id)
                .bind(connection_id)
                .bind(encoded)
                .bind(&actor.user_id)
                .bind(now)
                .execute(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(())
        })
    }
    fn recovery_owner<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        user_id: &'a str,
        owner: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move {
            let rows = if actor.platform {
                sqlx::query(SQL_RECOVERY_OWNER_PLATFORM)
                    .bind(user_id)
                    .bind(owner)
                    .bind(now)
                    .fetch_all(&mut *self.connection)
                    .await
                    .map_err(PgTransactionError::from)
                    .map_err(biz)?
            } else {
                sqlx::query(SQL_RECOVERY_OWNER_COMPANY)
                    .bind(user_id)
                    .bind(owner)
                    .bind(now)
                    .bind(&actor.company_id)
                    .fetch_all(&mut *self.connection)
                    .await
                    .map_err(PgTransactionError::from)
                    .map_err(biz)?
            };
            Ok(!rows.is_empty())
        })
    }
    fn recovery_identity<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        user_id: &'a str,
    ) -> IamConsoleFuture<'a, Option<Value>> {
        Box::pin(async move {
            let row = sqlx::query("SELECT login_policy,status FROM iam_members WHERE company_id=$1 AND user_id=$2 FOR SHARE")
                .bind(&actor.company_id).bind(user_id)
                .fetch_optional(&mut *self.connection).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(row.map(|r| row_value(&r)))
        })
    }
    fn local_recovery_ready<'a>(&'a mut self, user_id: &'a str) -> IamConsoleFuture<'a, bool> {
        Box::pin(async move {
            // pc_migration_mfa_probe on the Control DB (iam_mfa + account).
            let rows = sqlx::query("SELECT 1 FROM iam_mfa m JOIN account a ON a.\"userId\"=m.user_id WHERE m.user_id=$1 AND m.enabled AND a.\"providerId\"='credential' AND a.password IS NOT NULL")
                .bind(user_id).fetch_all(self.control_conn()).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(!rows.is_empty())
        })
    }
}

/// Single-holding my-access adapter. Multi-holding routing (one
/// database per Holding) stays a composition responsibility; this
/// adapter serves the configured holding on its connection and the
/// platform assignments on the control connection when present.
pub struct PgIamMyAccess<'c> {
    holding_id: String,
    holding_name: String,
    connection: &'c mut PgConnection,
    control: Option<&'c mut PgConnection>,
}

impl<'c> PgIamMyAccess<'c> {
    pub fn new(holding_id: String, holding_name: String, connection: &'c mut PgConnection) -> Self {
        Self {
            holding_id,
            holding_name,
            connection,
            control: None,
        }
    }
    pub fn with_control(
        holding_id: String,
        holding_name: String,
        connection: &'c mut PgConnection,
        control: &'c mut PgConnection,
    ) -> Self {
        Self {
            holding_id,
            holding_name,
            connection,
            control: Some(control),
        }
    }
    fn control_conn(&mut self) -> &mut PgConnection {
        match self.control.as_mut() {
            Some(connection) => connection,
            None => &mut *self.connection,
        }
    }
}

impl IamMyAccessPorts for PgIamMyAccess<'_> {
    fn holdings<'a>(&'a mut self) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            Ok(vec![
                serde_json::json!({"id": self.holding_id, "displayName": self.holding_name}),
            ])
        })
    }
    fn holding_assignments<'a>(
        &'a mut self,
        holding_id: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            if holding_id != self.holding_id {
                return Err(company_scope_required());
            }
            let sql = "SELECT a.*,n.display_name company_name,s.display_name scope_name,m.status identity_status,m.login_policy,iam_assignment_active(a.id,$1) active FROM assignments a LEFT JOIN organization_nodes n ON n.id=a.company_id LEFT JOIN organization_nodes s ON s.id=a.scope_node_id LEFT JOIN iam_members m ON m.user_id=a.user_id AND m.company_id=a.company_id WHERE a.user_id=$2 ORDER BY n.display_name,a.role";
            let rows = sqlx::query(sql)
                .bind(now)
                .bind(user_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn platform_assignments<'a>(
        &'a mut self,
        user_id: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let rows = sqlx::query("SELECT *,iam_assignment_active(id,$1) active FROM platform_assignments WHERE user_id=$2")
                .bind(now).bind(user_id).fetch_all(&mut *self.control_conn()).await.map_err(PgTransactionError::from).map_err(biz)?;
            Ok(rows_value(rows))
        })
    }
    fn role<'a>(
        &'a mut self,
        holding_id: Option<&'a str>,
        company_id: &'a str,
        id: &'a str,
    ) -> IamConsoleFuture<'a, Option<Value>> {
        Box::pin(async move {
            if company_id != "platform"
                && holding_id.is_some_and(|holding| holding != self.holding_id)
            {
                return Err(company_scope_required());
            }
            let connection: &mut PgConnection = if company_id == "platform" {
                self.control_conn()
            } else {
                &mut *self.connection
            };
            let sql = "SELECT r.id,r.name,r.published_revision revision,v.permissions_json permissions FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=$1 AND r.company_id IN ('*',$2) AND r.status='active' ORDER BY CASE WHEN r.company_id=$2 THEN 0 ELSE 1 END LIMIT 1";
            let row = sqlx::query(sql)
                .bind(id)
                .bind(company_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(row.map(|r| row_value(&r)))
        })
    }
}

impl IamEvidencePorts for PgIamConsole<'_> {
    fn authorize_company_with_mfa<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        now: i64,
    ) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move {
            assert_company_scope(actor)?;
            require_fresh(actor, now)
        })
    }
    fn authorize_permission<'a>(
        &'a mut self,
        definitions: &'a [crate::domain::permission_catalog::PermissionMetadata],
        actor: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move { authorize(definitions, actor, "iam.manage") })
    }
    fn lock_target<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        target: EvidenceTarget,
        id: &'a str,
    ) -> IamConsoleFuture<'a, Option<(i64, String)>> {
        Box::pin(async move {
            let sql = match target {
                EvidenceTarget::IamReview => SQL_SYSTEM_EVIDENCE_LOCK_IAM_REVIEW,
                EvidenceTarget::IamMigration => SQL_SYSTEM_EVIDENCE_LOCK_IAM_MIGRATION,
            };
            let row = sqlx::query(sql)
                .bind(id)
                .bind(&actor.company_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(row.map(|r| {
                (
                    r.try_get::<i64, _>("version").unwrap_or(0),
                    r.try_get::<String, _>("status").unwrap_or_default(),
                )
            }))
        })
    }
    fn prepare<'a>(
        &'a mut self,
        request: &'a EvidencePrepare<'a>,
    ) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move {
            let _ = request;
            Err(unavailable(
                "ATTACHMENT_BINDING_COMPOSITION_REQUIRED",
                "Sanitized attachment binding is owned by the files composition layer.",
            ))
        })
    }
    fn commit_prepared<'a>(&'a mut self) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
    fn advance_target<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        target: EvidenceTarget,
        id: &'a str,
    ) -> IamConsoleFuture<'a, ()> {
        Box::pin(async move {
            let sql = match target {
                EvidenceTarget::IamReview => SQL_SYSTEM_EVIDENCE_UPDATE_IAM_REVIEW,
                EvidenceTarget::IamMigration => SQL_SYSTEM_EVIDENCE_UPDATE_IAM_MIGRATION,
            };
            sqlx::query(sql)
                .bind(id)
                .bind(&actor.company_id)
                .execute(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(())
        })
    }
}

const PERSON_SQL: &str = "SELECT person_id FROM iam_members WHERE company_id=$1 AND user_id=$2";
const ALIASES_SQL: &str = "SELECT user_id FROM iam_members WHERE company_id=$1 AND person_id=$2";

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}

pub(crate) async fn overview_value<P: IamConsoleReadPorts + ?Sized>(
    ports: &mut P,
    actor: &IamConsoleActor,
) -> Result<Value, Biz> {
    let definitions = super::permission_catalog::permission_catalog()?
        .definitions()
        .to_vec();
    iam_overview(&definitions, ports, actor, false, now_ms()).await
}

fn access_required() -> Biz {
    unavailable(
        "IAM_INSPECTOR_ACCESS_COMPOSITION_REQUIRED",
        "Cross-owner record access is owned by the composition layer.",
    )
}

fn record_required() -> Biz {
    unavailable(
        "IAM_INSPECTOR_RECORD_COMPOSITION_REQUIRED",
        "Cross-owner record facts are owned by the composition layer.",
    )
}

fn flow_required() -> Biz {
    unavailable(
        "IAM_INSPECTOR_FLOW_COMPOSITION_REQUIRED",
        "Cross-owner workflow facts are owned by the composition layer.",
    )
}

impl IamInspectorPorts for PgIamConsole<'_> {
    fn overview<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move { overview_value(self, actor).await })
    }
    fn person<'a>(
        &'a mut self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> IamConsoleFuture<'a, Option<String>> {
        Box::pin(async move {
            let row = sqlx::query(PERSON_SQL)
                .bind(company_id)
                .bind(user_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(row
                .and_then(|found| found.try_get::<Option<String>, _>("person_id").ok())
                .flatten()
                .filter(|value| !value.is_empty()))
        })
    }
    fn aliases<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> IamConsoleFuture<'a, Vec<String>> {
        Box::pin(async move {
            let rows = sqlx::query(ALIASES_SQL)
                .bind(company_id)
                .bind(person_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(biz)?;
            Ok(rows
                .iter()
                .filter_map(|row| row.try_get::<String, _>("user_id").ok())
                .filter(|value| !value.is_empty())
                .collect())
        })
    }
    fn access<'a>(
        &'a mut self,
        _target: &'a Value,
        _kind: &'a str,
        _id: &'a str,
    ) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move { Err(access_required()) })
    }
    fn record<'a>(
        &'a mut self,
        _company_id: &'a str,
        _kind: &'a str,
        _id: &'a str,
    ) -> IamConsoleFuture<'a, Value> {
        Box::pin(async move { Err(record_required()) })
    }
    fn flow<'a>(
        &'a mut self,
        _target: &'a Value,
        _kind: &'a str,
        _id: &'a str,
    ) -> IamConsoleFuture<'a, (bool, Option<String>)> {
        Box::pin(async move { Err(flow_required()) })
    }
    fn is_api_error(error: &BusinessError) -> bool {
        error.kind != FailureKind::Unavailable
    }
}

#[cfg(test)]
mod tests {
    use super::super::control_read_plan::{
        SQL_INSPECTOR_MEMBER_ALIASES, SQL_INSPECTOR_MEMBER_PERSON,
    };
    use super::*;

    fn is_api(error: BusinessError) -> bool {
        <PgIamConsole<'static> as IamInspectorPorts>::is_api_error(&error)
    }

    #[test]
    fn api_error_only_for_deliberate_kinds() {
        for kind in [
            FailureKind::InvalidInput,
            FailureKind::Unauthenticated,
            FailureKind::Forbidden,
            FailureKind::NotFound,
            FailureKind::Conflict,
        ] {
            assert!(is_api(BusinessError::new(kind, "X", "x")));
        }
        assert!(!is_api(BusinessError::new(
            FailureKind::Unavailable,
            "X",
            "x"
        )));
    }

    #[test]
    fn cross_owner_facts_fail_closed() {
        for (error, code) in [
            (
                access_required(),
                "IAM_INSPECTOR_ACCESS_COMPOSITION_REQUIRED",
            ),
            (
                record_required(),
                "IAM_INSPECTOR_RECORD_COMPOSITION_REQUIRED",
            ),
            (flow_required(), "IAM_INSPECTOR_FLOW_COMPOSITION_REQUIRED"),
        ] {
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.code, code);
            assert!(!is_api(error));
        }
    }

    #[tokio::test]
    #[ignore = "requires isolated ERPX_IDENTITY_ACCESS_TEST_DATABASE_URL"]
    async fn campaign_items_exclude_mismatched_company() {
        use sqlx::Connection;

        let url = std::env::var("ERPX_IDENTITY_ACCESS_TEST_DATABASE_URL")
            .expect("isolated identity access test database required");
        let mut connection = PgConnection::connect(&url).await.unwrap();
        let query = format!(
            "WITH iam_access_review_campaigns(id,company_id,created_at) AS (
                VALUES ('campaign-a','a',1), ('campaign-b','b',2)
            ), iam_access_review_items(campaign_id,company_id,user_id,role) AS (
                VALUES ('campaign-a','a','allowed','staff'),
                       ('campaign-a','b','mismatched','staff'),
                       ('campaign-b','b','foreign','staff')
            ) {CAMPAIGN_ITEMS_SQL}"
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(query.as_str()))
            .bind("a")
            .bind(r#"["campaign-a","campaign-b"]"#)
            .fetch_all(&mut connection)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get::<String, _>("user_id"), "allowed");
    }

    #[test]
    fn role_sql_scopes_to_company_before_global() {
        assert!(ROLE_IDS_SQL.starts_with("SELECT DISTINCT r.id FROM iam_roles r WHERE r.company_id IN ('*',$1)"));
        assert!(ROLE_SQL.contains("WHERE r.id=$1 AND r.company_id IN ('*',$2) AND r.status='active' ORDER BY CASE WHEN r.company_id=$2 THEN 0 ELSE 1 END LIMIT 1"));
    }

    #[test]
    fn inspector_sql_matches_registered_plans() {
        assert_eq!(
            PERSON_SQL.replace("$1", "?").replace("$2", "?"),
            SQL_INSPECTOR_MEMBER_PERSON
        );
        assert_eq!(
            ALIASES_SQL.replace("$1", "?").replace("$2", "?"),
            SQL_INSPECTOR_MEMBER_ALIASES
        );
    }
}
