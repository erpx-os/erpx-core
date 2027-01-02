//! sqlx execution for the directory-access writes: the retained
//! directory-person read (`people_payroll_rd_org_directory_person`),
//! lane-10 email/invitation-status reads, the assignment-version
//! read, IAM receipt reservation (`iam_receipts` + `iam_audit`) and
//! the retained `w_*` invitation/delivery statements (`?`
//! renumbered to `$n`). The IAM grant/revoke transactions and the
//! fresh-MFA Control read stay composition ports.

use super::application::{DirectoryFuture, DirectoryReads, DirectoryStore, Invitation};
use super::domain::{DirectoryActor, PersonFact, err, sha256_hex, unavailable};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

/// `people_payroll_rd_org_directory_person` (binds `[null, null,
/// personId, companyId, null, null, branchId, branchId, departmentId,
/// departmentId]` as called by `directoryPerson` without an
/// engagement selector).
pub const SQL_PERSON: &str = "SELECT p.*,e.id AS engagement_id,e.version AS engagement_version,e.branch_id,e.department_id,e.job_title,e.worker_type,e.employment_type,e.start_date,e.end_date,e.currency,e.status AS engagement_status,e.manager_person_id,e.pay_group_id,e.position_id,e.level_id,(SELECT name FROM staff_levels WHERE id=e.level_id) level_name,(SELECT level_number FROM staff_levels WHERE id=e.level_id) level_number FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p LEFT JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.id=(SELECT x.id FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) x WHERE x.person_id=p.id AND x.company_id=p.company_id AND x.worker_type='employee' AND ($1::text IS NULL OR x.id=$2) ORDER BY CASE WHEN x.status IN ('active','onboarding','suspended') THEN 0 ELSE 1 END,x.start_date DESC,x.id LIMIT 1) WHERE p.id=$3 AND p.company_id=$4 AND p.merged_into_id IS NULL AND e.worker_type='employee' AND ($5::text IS NULL OR e.id=$6) AND ($7::text IS NULL OR e.branch_id=$8) AND ($9::text IS NULL OR e.department_id=$10)";
/// Lane-10 `email_exists` (binds `[email]`).
pub const SQL_EMAIL_EXISTS: &str = "SELECT 1 FROM \"user\" WHERE lower(email)=lower($1)";
/// Lane-10 `invitation_status` (binds `[invitationId, holdingId, companyId, personId]`).
pub const SQL_INVITATION_STATUS: &str = "SELECT status FROM account_invitations WHERE id=$1 AND holding_id=$2 AND company_id=$3 AND person_id=$4";
/// `pc_assignment_version_by_company_user` (binds `[assignmentId, userId, companyId]`).
pub const SQL_ASSIGNMENT_VERSION: &str =
    "SELECT version FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3";
/// `pc_transaction_receipt` read (binds `[key]`).
pub const SQL_RECEIPT_READ: &str = "SELECT * FROM iam_receipts WHERE id=$1";
/// `pc_transaction_receipt_record` (binds `[key, companyId, actorId, digest, resultJson, now]`).
pub const SQL_RECEIPT_RECORD: &str = "INSERT INTO iam_receipts VALUES($1,$2,$3,$4,$5::jsonb,$6)";
/// `w_4db5f896c556` IAM audit (8 binds).
pub const SQL_IAM_AUDIT: &str = "INSERT INTO iam_audit VALUES($1,$2,$3,$4,$5,$6,$7::jsonb,$8)";
/// `w_49035caf9839` supersede pending invitations (binds `[holdingId, personId, invitationId]`).
pub const SQL_SUPERSEDE: &str = "UPDATE account_invitations SET status='revoked' WHERE holding_id=$1 AND person_id=$2 AND status='pending' AND id!=$3";
/// `invitation_delivery_cancel_superseded` (binds `[now, holdingId, personId, invitationId]`).
pub const SQL_CANCEL_SUPERSEDED: &str = "UPDATE account_invitation_delivery_jobs d SET state='cancelled',error='INVITATION_SUPERSEDED',lease_token=NULL,lease_until=NULL,updated_at=$1 FROM account_invitations i WHERE d.invitation_id=i.id AND i.holding_id=$2 AND i.person_id=$3 AND i.status='revoked' AND i.id!=$4 AND d.state!='sent'";
/// `w_a45387e378ed` invitation insert (15 binds).
pub const SQL_INVITATION_INSERT: &str = "INSERT INTO account_invitations(id,token_hash,holding_id,company_id,person_id,email,name,role,scope_kind,branch_id,created_by,assignment_id,expires_at,created_at,department_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15) ON CONFLICT(id) DO NOTHING";
/// `w_66d09ee20563` delivery job insert (7 binds).
pub const SQL_DELIVERY_INSERT: &str = "INSERT INTO account_invitation_delivery_jobs(id,invitation_id,holding_id,company_id,state,next_attempt_at,created_at,updated_at) VALUES($1,$2,$3,$4,'awaiting_approval',$5,$6,$7) ON CONFLICT(invitation_id) DO NOTHING";
/// `w_ab23e7e4dc0e` retry (binds `[now, now, invitationId, holdingId, companyId, invitationId, personId, now]`).
pub const SQL_RETRY: &str = "UPDATE account_invitation_delivery_jobs SET state='queued',attempts=0,next_attempt_at=$1,error=NULL,lease_token=NULL,lease_until=NULL,updated_at=$2 WHERE invitation_id=$3 AND holding_id=$4 AND company_id=$5 AND state='failed' AND EXISTS(SELECT 1 FROM account_invitations WHERE id=$6 AND person_id=$7 AND status='pending' AND expires_at>$8) RETURNING id";
/// `w_8fa09e34f16f` revoke (binds `[invitationId, holdingId, companyId, personId]`).
pub const SQL_REVOKE_INVITATION: &str = "UPDATE account_invitations SET status='revoked' WHERE id=$1 AND holding_id=$2 AND company_id=$3 AND person_id=$4 AND status='pending' RETURNING id";
/// `w_7304093cba71` cancel delivery (binds `[now, invitationId]`).
pub const SQL_CANCEL_DELIVERY: &str = "UPDATE account_invitation_delivery_jobs SET state='cancelled',error='INVITATION_REVOKED',lease_token=NULL,lease_until=NULL,updated_at=$1 WHERE invitation_id=$2 AND state!='sent'";

pub const ALL_STATEMENTS: [&str; 10] = [
    SQL_PERSON,
    SQL_EMAIL_EXISTS,
    SQL_INVITATION_STATUS,
    SQL_ASSIGNMENT_VERSION,
    SQL_RECEIPT_READ,
    SQL_SUPERSEDE,
    SQL_CANCEL_SUPERSEDED,
    SQL_INVITATION_INSERT,
    SQL_DELIVERY_INSERT,
    SQL_RETRY,
];

type TxError = PgTransactionError<BusinessError>;

fn biz(error: BusinessError) -> TxError {
    PgTransactionError::Business(error)
}

fn map_tx(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn iam_conflict() -> BusinessError {
    err(
        FailureKind::Conflict,
        "IAM_CONFLICT",
        "Access changed. Refresh and review before retrying.".to_owned(),
    )
}

/// One Pg store implementing the directory reads and writes.
pub struct PgDirectoryAccess {
    pool: DatabasePool,
}

impl PgDirectoryAccess {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

fn person_fact(row: &sqlx::postgres::PgRow) -> Result<PersonFact, BusinessError> {
    Ok(PersonFact {
        id: row.try_get::<String, _>("id").map_err(|_| unavailable())?,
        user_id: row
            .try_get::<Option<String>, _>("user_id")
            .map_err(|_| unavailable())?,
        status: row
            .try_get::<String, _>("status")
            .map_err(|_| unavailable())?,
        engagement_status: row
            .try_get::<String, _>("engagement_status")
            .map_err(|_| unavailable())?,
        email: row
            .try_get::<Option<String>, _>("email")
            .map_err(|_| unavailable())?,
        legal_name: row
            .try_get::<String, _>("legal_name")
            .map_err(|_| unavailable())?,
        branch_id: row
            .try_get::<Option<String>, _>("branch_id")
            .map_err(|_| unavailable())?,
        department_id: row
            .try_get::<Option<String>, _>("department_id")
            .map_err(|_| unavailable())?,
    })
}

impl DirectoryReads for PgDirectoryAccess {
    fn person<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        person_id: &'a str,
    ) -> DirectoryFuture<'a, Option<PersonFact>> {
        let actor = actor.clone();
        let person_id = person_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_PERSON))
                .bind(Option::<String>::None)
                .bind(Option::<String>::None)
                .bind(person_id.as_str())
                .bind(&actor.company_id)
                .bind(Option::<String>::None)
                .bind(Option::<String>::None)
                .bind(actor.branch_id.clone())
                .bind(actor.branch_id.clone())
                .bind(actor.department_id.clone())
                .bind(actor.department_id.clone())
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.as_ref().map(person_fact).transpose()
        })
    }

    fn email_exists<'a>(
        &'a self,
        _actor: &'a DirectoryActor,
        email: &'a str,
    ) -> DirectoryFuture<'a, bool> {
        let email = email.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_EMAIL_EXISTS))
                .bind(email.as_str())
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn invitation_status<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        person_id: &'a str,
        invitation_id: &'a str,
    ) -> DirectoryFuture<'a, Option<String>> {
        let actor = actor.clone();
        let person_id = person_id.to_owned();
        let invitation_id = invitation_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_INVITATION_STATUS))
                .bind(invitation_id.as_str())
                .bind(actor.holding_id.as_str())
                .bind(&actor.company_id)
                .bind(person_id.as_str())
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(Some(
                    row.try_get::<String, _>("status")
                        .map_err(|_| unavailable())?,
                )),
                None => Ok(None),
            }
        })
    }

    fn assignment_version<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        user_id: Option<&'a str>,
        assignment_id: &'a str,
    ) -> DirectoryFuture<'a, Option<i64>> {
        let actor = actor.clone();
        let user_id = user_id.map(ToOwned::to_owned);
        let assignment_id = assignment_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_ASSIGNMENT_VERSION))
                .bind(assignment_id.as_str())
                .bind(user_id.as_deref())
                .bind(&actor.company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(Some(
                    row.try_get::<i64, _>("version")
                        .map_err(|_| unavailable())?,
                )),
                None => Ok(None),
            }
        })
    }
}

impl DirectoryStore for PgDirectoryAccess {
    fn reserve<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        key: &'a str,
        operation: &'a str,
        payload_json: &'a str,
        record_id: &'a str,
        now_ms: i64,
    ) -> DirectoryFuture<'a, ()> {
        let actor = actor.clone();
        let key = key.to_owned();
        let operation = operation.to_owned();
        let payload_json = payload_json.to_owned();
        let record_id = record_id.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            // Retained `iamCommand` digest is over the operation
            // payload; cross-system byte parity with TS receipts is
            // not claimed (see lane report).
            let digest = sha256_hex(&format!("{operation}:{payload_json}"));
            let result = serde_json::json!({"id": record_id}).to_string();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let key = key.clone();
                let operation = operation.clone();
                let payload_json = payload_json.clone();
                let digest = digest.clone();
                let result = result.clone();
                let record_id = record_id.clone();
                Box::pin(async move {
                    let prior = sqlx::query(sqlx::AssertSqlSafe(SQL_RECEIPT_READ))
                        .bind(key.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    if let Some(row) = &prior {
                        let stored: String = row
                            .try_get::<String, _>("request_hash")
                            .map_err(|_| biz(unavailable()))?;
                        if stored == digest {
                            return Ok(());
                        }
                        return Err(biz(iam_conflict()));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_RECEIPT_RECORD))
                        .bind(key.as_str())
                        .bind(&actor.company_id)
                        .bind(&actor.user_id)
                        .bind(digest.as_str())
                        .bind(result.as_str())
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let input: serde_json::Value =
                        serde_json::from_str(&payload_json).unwrap_or(serde_json::Value::Null);
                    let audit_payload = serde_json::json!({
                        "input": input,
                        "result": {"id": record_id},
                        "role": "",
                        "scope": actor.assignment_scope,
                        "roleRevision": serde_json::Value::Null,
                    })
                    .to_string();
                    sqlx::query(sqlx::AssertSqlSafe(SQL_IAM_AUDIT))
                        .bind(uuid::Uuid::new_v4().to_string())
                        .bind(&actor.company_id)
                        .bind(&actor.user_id)
                        .bind(&actor.assignment_id)
                        .bind(operation.as_str())
                        .bind(key.as_str())
                        .bind(audit_payload)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    Ok(())
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn store_invitation<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        invitation: &'a Invitation<'a>,
    ) -> DirectoryFuture<'a, ()> {
        let actor = actor.clone();
        let person = invitation.person.clone();
        let input = invitation.input.clone();
        let invitation_id = invitation.invitation_id.to_owned();
        let token_hash = invitation.token_hash.to_owned();
        let expiry = invitation.expiry;
        let now_ms = invitation.now_ms;
        let unit = self.unit();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let person = person.clone();
                let input = input.clone();
                let invitation_id = invitation_id.clone();
                let token_hash = token_hash.clone();
                Box::pin(async move {
                    sqlx::query(sqlx::AssertSqlSafe(SQL_SUPERSEDE))
                        .bind(actor.holding_id.as_str())
                        .bind(person.id.as_str())
                        .bind(invitation_id.as_str())
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_CANCEL_SUPERSEDED))
                        .bind(now_ms)
                        .bind(actor.holding_id.as_str())
                        .bind(person.id.as_str())
                        .bind(invitation_id.as_str())
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let role_json =
                        serde_json::json!({"role": input.role, "expires": expiry}).to_string();
                    sqlx::query(sqlx::AssertSqlSafe(SQL_INVITATION_INSERT))
                        .bind(invitation_id.as_str())
                        .bind(token_hash.as_str())
                        .bind(actor.holding_id.as_str())
                        .bind(&actor.company_id)
                        .bind(person.id.as_str())
                        .bind(person.email.as_deref())
                        .bind(person.legal_name.as_str())
                        .bind(role_json.as_str())
                        .bind(input.scope.as_str())
                        .bind(if input.scope != "holding" {
                            person.branch_id.as_deref()
                        } else {
                            None
                        })
                        .bind(&actor.user_id)
                        .bind(&actor.assignment_id)
                        .bind(now_ms + 48 * 3_600_000)
                        .bind(now_ms)
                        .bind(if input.scope == "department" {
                            person.department_id.as_deref()
                        } else {
                            None
                        })
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_DELIVERY_INSERT))
                        .bind(format!("account-invite-delivery-{invitation_id}"))
                        .bind(invitation_id.as_str())
                        .bind(actor.holding_id.as_str())
                        .bind(&actor.company_id)
                        .bind(now_ms)
                        .bind(now_ms)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    Ok(())
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn retry_delivery<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        person_id: &'a str,
        invitation_id: &'a str,
        now_ms: i64,
    ) -> DirectoryFuture<'a, bool> {
        let actor = actor.clone();
        let person_id = person_id.to_owned();
        let invitation_id = invitation_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_RETRY))
                .bind(now_ms)
                .bind(now_ms)
                .bind(invitation_id.as_str())
                .bind(actor.holding_id.as_str())
                .bind(&actor.company_id)
                .bind(invitation_id.as_str())
                .bind(person_id.as_str())
                .bind(now_ms)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn revoke_invitation_row<'a>(
        &'a self,
        actor: &'a DirectoryActor,
        person_id: &'a str,
        invitation_id: &'a str,
    ) -> DirectoryFuture<'a, bool> {
        let actor = actor.clone();
        let person_id = person_id.to_owned();
        let invitation_id = invitation_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REVOKE_INVITATION))
                .bind(invitation_id.as_str())
                .bind(actor.holding_id.as_str())
                .bind(&actor.company_id)
                .bind(person_id.as_str())
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn cancel_delivery<'a>(
        &'a self,
        invitation_id: &'a str,
        now_ms: i64,
    ) -> DirectoryFuture<'a, ()> {
        let invitation_id = invitation_id.to_owned();
        Box::pin(async move {
            sqlx::query(sqlx::AssertSqlSafe(SQL_CANCEL_DELIVERY))
                .bind(now_ms)
                .bind(invitation_id.as_str())
                .execute(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::domain::invalid;
    use super::*;

    #[test]
    fn statements_keep_retained_shape() {
        assert!(SQL_SUPERSEDE.contains("status='pending' AND id!="));
        assert!(SQL_INVITATION_INSERT.contains("ON CONFLICT(id) DO NOTHING"));
        assert!(SQL_RETRY.contains("state='failed'"));
        assert_eq!(ALL_STATEMENTS.len(), 10);
        let _ = invalid("X", "Y");
    }
}
