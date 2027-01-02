//! PostgreSQL owner-fact adapter for native Projects attachment targets.
//!
//! Reads only the Projects-owned project row. No attachment set, link, source,
//! event, scan or storage row is read or written here; Files owns that ledger.
use crate::attachment::application_project_attachment::{
    ProjectAttachmentCommandRepository, ProjectAttachmentFactsRepository, ProjectAttachmentFuture,
    ProjectAttachmentReceiptPlan, StoredProjectAttachmentReceipt,
};
use crate::attachment::domain_project_attachment::{
    ProjectAttachmentActor, ProjectAttachmentGrant, ProjectAttachmentTargetFacts,
    ProjectAttachmentTargetType, attachment_changed, attachment_invalid, attachment_not_found,
    authorize_read, authorize_staging, idempotency_conflict,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

fn serializable_checked(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("PROJECT_ATTACHMENT_TRANSACTION_REQUIRED").into());
    }
    Ok(())
}

fn read_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROJECT_ATTACHMENT_UNAVAILABLE",
        "The Project file source is temporarily unavailable.",
    )
}

/// The current Projects-owned authority for one already-authorized Project file
/// read. The version is the same current project version that the bind port
/// compares, so Files can derive the retained `bindable` status without reading
/// a Projects table itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectAttachmentReadAuthority {
    pub target_id: String,
    pub version: i64,
}

/// Authorize one Project attachment read on the caller's retained connection.
///
/// This is the small owner port the Files read layer invokes before reading set,
/// link, status or content facts. It reads no attachment table and never writes.
/// Outsiders and former members are hidden as not found, matching the retained
/// Files read path.
pub async fn authorize_project_attachment_read_with_connection(
    connection: &mut PgConnection,
    actor: &ProjectAttachmentActor,
    target_id: &str,
    now: TimestampMillis,
) -> Result<ProjectAttachmentReadAuthority, BusinessError> {
    if !connection.is_in_transaction() {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PROJECT_ATTACHMENT_TRANSACTION_REQUIRED",
            "A retained transaction is required to read Project files.",
        ));
    }
    actor.require_read(now)?;
    let target_id = RecordId::new(target_id).map_err(|_| attachment_not_found())?;
    let row: Option<(String, String, String, String, i64, bool, bool)> = sqlx::query_as(
        "SELECT p.company_id,p.id,p.owner_user_id,p.lifecycle_status,p.version,\
         iam_same_person(p.owner_user_id,$3,p.company_id) AS is_owner,\
         EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id \
           AND iam_same_person(m.user_id,$3,p.company_id)) AS is_member \
         FROM staff_projects p WHERE p.id=$1 AND p.company_id=$2",
    )
    .bind(target_id.as_str())
    .bind(actor.company_id.as_str())
    .bind(actor.user_id.as_str())
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| read_unavailable())?;
    let facts = row
        .map(
            |(
                company_id,
                target_id,
                owner_user_id,
                lifecycle_status,
                version,
                is_owner,
                is_member,
            )| ProjectAttachmentTargetFacts {
                company_id,
                target_id,
                owner_user_id,
                lifecycle_status,
                version,
                is_owner,
                is_member,
            },
        )
        .ok_or_else(attachment_not_found)?;
    authorize_read(actor, &facts, now)?;
    Ok(ProjectAttachmentReadAuthority {
        target_id: facts.target_id,
        version: facts.version,
    })
}

/// Authorize one Project attachment intake step on the caller's retained
/// connection. The Project row is locked so a concurrent bind or version step
/// cannot pass the exact expected-version check unseen. This reads the
/// Projects-owned row only; Files still owns the set/link/source ledger.
pub async fn authorize_project_attachment_stage_with_connection(
    connection: &mut PgConnection,
    actor: &ProjectAttachmentActor,
    target_id: &str,
    expected_version: i64,
    now: TimestampMillis,
) -> Result<ProjectAttachmentReadAuthority, BusinessError> {
    if !connection.is_in_transaction() {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PROJECT_ATTACHMENT_TRANSACTION_REQUIRED",
            "A retained transaction is required to stage Project files.",
        ));
    }
    actor.require_write(now)?;
    let target_id = RecordId::new(target_id).map_err(|_| attachment_not_found())?;
    let row: Option<(String, String, String, String, i64, bool)> = sqlx::query_as(
        "SELECT p.company_id,p.id,p.owner_user_id,p.lifecycle_status,p.version,\
         iam_same_person(p.owner_user_id,$3,p.company_id) AS is_owner \
         FROM staff_projects p WHERE p.id=$1 AND p.company_id=$2 \
         FOR UPDATE OF p",
    )
    .bind(target_id.as_str())
    .bind(actor.company_id.as_str())
    .bind(actor.user_id.as_str())
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| read_unavailable())?;
    let facts = row
        .map(
            |(company_id, target_id, owner_user_id, lifecycle_status, version, is_owner)| {
                ProjectAttachmentTargetFacts {
                    company_id,
                    target_id,
                    owner_user_id,
                    lifecycle_status,
                    version,
                    is_owner,
                    is_member: is_owner,
                }
            },
        )
        .ok_or_else(attachment_not_found)?;
    authorize_staging(actor, &facts, expected_version, now)?;
    Ok(ProjectAttachmentReadAuthority {
        target_id: facts.target_id,
        version: facts.version,
    })
}

fn next_version(grant: &ProjectAttachmentGrant, now: i64) -> Result<i64, BusinessError> {
    if grant.target_type != ProjectAttachmentTargetType::Project
        || grant.expected_version < 1
        || grant.actor_id.is_empty()
        || grant.company_id.as_str().is_empty()
        || grant.witness.is_empty()
        || RecordId::new(grant.target_id.as_str()).is_err()
        || !(0..=9_007_199_254_740_991).contains(&now)
    {
        return Err(attachment_invalid());
    }
    let witness: serde_json::Value =
        serde_json::from_str(&grant.witness).map_err(|_| attachment_changed())?;
    if witness
        != serde_json::json!({
            "companyId": grant.company_id.as_str(),
            "targetType": grant.target_type.as_str(),
            "targetId": grant.target_id,
            "ownerUserId": grant.actor_id,
            "lifecycleStatus": "active",
            "version": grant.expected_version,
        })
    {
        return Err(attachment_changed());
    }
    grant
        .expected_version
        .checked_add(1)
        .ok_or_else(attachment_changed)
}

pub async fn advance_project_attachment_target_with_connection(
    connection: &mut PgConnection,
    grant: &ProjectAttachmentGrant,
    now: i64,
) -> Result<i64, Error> {
    let next = next_version(grant, now)?;
    serializable_checked(&mut *connection)?;
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("PROJECT_ATTACHMENT_TRANSACTION_REQUIRED").into());
    }
    let version: Option<i64> = sqlx::query_scalar(
        "UPDATE staff_projects SET version=version+1,updated_at=$1 \
         WHERE id=$2 AND company_id=$3 AND version=$4 AND lifecycle_status='active' \
         AND iam_same_person(owner_user_id,$5,company_id) RETURNING version",
    )
    .bind(now)
    .bind(&grant.target_id)
    .bind(grant.company_id.as_str())
    .bind(grant.expected_version)
    .bind(&grant.actor_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(version) = version else {
        return Err(attachment_changed().into());
    };
    if version != next {
        return Err(attachment_changed().into());
    }
    Ok(version)
}

pub struct PgProjectAttachmentFacts<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgProjectAttachmentFacts<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

fn sql_error(error: sqlx::Error) -> Error {
    let conflict = error
        .as_database_error()
        .and_then(|database| database.code())
        .is_some_and(|code| code == "23505");
    if conflict {
        return idempotency_conflict().into();
    }
    error.into()
}

/// Projects-owned idempotency ledger. The caller's retained serializable unit
/// writes the receipt after the Files bind and project version step so a replay
/// can never bind twice or step the project version twice.
pub struct PgProjectAttachmentCommandReceipts<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgProjectAttachmentCommandReceipts<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    pub async fn stored_receipt(
        &mut self,
        key: &str,
    ) -> Result<Option<StoredProjectAttachmentReceipt>, Error> {
        serializable_checked(&mut *self.connection)?;
        sqlx::query_as::<_, (String, String, String, Option<String>)>(
            "SELECT operation,record_id,request_hash,result_json FROM command_receipts \
             WHERE command_id=$1",
        )
        .bind(key)
        .fetch_optional(&mut *self.connection)
        .await
        .map(|row| {
            row.map(|(operation, record_id, request_fingerprint, result_json)| {
                StoredProjectAttachmentReceipt {
                    operation,
                    record_id,
                    request_fingerprint,
                    result_json,
                }
            })
        })
        .map_err(Into::into)
    }

    pub async fn record_receipt(
        &mut self,
        plan: &ProjectAttachmentReceiptPlan,
    ) -> Result<(), Error> {
        serializable_checked(&mut *self.connection)?;
        let result_json = serde_json::to_string(&plan.receipt).map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "PROJECT_ATTACHMENT_RECEIPT_INVALID",
                "The Project file receipt could not be retained.",
            )
        })?;
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,\
             result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(&plan.key)
        .bind(&plan.operation)
        .bind(&plan.actor_id)
        .bind(&plan.request_fingerprint)
        .bind(&plan.set_id)
        .bind(result_json)
        .bind(plan.now)
        .bind(&plan.authority_json)
        .execute(&mut *self.connection)
        .await
        .map_err(sql_error)?;
        Ok(())
    }
}

impl ProjectAttachmentCommandRepository for PgProjectAttachmentCommandReceipts<'_> {
    type Error = Error;

    fn stored_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> ProjectAttachmentFuture<'a, Option<StoredProjectAttachmentReceipt>, Self::Error> {
        Box::pin(async move { PgProjectAttachmentCommandReceipts::stored_receipt(self, key).await })
    }

    fn record_receipt<'a>(
        &'a mut self,
        plan: &'a ProjectAttachmentReceiptPlan,
    ) -> ProjectAttachmentFuture<'a, (), Self::Error> {
        Box::pin(
            async move { PgProjectAttachmentCommandReceipts::record_receipt(self, plan).await },
        )
    }
}

impl ProjectAttachmentFactsRepository for PgProjectAttachmentFacts<'_> {
    type Error = Error;

    fn target<'a>(
        &'a mut self,
        company: &'a CompanyId,
        target_type: &'a str,
        target_id: &'a str,
        user_id: &'a str,
    ) -> ProjectAttachmentFuture<'a, Option<ProjectAttachmentTargetFacts>, Self::Error> {
        Box::pin(async move {
            serializable_checked(&mut *self.connection)?;
            if target_type != "project" {
                return Ok(None);
            }
            let row: Option<(String, String, String, String, i64, bool, bool)> = sqlx::query_as(
                "SELECT p.company_id,p.id,p.owner_user_id,p.lifecycle_status,p.version,\
                 iam_same_person(p.owner_user_id,$3,p.company_id) AS is_owner,\
                 EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id \
                   AND iam_same_person(m.user_id,$3,p.company_id)) AS is_member \
                 FROM staff_projects p \
                 WHERE p.id=$1 AND p.company_id=$2 \
                   AND (iam_same_person(p.owner_user_id,$3,p.company_id) \
                     OR EXISTS(SELECT 1 FROM staff_project_members m2 WHERE m2.project_id=p.id \
                       AND iam_same_person(m2.user_id,$3,p.company_id))) \
                 FOR UPDATE OF p",
            )
            .bind(target_id)
            .bind(company.as_str())
            .bind(user_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.map(
                |(
                    company_id,
                    target_id,
                    owner_user_id,
                    lifecycle_status,
                    version,
                    is_owner,
                    is_member,
                )| ProjectAttachmentTargetFacts {
                    company_id,
                    target_id,
                    owner_user_id,
                    lifecycle_status,
                    version,
                    is_owner,
                    is_member,
                },
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attachment::domain_project_attachment::{ProjectAttachmentPurpose, witness};

    fn grant() -> ProjectAttachmentGrant {
        ProjectAttachmentGrant {
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            target_type: ProjectAttachmentTargetType::Project,
            target_id: "project".into(),
            expected_version: 3,
            actor_id: "owner".into(),
            capability: "projects.wbs",
            purpose: ProjectAttachmentPurpose::NewWork,
            witness: witness(&ProjectAttachmentTargetFacts {
                company_id: "company".into(),
                target_id: "project".into(),
                owner_user_id: "owner".into(),
                lifecycle_status: "active".into(),
                version: 3,
                is_owner: true,
                is_member: true,
            }),
        }
    }

    #[test]
    fn valid_grant_steps_exactly_once() {
        assert_eq!(next_version(&grant(), 1_000).unwrap(), 4);
    }

    #[test]
    fn forged_grants_are_invalid() {
        let mut empty_witness = grant();
        empty_witness.witness.clear();
        assert_eq!(
            next_version(&empty_witness, 1_000).unwrap_err().code,
            "PROJECT_ATTACHMENT_INVALID"
        );
        let mut empty_actor = grant();
        empty_actor.actor_id.clear();
        assert_eq!(
            next_version(&empty_actor, 1_000).unwrap_err().code,
            "PROJECT_ATTACHMENT_INVALID"
        );
        let mut stale = grant();
        stale.expected_version = 0;
        assert_eq!(
            next_version(&stale, 1_000).unwrap_err().code,
            "PROJECT_ATTACHMENT_INVALID"
        );
        let mut forged_target = grant();
        forged_target.target_id.clear();
        assert_eq!(
            next_version(&forged_target, 1_000).unwrap_err().code,
            "PROJECT_ATTACHMENT_INVALID"
        );
        assert_eq!(
            next_version(&grant(), -1).unwrap_err().code,
            "PROJECT_ATTACHMENT_INVALID"
        );
    }

    #[test]
    fn version_overflow_is_changed() {
        let mut grant = grant();
        grant.expected_version = i64::MAX;
        grant.witness = witness(&ProjectAttachmentTargetFacts {
            version: i64::MAX,
            ..ProjectAttachmentTargetFacts {
                company_id: "company".into(),
                target_id: "project".into(),
                owner_user_id: "owner".into(),
                lifecycle_status: "active".into(),
                version: 3,
                is_owner: true,
                is_member: true,
            }
        });
        assert_eq!(
            next_version(&grant, 1_000).unwrap_err().code,
            "PROJECT_ATTACHMENT_CHANGED"
        );
    }

    #[test]
    fn mismatched_witness_is_changed() {
        let mut foreign_owner = grant();
        foreign_owner.witness = witness(&ProjectAttachmentTargetFacts {
            owner_user_id: "other".into(),
            ..ProjectAttachmentTargetFacts {
                company_id: "company".into(),
                target_id: "project".into(),
                owner_user_id: "owner".into(),
                lifecycle_status: "active".into(),
                version: 3,
                is_owner: true,
                is_member: true,
            }
        });
        assert_eq!(
            next_version(&foreign_owner, 1_000).unwrap_err().code,
            "PROJECT_ATTACHMENT_CHANGED"
        );
        let mut stale_version = grant();
        stale_version.witness = witness(&ProjectAttachmentTargetFacts {
            version: 2,
            ..ProjectAttachmentTargetFacts {
                company_id: "company".into(),
                target_id: "project".into(),
                owner_user_id: "owner".into(),
                lifecycle_status: "active".into(),
                version: 3,
                is_owner: true,
                is_member: true,
            }
        });
        assert_eq!(
            next_version(&stale_version, 1_000).unwrap_err().code,
            "PROJECT_ATTACHMENT_CHANGED"
        );
        let mut frozen = grant();
        frozen.witness = witness(&ProjectAttachmentTargetFacts {
            lifecycle_status: "closed".into(),
            ..ProjectAttachmentTargetFacts {
                company_id: "company".into(),
                target_id: "project".into(),
                owner_user_id: "owner".into(),
                lifecycle_status: "active".into(),
                version: 3,
                is_owner: true,
                is_member: true,
            }
        });
        assert_eq!(
            next_version(&frozen, 1_000).unwrap_err().code,
            "PROJECT_ATTACHMENT_CHANGED"
        );
        let mut malformed = grant();
        malformed.witness = "forged".into();
        assert_eq!(
            next_version(&malformed, 1_000).unwrap_err().code,
            "PROJECT_ATTACHMENT_CHANGED"
        );
    }
}
