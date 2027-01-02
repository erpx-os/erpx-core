//! PostgreSQL adapter for the native Identity Access user-administration
//! slice (suspend, restore proposal, company-session revocation).
//!
//! SQL is Identity-owned (`iam_members`, `iam_reviews`, `assignments`,
//! `iam_revoked_sessions`, `active_work_contexts`, `iam_audit`) plus the
//! shared command receipt, audit and outbox tables. It mirrors the retained
//! TypeScript statements: `w_f78e88caed87` (suspend member), `w_8774a0e28e6e`
//! (clear work selection), `w_79a0164b4d68` (insert independent review) and
//! `w_d162e4b42ba4` (insert revoked session). The caller's serializable
//! Holding transaction is required and no commit is performed here.
use crate::application::user_access::{UserAccessFuture, UserAccessRepository};
use crate::domain::user_access::{
    MAX_SESSIONS, MemberLockRow, RESTORE_OPERATION, RESTORE_REVIEW_KIND, RestorePlan,
    SESSIONS_OPERATION, SUSPEND_OPERATION, SessionsPlan, SuspendPlan, UserAccessActor,
    idempotency_conflict, readback_invalid,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Read a user's live Control `session` ids for `revoke_user_sessions`.
/// The caller passes a Control connection. The read is bounded at
/// `MAX_SESSIONS + 1` rows so the use case can reject an oversized set; an
/// empty result is a valid no-op revocation that still writes a receipt.
pub async fn live_session_ids(
    connection: &mut PgConnection,
    user_id: &str,
) -> Result<Vec<String>, Error> {
    let rows = sqlx::query_scalar::<_, String>(
        "SELECT id FROM session WHERE \"userId\"=$1 ORDER BY id LIMIT $2",
    )
    .bind(user_id)
    .bind((MAX_SESSIONS + 1) as i64)
    .fetch_all(&mut *connection)
    .await?;
    Ok(rows)
}

pub struct PgUserAccess<'c> {
    connection: &'c mut PgConnection,
    /// Platform commands recheck authority against `platform_assignments`
    /// and write the `iam_receipts` envelope, mirroring
    /// `PgIamRolesReviews::new_platform`. The caller chooses the pool; this
    /// adapter stays pool-agnostic.
    platform: bool,
    /// Trusted platform mode: skip the authority recheck; see
    /// `new_platform_trusted`. All other platform branches unchanged.
    trusted: bool,
}

struct UserAccessEffects<'a> {
    actor: &'a UserAccessActor,
    key: &'a str,
    operation: &'a str,
    record_type: &'a str,
    record_id: &'a str,
    result: &'a Value,
    evidence: Value,
    outbox_payload: Value,
    now: i64,
    request_hash: &'a str,
}

impl<'c> PgUserAccess<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self {
            connection,
            platform: false,
            trusted: false,
        }
    }

    /// The caller must pass a serializable transaction and a Platform
    /// actor. Holding callers keep [`Self::new`].
    pub fn new_platform(connection: &'c mut PgConnection) -> Self {
        Self {
            connection,
            platform: true,
            trusted: false,
        }
    }

    /// Trusted platform variant for Holding-pool units: composition
    /// resolved the Platform actor on the Control pool in this same
    /// request, so the `platform_assignments` recheck is skipped (that
    /// table does not exist on Holding pools). Every other platform
    /// branch keeps `platform: true` semantics.
    pub fn new_platform_trusted(connection: &'c mut PgConnection) -> Self {
        Self {
            connection,
            platform: true,
            trusted: true,
        }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("IAM_USER_ACCESS_TRANSACTION_REQUIRED").into());
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(PersistenceError::new("IAM_USER_ACCESS_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    async fn lock_command(&mut self, key: &str) -> Result<(), Error> {
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(format!("iam-user-access-command:{key}"))
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn platform_authority(
        &mut self,
        actor: &UserAccessActor,
        now: i64,
    ) -> Result<bool, Error> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM platform_assignments a \
             JOIN iam_roles r ON r.id=a.role AND r.company_id IN ('*',$3) AND r.status='active' \
             JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id \
              AND v.revision=r.published_revision \
             WHERE a.id=$1 AND a.user_id=$2 AND a.revoked_at IS NULL \
             AND iam_assignment_active(a.id,$4) \
             AND ($5::bigint IS NULL OR a.version=$5::bigint) \
             AND iam_role_allows(a.role,$3,'platform.iam.manage') \
             AND iam_principal_active(a.user_id,$3,$4))",
        )
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.company_id.as_str())
        .bind(now)
        .bind(actor.assignment_version)
        .fetch_one(&mut *self.connection)
        .await?)
    }

    async fn current(&mut self, actor: &UserAccessActor, now: i64) -> Result<bool, Error> {
        self.ready().await?;
        if self.trusted {
            return Ok(true);
        }
        if self.platform {
            return self.platform_authority(actor, now).await;
        }
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM assignments a \
             LEFT JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id \
             LEFT JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id \
             LEFT JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id \
             JOIN iam_roles r ON r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' \
             JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id \
              AND v.revision=r.published_revision \
             WHERE a.id=$1 AND a.user_id=$2 AND a.company_id=$3 AND a.revoked_at IS NULL \
             AND iam_assignment_active(a.id,$4) AND iam_principal_active(a.user_id,a.company_id,$4) \
             AND ($5::text IS NULL OR a.role=$5::text) \
             AND ($6::bigint IS NULL OR a.version=$6::bigint) \
             AND ($7::integer IS NULL OR v.revision=$7::integer) \
             AND iam_role_allows(a.role,a.company_id,'iam.manage') AND COALESCE(m.status,'active')='active' \
             AND ($8::integer IS NULL OR m.version IS NULL OR m.version=$8::integer) \
             AND (m.login_policy IS DISTINCT FROM 'directory' OR (i.enabled=true \
              AND c.status='active' AND COALESCE(i.observed_at,0)>$4-300000)) \
             AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions x WHERE x.session_id=$9 \
              AND x.company_id=$3 AND x.user_id=$2) \
             AND (m.login_policy IS DISTINCT FROM 'emergency' OR ($10::bigint IS NOT NULL \
              AND $10::bigint>$4::bigint)) \
             AND EXISTS(SELECT 1 FROM active_work_contexts w WHERE w.session_id=$9 \
              AND w.company_id=$3 AND w.assignment_id=a.id AND w.assignment_version=a.version \
              AND ($11::bigint IS NULL OR w.revision=$11::bigint)))",
        )
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.company_id.as_str())
        .bind(now)
        .bind(actor.role.as_deref())
        .bind(actor.assignment_version)
        .bind(actor.role_revision.map(|value| value as i32))
        .bind(actor.identity_version.map(|value| value as i32))
        .bind(actor.session_id.as_str())
        .bind(actor.emergency_until)
        .bind(actor.authority_revision)
        .fetch_one(&mut *self.connection)
        .await?)
    }

    async fn effects(
        &mut self,
        request: UserAccessEffects<'_>,
    ) -> Result<(), Error> {
        let UserAccessEffects {
            actor,
            key,
            operation,
            record_type,
            record_id,
            result,
            evidence,
            outbox_payload,
            now,
            request_hash,
        } = request;
        if self.platform {
            let envelope = json!({
                "result": result,
                "operation": operation,
                "recordId": record_id,
                "authority": serde_json::from_str::<Value>(&actor.authority_json())
                    .map_err(|_| readback_invalid())?,
            });
            let inserted = sqlx::query(
                "INSERT INTO iam_receipts(id,company_id,actor_id,request_hash,result,created_at) \
                 VALUES($1,$2,$3,$4,$5::jsonb,$6) ON CONFLICT(id) DO NOTHING",
            )
            .bind(key)
            .bind(actor.company_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(request_hash)
            .bind(envelope.to_string())
            .bind(now)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if inserted != 1 {
                return Err(idempotency_conflict().into());
            }
            sqlx::query(
                "INSERT INTO iam_audit\
                 (id,company_id,actor_id,assignment_id,action,target_id,evidence,created_at) \
                 VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6::jsonb,$7)",
            )
            .bind(actor.company_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(actor.assignment_id.as_str())
            .bind(operation)
            .bind(record_id)
            .bind(evidence.to_string())
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            let _ = record_type;
            let _ = outbox_payload;
            return Ok(());
        }
        let inserted = sqlx::query(
            "INSERT INTO command_receipts\
             (command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
        )
        .bind(key)
        .bind(operation)
        .bind(actor.user_id.as_str())
        .bind(request_hash)
        .bind(record_id)
        .bind(result.to_string())
        .bind(now)
        .bind(actor.authority_json())
        .execute(&mut *self.connection)
        .await?
        .rows_affected();
        if inserted != 1 {
            return Err(idempotency_conflict().into());
        }
        sqlx::query(
            "INSERT INTO iam_audit\
             (id,company_id,actor_id,assignment_id,action,target_id,evidence,created_at) \
             VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6::jsonb,$7)",
        )
        .bind(actor.company_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.assignment_id.as_str())
        .bind(operation)
        .bind(record_id)
        .bind(evidence.to_string())
        .bind(now)
        .execute(&mut *self.connection)
        .await?;
        sqlx::query(
            "INSERT INTO audit_events\
             (id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,\
             purpose,created_at,authority_json) \
             VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,1,$4,$7,$8)",
        )
        .bind(key)
        .bind(actor.user_id.as_str())
        .bind(actor.assignment_id.as_str())
        .bind(operation)
        .bind(record_type)
        .bind(record_id)
        .bind(now)
        .bind(actor.authority_json())
        .execute(&mut *self.connection)
        .await?;
        sqlx::query(
            "INSERT INTO outbox_events\
             (id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,\
             payload_json,created_at) \
             VALUES(gen_random_uuid()::text,$1,$2,$3,$4,1,$5,$6)",
        )
        .bind(key)
        .bind(operation)
        .bind(record_type)
        .bind(record_id)
        .bind(outbox_payload.to_string())
        .bind(now)
        .execute(&mut *self.connection)
        .await?;
        Ok(())
    }

    async fn clear_work(&mut self, company_id: &str, user_id: &str, now: i64) -> Result<(), Error> {
        sqlx::query(
            "UPDATE active_work_contexts SET assignment_id=NULL,assignment_version=NULL,\
             revision=revision+1,updated_at=$3 WHERE company_id=$1 AND user_id=$2",
        )
        .bind(company_id)
        .bind(user_id)
        .bind(now)
        .execute(&mut *self.connection)
        .await?;
        Ok(())
    }
}

impl UserAccessRepository for PgUserAccess<'_> {
    type Error = Error;

    fn current_authority<'a>(
        &'a mut self,
        actor: &'a UserAccessActor,
        now: i64,
    ) -> UserAccessFuture<'a, bool, Self::Error> {
        Box::pin(async move { self.current(actor, now).await })
    }

    fn digest<'a>(&'a mut self, value: &'a str) -> UserAccessFuture<'a, String, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Ok(
                sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
                    .bind(value)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> UserAccessFuture<'a, Option<crate::domain::user_access::ReceiptSnapshot>, Self::Error>
    {
        Box::pin(async move {
            self.ready().await?;
            if self.platform {
                let row = sqlx::query(
                    "SELECT request_hash,result,actor_id FROM iam_receipts WHERE id=$1",
                )
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await?;
                let snapshot = row
                    .map(|row| {
                        let envelope: Value = row.try_get("result")?;
                        let Some(operation) = envelope["operation"].as_str() else {
                            return Ok::<_, sqlx::Error>(None);
                        };
                        let Some(record_id) = envelope["recordId"].as_str() else {
                            return Ok(None);
                        };
                        let Some(result) = envelope.get("result") else {
                            return Ok(None);
                        };
                        Ok(Some(crate::domain::user_access::ReceiptSnapshot {
                            request_hash: row.try_get("request_hash")?,
                            result_json: Some(result.to_string()),
                            operation: operation.to_owned(),
                            actor_id: row.try_get("actor_id")?,
                            record_id: record_id.to_owned(),
                            authority_json: envelope["authority"].to_string(),
                        }))
                    })
                    .transpose()?;
                return Ok(snapshot.flatten());
            }
            let row = sqlx::query(
                "SELECT request_hash,result_json,operation,actor_id,record_id,authority_json \
                 FROM command_receipts WHERE command_id=$1",
            )
            .bind(key)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(crate::domain::user_access::ReceiptSnapshot {
                    request_hash: row.try_get("request_hash")?,
                    result_json: row.try_get::<Option<String>, _>("result_json")?,
                    operation: row.try_get("operation")?,
                    actor_id: row.try_get("actor_id")?,
                    record_id: row.try_get("record_id")?,
                    authority_json: row
                        .try_get::<Option<String>, _>("authority_json")?
                        .unwrap_or_default(),
                })
            })
            .transpose()
        })
    }

    fn grant_roles_for_update<'a>(
        &'a mut self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> UserAccessFuture<'a, Vec<String>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let rows = sqlx::query(
                "SELECT role FROM assignments WHERE user_id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(user_id)
            .bind(company_id)
            .fetch_all(&mut *self.connection)
            .await?;
            rows.into_iter()
                .map(|row| row.try_get::<String, _>("role"))
                .collect::<Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }

    fn member_for_update<'a>(
        &'a mut self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> UserAccessFuture<'a, Option<MemberLockRow>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT version::bigint version,login_policy FROM iam_members \
                 WHERE company_id=$1 AND user_id=$2 FOR UPDATE",
            )
            .bind(company_id)
            .bind(user_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, Error>(MemberLockRow {
                    version: row.try_get("version")?,
                    login_policy: row.try_get("login_policy")?,
                })
            })
            .transpose()
        })
    }

    fn suspended_member_exists<'a>(
        &'a mut self,
        company_id: &'a str,
        user_id: &'a str,
        version: i64,
    ) -> UserAccessFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM iam_members WHERE company_id=$1 AND user_id=$2 \
                 AND status='suspended' AND version=$3)",
            )
            .bind(company_id)
            .bind(user_id)
            .bind(version)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn user_assignment_exists<'a>(
        &'a mut self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> UserAccessFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM assignments WHERE user_id=$1 AND company_id=$2)",
            )
            .bind(user_id)
            .bind(company_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn commit_suspend<'a>(
        &'a mut self,
        actor: &'a UserAccessActor,
        key: &'a str,
        plan: &'a SuspendPlan,
        request_hash: &'a str,
    ) -> UserAccessFuture<'a, Value, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            self.lock_command(key).await?;
            sqlx::query(
                "INSERT INTO iam_members(company_id,user_id,principal_id,status) \
                 VALUES($1,$2,$3,'suspended') \
                 ON CONFLICT(company_id,user_id) DO UPDATE SET status='suspended',version=iam_members.version+1",
            )
            .bind(&plan.company_id)
            .bind(&plan.user_id)
            .bind(format!("local:{}", plan.user_id))
            .execute(&mut *self.connection)
            .await?;
            self.clear_work(&plan.company_id, &plan.user_id, plan.now)
                .await?;
            let result = json!({"suspended": true});
            let authority: Value =
                serde_json::from_str(&actor.authority_json()).map_err(|_| readback_invalid())?;
            self.effects(UserAccessEffects {
                actor,
                key,
                operation: SUSPEND_OPERATION,
                record_type: "iam_member",
                record_id: &plan.user_id,
                result: &result,
                evidence: json!({
                    "input": {"userId": plan.user_id, "expectedVersion": plan.expected_version, "reason": plan.reason},
                    "result": result,
                    "authority": authority,
                }),
                outbox_payload: json!({"userId": plan.user_id, "companyId": plan.company_id, "status": "suspended"}),
                now: plan.now,
                request_hash,
            })
            .await?;
            let status: Option<String> = sqlx::query_scalar(
                "SELECT status FROM iam_members WHERE company_id=$1 AND user_id=$2",
            )
            .bind(&plan.company_id)
            .bind(&plan.user_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            if status.as_deref() != Some("suspended") {
                return Err(readback_invalid().into());
            }
            Ok(result)
        })
    }

    fn commit_restore<'a>(
        &'a mut self,
        actor: &'a UserAccessActor,
        key: &'a str,
        plan: &'a RestorePlan,
        request_hash: &'a str,
    ) -> UserAccessFuture<'a, Value, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            self.lock_command(key).await?;
            let created_person = actor
                .person_id
                .as_deref()
                .unwrap_or_else(|| actor.user_id.as_str());
            let inserted = sqlx::query(
                "INSERT INTO iam_reviews\
                 (id,company_id,kind,payload,created_by,created_person,created_at,reason) \
                 VALUES($1,$2,$3,$4::jsonb,$5,$6,$7,$8) ON CONFLICT DO NOTHING",
            )
            .bind(&plan.review_id)
            .bind(&plan.company_id)
            .bind(RESTORE_REVIEW_KIND)
            .bind(plan.payload(actor).to_string())
            .bind(actor.user_id.as_str())
            .bind(created_person)
            .bind(plan.now)
            .bind(&plan.reason)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if inserted != 1 {
                return Err(readback_invalid().into());
            }
            let result = plan.result();
            let authority: Value =
                serde_json::from_str(&actor.authority_json()).map_err(|_| readback_invalid())?;
            self.effects(UserAccessEffects {
                actor,
                key,
                operation: RESTORE_OPERATION,
                record_type: "iam_review",
                record_id: &plan.review_id,
                result: &result,
                evidence: json!({
                    "input": {"userId": plan.user_id, "expectedVersion": plan.version, "reason": plan.reason},
                    "result": result,
                    "authority": authority,
                }),
                outbox_payload: json!({"reviewId": plan.review_id, "kind": RESTORE_REVIEW_KIND, "status": "pending"}),
                now: plan.now,
                request_hash,
            })
            .await?;
            Ok(result)
        })
    }

    fn commit_sessions<'a>(
        &'a mut self,
        actor: &'a UserAccessActor,
        key: &'a str,
        plan: &'a SessionsPlan,
        request_hash: &'a str,
    ) -> UserAccessFuture<'a, Value, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            self.lock_command(key).await?;
            for session_id in &plan.session_ids {
                sqlx::query(
                    "INSERT INTO iam_revoked_sessions VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
                )
                .bind(session_id)
                .bind(&plan.company_id)
                .bind(&plan.user_id)
                .bind(plan.now)
                .execute(&mut *self.connection)
                .await?;
            }
            self.clear_work(&plan.company_id, &plan.user_id, plan.now)
                .await?;
            let result = plan.result();
            let authority: Value =
                serde_json::from_str(&actor.authority_json()).map_err(|_| readback_invalid())?;
            self.effects(UserAccessEffects {
                actor,
                key,
                operation: SESSIONS_OPERATION,
                record_type: "user",
                record_id: &plan.user_id,
                result: &result,
                evidence: json!({
                    "input": {"userId": plan.user_id},
                    "result": result,
                    "authority": authority,
                }),
                outbox_payload: json!({"userId": plan.user_id, "companyId": plan.company_id, "revoked": plan.session_ids.len()}),
                now: plan.now,
                request_hash,
            })
            .await?;
            Ok(result)
        })
    }
}

#[cfg(test)]
mod postgres_tests {
    use super::PgUserAccess;
    use crate::application::user_access::revoke_user_sessions;
    use crate::domain::user_access::UserAccessActor;
    use crate::people_fixture as fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::{
        AssignmentId, BusinessError, CommandKey, CompanyId, HoldingId, RecordId, UserId,
    };
    use serde_json::Value;

    const NOW: i64 = 500;

    fn actor() -> UserAccessActor {
        UserAccessActor {
            user_id: UserId::new("actor").unwrap(),
            session_id: RecordId::new("session-actor").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            assignment_id: AssignmentId::new("assignment-actor").unwrap(),
            scope_kind: "holding".into(),
            role: Some("it_admin".into()),
            role_revision: Some(99),
            assignment_version: Some(1),
            identity_version: Some(2),
            authority_revision: Some(9),
            permissions: vec!["iam.manage".into()],
            person_id: None,
            platform: false,
            emergency_until: None,
            expires_at: 1_000_000,
            fresh_mfa: true,
        }
    }

    fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            other => panic!("expected an owner business failure, got {other:?}"),
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','it_admin','IT administrator',true,99,'active'),\
             ('*','employee','Employee',true,1,'active') \
             ON CONFLICT(company_id,id) DO UPDATE SET published_revision=EXCLUDED.published_revision,status='active';\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','it_admin',99,'[\"iam.manage\"]','[]','[\"holding\"]','system',0),\
             ('*','employee',1,'[\"iam.self\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0) \
             ON CONFLICT(company_id,role_id,revision) DO NOTHING;\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','actor','local:actor',NULL,'active','local',2),\
             ('company','target','local:target',NULL,'active','local',1);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('assignment-actor','actor','it_admin','[]','company',NULL,0,1000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('assignment-target','target','employee','[\"collaboration\"]','company',NULL,0,1000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES \
             ('session-actor','actor','company','assignment-actor',1,9,1000000,0);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    async fn revoke(
        pool: &DatabasePool,
        actor: &UserAccessActor,
        key: &str,
    ) -> Result<Value, PgTransactionError<BusinessError>> {
        let mut tx = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let mut repository = PgUserAccess::new(&mut tx);
        let result = revoke_user_sessions(
            &mut repository,
            actor,
            &CommandKey::new(key).unwrap(),
            "target",
            &["session-target".to_owned()],
            NOW,
        )
        .await;
        match result {
            Ok(value) => {
                tx.commit().await.unwrap();
                Ok(value)
            }
            Err(error) => {
                tx.rollback().await.unwrap();
                Err(error)
            }
        }
    }

    #[tokio::test]
    #[ignore = "requires ERPX_TEST_ADMIN_URL for the isolated local PostgreSQL fixture"]
    async fn memberless_actor_passes_current_authority_while_suspended_stale_version_and_revoked_fail()
    {
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            sqlx::query("DELETE FROM iam_members WHERE company_id='company' AND user_id='actor'")
                .execute(pool.raw())
                .await
                .unwrap();
            let principal_active: bool =
                sqlx::query_scalar("SELECT iam_principal_active('actor','company',$1)")
                    .bind(NOW)
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            let role_allows: bool =
                sqlx::query_scalar("SELECT iam_role_allows('it_admin','company','iam.manage')")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            let session_row: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM active_work_contexts WHERE session_id='session-actor' \
                 AND company_id='company' AND assignment_id='assignment-actor' \
                 AND assignment_version=1 AND revision=9)",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            let member_status_active: bool = sqlx::query_scalar(
                "SELECT COALESCE(m.status,'active')='active' FROM assignments a \
                 LEFT JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id \
                 WHERE a.id='assignment-actor'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            let identity_version_matches: bool = sqlx::query_scalar(
                "SELECT (m.version=0) IS TRUE FROM assignments a \
                 LEFT JOIN iam_members m ON m.company_id=a.company_id AND m.user_id=a.user_id \
                 WHERE a.id='assignment-actor'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert!(
                principal_active && role_allows && session_row && member_status_active,
                "memberless fixture must pass every non-member-link conjunct"
            );
            assert!(!identity_version_matches);
            let memberless = UserAccessActor {
                identity_version: Some(0),
                ..actor()
            };
            assert!(
                revoke(&pool, &memberless, "user-access-key-1").await.is_ok(),
                "memberless legitimate assignment must pass current authority"
            );

            sqlx::query(
                "INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) \
                 VALUES('company','actor','local:actor','suspended','local',0)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                business(
                    revoke(&pool, &memberless, "user-access-key-2")
                        .await
                        .unwrap_err()
                )
                .code,
                "IAM_ACCESS_CHANGED"
            );

            sqlx::query("DELETE FROM iam_members WHERE company_id='company' AND user_id='actor'")
                .execute(pool.raw())
                .await
                .unwrap();
            let stale_session = UserAccessActor {
                authority_revision: Some(8),
                identity_version: Some(0),
                ..actor()
            };
            assert_eq!(
                business(
                    revoke(&pool, &stale_session, "user-access-key-3")
                        .await
                        .unwrap_err()
                )
                .code,
                "IAM_ACCESS_CHANGED"
            );

            sqlx::query(
                "INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) \
                 VALUES('company','actor','local:actor','active','local',2)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let version_mismatch = UserAccessActor {
                identity_version: Some(9),
                ..actor()
            };
            assert_eq!(
                business(
                    revoke(&pool, &version_mismatch, "user-access-key-4")
                        .await
                        .unwrap_err()
                )
                .code,
                "IAM_ACCESS_CHANGED"
            );

            sqlx::query(
                "INSERT INTO iam_revoked_sessions(session_id,company_id,user_id,revoked_at) \
                 VALUES('session-actor','company','actor',500)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                business(revoke(&pool, &actor(), "user-access-key-5").await.unwrap_err()).code,
                "IAM_ACCESS_CHANGED"
            );
        })
        .await;
    }
}
