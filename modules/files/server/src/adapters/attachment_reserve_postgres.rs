//! PostgreSQL adapter for the generic attachment file reservation.
//!
//! Files-owned relations only (`attachment_sets`, `attachment_links`,
//! `upload_intents`, `attachment_events`, `attachment_storage_ledger`,
//! `beta_policy`), with the exact retained native statements:
//! `RD_FILES_SET_BY_ID`, `RD_FILES_UPLOAD_INTENT_LINK`,
//! `RD_FILES_SUPERSEDES_LINK`, `RD_FILES_DRAFT_LINK_COUNT`,
//! `RD_FILES_USED_STORAGE`, `RD_FILES_PENDING_STORAGE`, `RD_FILES_ADVISORY`,
//! `SR_004`, `SR_005`, `SR_006`, `SR_007` (catalogued in
//! `domain/files_wave1b.rs`). Owning-record read/write authority, intake
//! readiness and the Leave lock are composition ports supplied through
//! [`AttachmentCreateSetAuthority`] — the same authority binding the
//! create-set adapter uses; this adapter never opens, commits or retries a
//! transaction and refuses to run outside the caller's serializable unit.
use crate::adapters::attachment_create_set_postgres::AttachmentCreateSetAuthority;
use crate::adapters::attachment_create_set_use_cases::AttachmentIntakeReadiness;
use crate::adapters::attachment_reserve_use_cases::{
    AttachmentReservePorts, InsertDraftLinkFacts, InsertReservedEventFacts, InsertUploadIntentFacts,
};
use crate::domain::attachment_read::{AttachmentReader, AttachmentTarget, AttachmentTargetScope};
use crate::domain::attachment_reserve::{RecordedReservationRow, ReserveTargetSetRow};
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

async fn serializable_unit(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FILES_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FILES_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

const SET_COLUMNS: &str = "id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,max_files,state";

fn set_row(row: &sqlx::postgres::PgRow) -> Result<ReserveTargetSetRow, Error> {
    Ok(ReserveTargetSetRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        target_type: row.try_get("target_type")?,
        target_id: row.try_get("target_id")?,
        component_kind: row.try_get("component_kind")?,
        purpose_key: row.try_get("purpose_key")?,
        expected_target_version: row.try_get("expected_target_version")?,
        max_files: row.try_get("max_files")?,
        state: row.try_get("state")?,
    })
}

fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_SET_LOCKED",
        "The target file set changed while it was being reviewed.",
    )
    .into()
}

pub const MAX_STORAGE_POLICY_SNAPSHOT_ENTRIES: usize = 10_000;
pub const MAX_STORAGE_POLICY_COMPANY_ID_LEN: usize = 128;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct StoragePolicySnapshot {
    limits: std::collections::BTreeMap<String, Option<i64>>,
}

impl StoragePolicySnapshot {
    pub fn new(
        entries: Vec<(String, Option<i64>)>,
    ) -> Result<Self, BusinessError> {
        if entries.len() > MAX_STORAGE_POLICY_SNAPSHOT_ENTRIES {
            return Err(invalid_snapshot("snapshot exceeds the entry bound"));
        }
        let mut limits = std::collections::BTreeMap::new();
        for (company_id, storage_bytes) in entries {
            if company_id.is_empty()
                || company_id.len() > MAX_STORAGE_POLICY_COMPANY_ID_LEN
                || company_id.trim() != company_id
            {
                return Err(invalid_snapshot("snapshot company id is invalid"));
            }
            if storage_bytes.is_some_and(|bytes| bytes < 0) {
                return Err(invalid_snapshot("snapshot storage ceiling is invalid"));
            }
            if limits.insert(company_id, storage_bytes).is_some() {
                return Err(invalid_snapshot("snapshot company id is duplicated"));
            }
        }
        Ok(Self { limits })
    }

    pub fn limit(&self, company_id: &str) -> Option<i64> {
        self.limits.get(company_id).copied().unwrap_or(None)
    }

    pub fn contains_company(&self, company_id: &str) -> bool {
        self.limits.contains_key(company_id)
    }

    pub fn len(&self) -> usize {
        self.limits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.limits.is_empty()
    }
}

fn invalid_snapshot(detail: &'static str) -> BusinessError {
    BusinessError::invalid("STORAGE_POLICY_SNAPSHOT_INVALID", detail)
}

fn snapshot_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STORAGE_POLICY_SNAPSHOT_REQUIRED",
        "File storage policy is unavailable for this deployment.",
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum StorageLimitSource {
    MigrationBetaPolicy,
    Snapshot(StoragePolicySnapshot),
}

/// Files-owned PostgreSQL implementation of the reserve ports.
#[derive(Clone)]
pub struct PostgresAttachmentReserve<A> {
    authority: A,
    storage_limit_source: StorageLimitSource,
}
impl<A> PostgresAttachmentReserve<A> {
    pub fn new(authority: A) -> Self {
        Self {
            authority,
            storage_limit_source: StorageLimitSource::MigrationBetaPolicy,
        }
    }
    pub fn with_migration_beta_policy(authority: A) -> Self {
        Self::new(authority)
    }
    pub fn with_storage_policy_snapshot(
        authority: A,
        snapshot: StoragePolicySnapshot,
    ) -> Self {
        Self {
            authority,
            storage_limit_source: StorageLimitSource::Snapshot(snapshot),
        }
    }
    pub fn authority(&self) -> &A {
        &self.authority
    }

    fn require_snapshot_company(&self, company_id: &str) -> Result<(), Error> {
        match &self.storage_limit_source {
            StorageLimitSource::Snapshot(snapshot) if !snapshot.contains_company(company_id) => {
                Err(snapshot_required().into())
            }
            _ => Ok(()),
        }
    }
}

impl<A: AttachmentCreateSetAuthority> AttachmentReservePorts<PgConnection>
    for PostgresAttachmentReserve<A>
{
    fn authorize_read<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            self.authority.authorize_read(c, reader, target).await
        })
    }

    fn authorize_write<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
    ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            self.authority.authorize_write(c, reader, target).await
        })
    }

    fn lock_leave_mutation<'a>(
        &'a self,
        c: &'a mut PgConnection,
        reader: &'a AttachmentReader,
        target: &'a AttachmentTarget<'a>,
        expected_target_version: i64,
    ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            self.authority
                .lock_leave_mutation(c, reader, target, expected_target_version)
                .await
        })
    }

    fn intake_readiness<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        v2_enabled_effective: bool,
    ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
        self.authority.intake_readiness(v2_enabled_effective)
    }

    fn advisory_lock<'a>(
        &'a self,
        c: &'a mut PgConnection,
        key: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_ADVISORY
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(key)
                .execute(&mut *c)
                .await?;
            Ok(())
        })
    }

    fn legacy_writer_guard<'a>(
        &'a self,
        c: &'a mut PgConnection,
        set_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            sqlx::query_scalar::<_, bool>("SELECT erpx_files_assert_legacy_writer('set',$1)")
                .bind(set_id)
                .fetch_one(&mut *c)
                .await
                .map(|_| ())
                .map_err(|error| {
                    if error.as_database_error().and_then(|db| db.constraint())
                        == Some("field_file_native_writer")
                    {
                        PgTransactionError::Business(BusinessError::new(
                            FailureKind::Unavailable,
                            "FIELD_FILES_NATIVE_REQUIRED",
                            "The native Field file service is required.",
                        ))
                    } else {
                        error.into()
                    }
                })
        })
    }

    fn read_set_by_id<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        id: &'a str,
    ) -> PgWorkFuture<'a, Option<ReserveTargetSetRow>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_SET_BY_ID
            let sql =
                format!("SELECT {SET_COLUMNS} FROM attachment_sets WHERE id=$1 AND company_id=$2");
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await?;
            row.as_ref().map(set_row).transpose()
        })
    }

    fn read_recorded<'a>(
        &'a self,
        c: &'a mut PgConnection,
        token: &'a str,
        company_id: &'a str,
        user_id: &'a str,
    ) -> PgWorkFuture<'a, Option<RecordedReservationRow>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_UPLOAD_INTENT_LINK
            let row = sqlx::query(
                "SELECT u.attachment_set_id,u.attachment_link_id,u.original_name,u.media_type,\
                 u.declared_bytes,u.expires_at,l.caption,l.supersedes_link_id \
                 FROM upload_intents u JOIN attachment_links l ON l.id=u.attachment_link_id \
                 WHERE u.id=$1 AND u.company_id=$2 AND u.created_by=$3",
            )
            .bind(token)
            .bind(company_id)
            .bind(user_id)
            .fetch_optional(&mut *c)
            .await?;
            match row {
                Some(row) => Ok(Some(RecordedReservationRow {
                    attachment_set_id: row.try_get("attachment_set_id")?,
                    attachment_link_id: row.try_get("attachment_link_id")?,
                    original_name: row.try_get("original_name")?,
                    media_type: row.try_get("media_type")?,
                    declared_bytes: row.try_get("declared_bytes")?,
                    expires_at: row.try_get("expires_at")?,
                    caption: row.try_get("caption")?,
                    supersedes_link_id: row.try_get("supersedes_link_id")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn supersedes_prior_exists<'a>(
        &'a self,
        c: &'a mut PgConnection,
        supersedes_link_id: &'a str,
        company_id: &'a str,
        target_type: &'a str,
        target_id: &'a str,
        purpose_key: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_SUPERSEDES_LINK
            let found: Option<String> = sqlx::query_scalar(
                "SELECT l.id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id \
                 WHERE l.id=$1 AND l.state='bound' AND s.company_id=$2 AND s.target_type=$3 \
                 AND s.target_id=$4 AND s.purpose_key=$5",
            )
            .bind(supersedes_link_id)
            .bind(company_id)
            .bind(target_type)
            .bind(target_id)
            .bind(purpose_key)
            .fetch_optional(&mut *c)
            .await?;
            Ok(found.is_some())
        })
    }

    fn draft_link_count<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        set_id: &'a str,
    ) -> PgWorkFuture<'a, i64, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_DRAFT_LINK_COUNT
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id \
                 WHERE l.set_id=$1 AND s.company_id=$2 AND l.state IN ('draft','bound')",
            )
            .bind(set_id)
            .bind(company_id)
            .fetch_one(&mut *c)
            .await?;
            Ok(count)
        })
    }

    fn used_storage<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, i64, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_USED_STORAGE
            let used: i64 = sqlx::query_scalar(
                "SELECT COALESCE(sum(bytes),0)::bigint FROM attachment_storage_ledger \
                 WHERE company_id=$1 AND state IN ('reserved','stored')",
            )
            .bind(company_id)
            .fetch_one(&mut *c)
            .await?;
            Ok(used)
        })
    }

    fn pending_storage<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, i64, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // RD_FILES_PENDING_STORAGE
            let pending: i64 = sqlx::query_scalar(
                "SELECT COALESCE(sum(declared_bytes),0)::bigint FROM upload_intents \
                 WHERE company_id=$1 AND status='pending' AND expires_at>$2",
            )
            .bind(company_id)
            .bind(now)
            .fetch_one(&mut *c)
            .await?;
            Ok(pending)
        })
    }

    fn storage_limit<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<i64>, BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            match &self.storage_limit_source {
                StorageLimitSource::Snapshot(snapshot) => {
                    self.require_snapshot_company(company_id)?;
                    Ok(snapshot.limit(company_id))
                }
                StorageLimitSource::MigrationBetaPolicy => {
                    let limit: Option<i64> = sqlx::query_scalar(
                        "SELECT storage_bytes FROM beta_policy WHERE company_id=$1",
                    )
                    .bind(company_id)
                    .fetch_optional(&mut *c)
                    .await?;
                    Ok(limit)
                }
            }
        })
    }

    fn insert_draft_link<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a InsertDraftLinkFacts<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // SR_004
            let written = sqlx::query(
                "INSERT INTO attachment_links(id,set_id,caption,state,supersedes_link_id,created_by,created_at,expires_at) \
                 VALUES($1,$2,$3,'draft',$4,$5,$6,$7)",
            )
            .bind(facts.id)
            .bind(facts.set_id)
            .bind(facts.caption)
            .bind(facts.supersedes_link_id)
            .bind(facts.user_id)
            .bind(facts.now)
            .bind(facts.expires_at)
            .execute(&mut *c)
            .await?;
            if written.rows_affected() != 1 {
                return Err(changed());
            }
            Ok(())
        })
    }

    fn insert_upload_intent<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a InsertUploadIntentFacts<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            self.require_snapshot_company(facts.company_id)?;
            // SR_005
            let written = sqlx::query(
                "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at,owner_version,attachment_set_id,attachment_link_id,company_id,quarantine_key) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,'pending',$9,$10,$11,$11,$12,$13,$14,$15,$8)",
            )
            .bind(facts.token)
            .bind(facts.target_type)
            .bind(facts.target_id)
            .bind(facts.purpose_key)
            .bind(facts.filename)
            .bind(facts.media_type)
            .bind(facts.bytes)
            .bind(facts.object_key)
            .bind(facts.user_id)
            .bind(facts.reserve_expires)
            .bind(facts.now)
            .bind(facts.expected_target_version)
            .bind(facts.set_id)
            .bind(facts.link_id)
            .bind(facts.company_id)
            .execute(&mut *c)
            .await?;
            if written.rows_affected() != 1 {
                return Err(changed());
            }
            Ok(())
        })
    }

    fn bind_link_intent<'a>(
        &'a self,
        c: &'a mut PgConnection,
        token: &'a str,
        link_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            // SR_006
            let written =
                sqlx::query("UPDATE attachment_links SET upload_intent_id=$1 WHERE id=$2")
                    .bind(token)
                    .bind(link_id)
                    .execute(&mut *c)
                    .await?;
            if written.rows_affected() != 1 {
                return Err(changed());
            }
            Ok(())
        })
    }

    fn insert_reserved_event<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a InsertReservedEventFacts<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            serializable_unit(c).await?;
            self.require_snapshot_company(facts.company_id)?;
            // SR_007; the event id is `attachment-event-` + a fresh UUID,
            // as the retained identifier source minted it.
            let event_id = format!("attachment-event-{}", uuid::Uuid::new_v4());
            let written = sqlx::query(
                "INSERT INTO attachment_events(id,company_id,link_id,set_id,actor_id,action,details_json,created_at) \
                 VALUES($1,$2,$3,$4,$5,'file.reserved',$6,$7)",
            )
            .bind(&event_id)
            .bind(facts.company_id)
            .bind(facts.link_id)
            .bind(facts.set_id)
            .bind(facts.user_id)
            .bind(facts.details_json)
            .bind(facts.now)
            .execute(&mut *c)
            .await?;
            if written.rows_affected() != 1 {
                return Err(changed());
            }
            Ok(())
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct StubAuthority {
        calls: Arc<Mutex<usize>>,
    }

    fn scope() -> AttachmentTargetScope {
        AttachmentTargetScope {
            company_id: CompanyId::new("co-1").unwrap(),
            branch_id: None,
            department_id: None,
            version: 3,
        }
    }

    impl AttachmentCreateSetAuthority for StubAuthority {
        fn authorize_read<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a AttachmentReader,
            _: &'a AttachmentTarget<'a>,
        ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            Box::pin(async move { Ok(scope()) })
        }

        fn authorize_write<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a AttachmentReader,
            _: &'a AttachmentTarget<'a>,
        ) -> PgWorkFuture<'a, AttachmentTargetScope, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            Box::pin(async move { Ok(scope()) })
        }

        fn lock_leave_mutation<'a>(
            &'a self,
            _: &'a mut PgConnection,
            _: &'a AttachmentReader,
            _: &'a AttachmentTarget<'a>,
            _: i64,
        ) -> PgWorkFuture<'a, Option<AttachmentTargetScope>, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            Box::pin(async move { Ok(Some(scope())) })
        }

        fn intake_readiness<'a>(
            &'a self,
            v2_enabled_effective: bool,
        ) -> PgWorkFuture<'a, AttachmentIntakeReadiness, BusinessError> {
            Box::pin(async move {
                Ok(AttachmentIntakeReadiness {
                    enabled: v2_enabled_effective,
                    ready: true,
                    preview_ready: true,
                })
            })
        }
    }

    fn code(error: &Error) -> &str {
        match error {
            Error::Persistence(error) => error.code,
            Error::Business(_) => "BUSINESS",
        }
    }

    #[tokio::test]
    async fn delegated_authority_requires_the_serializable_unit() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = StubAuthority::default();
            let calls = stub.calls.clone();
            let ports = PostgresAttachmentReserve::new(stub);
            let reader = AttachmentReader::new(
                "user-1",
                CompanyId::new("co-1").unwrap(),
                None,
                None,
                9_999_999_999_999,
            )
            .unwrap();
            let target = AttachmentTarget {
                target_type: "employee_request",
                target_id: "req-1",
                purpose_key: "request_evidence",
                component_kind: "record",
            };
            let txless = ports
                .authorize_read(&mut connection, &reader, &target)
                .await
                .unwrap_err();
            assert_eq!(code(&txless), "FILES_TRANSACTION_REQUIRED");
            let mut tx = (&mut *connection).begin().await.unwrap();
            let read_committed = ports
                .authorize_write(&mut tx, &reader, &target)
                .await
                .unwrap_err();
            assert_eq!(code(&read_committed), "FILES_SERIALIZABLE_REQUIRED");
            tx.rollback().await.unwrap();
            let mut tx = (&mut *connection)
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            ports
                .authorize_read(&mut tx, &reader, &target)
                .await
                .unwrap();
            ports
                .lock_leave_mutation(&mut tx, &reader, &target, 3)
                .await
                .unwrap();
            assert_eq!(*calls.lock().unwrap(), 2);
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn storage_sums_decode_as_bigint() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            sqlx::query(
                "CREATE TABLE attachment_storage_ledger(company_id TEXT,bytes BIGINT,state TEXT)",
            )
            .execute(&mut *connection)
            .await
            .unwrap();
            sqlx::query(
                "CREATE TABLE upload_intents(company_id TEXT,declared_bytes BIGINT,status TEXT,expires_at BIGINT)",
            )
            .execute(&mut *connection)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO attachment_storage_ledger \
                 VALUES('co-1',100,'reserved'),('co-1',50,'stored'),\
                 ('co-1',999,'released'),('co-2',777,'reserved')",
            )
            .execute(&mut *connection)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO upload_intents \
                 VALUES('co-1',30,'pending',2000),('co-1',999,'pending',5),\
                 ('co-1',888,'done',2000),('co-2',666,'pending',2000)",
            )
            .execute(&mut *connection)
            .await
            .unwrap();
            let ports = PostgresAttachmentReserve::new(StubAuthority::default());
            let mut tx = (&mut *connection)
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            assert_eq!(ports.used_storage(&mut tx, "co-1").await.unwrap(), 150);
            assert_eq!(
                ports.pending_storage(&mut tx, "co-1", 1000).await.unwrap(),
                30
            );
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[test]
    fn snapshot_rejects_negative_duplicate_and_oversized_entries() {
        assert_eq!(
            StoragePolicySnapshot::new(vec![("co-1".to_owned(), Some(-1))]).unwrap_err().code,
            "STORAGE_POLICY_SNAPSHOT_INVALID"
        );
        assert_eq!(
            StoragePolicySnapshot::new(vec![
                ("co-1".to_owned(), Some(1)),
                ("co-1".to_owned(), Some(2)),
            ])
            .unwrap_err()
            .code,
            "STORAGE_POLICY_SNAPSHOT_INVALID"
        );
        assert_eq!(
            StoragePolicySnapshot::new(vec![(" co-1".to_owned(), Some(1))])
                .unwrap_err()
                .code,
            "STORAGE_POLICY_SNAPSHOT_INVALID"
        );
        let snapshot = StoragePolicySnapshot::new(vec![
            ("co-1".to_owned(), Some(0)),
            ("co-unlimited".to_owned(), None),
        ])
        .unwrap();
        assert_eq!(snapshot.limit("co-1"), Some(0));
        assert_eq!(snapshot.limit("co-unlimited"), None);
        assert_eq!(snapshot.limit("co-absent"), None);
        assert!(snapshot.contains_company("co-1"));
        assert!(snapshot.contains_company("co-unlimited"));
        assert!(!snapshot.contains_company("co-absent"));
        assert_eq!(snapshot.len(), 2);
        let ports = PostgresAttachmentReserve::with_storage_policy_snapshot(
            StubAuthority::default(),
            snapshot,
        );
        assert!(ports.require_snapshot_company("co-1").is_ok());
        assert!(ports.require_snapshot_company("co-unlimited").is_ok());
        match ports.require_snapshot_company("co-absent") {
            Err(Error::Business(error)) => {
                assert_eq!(error.code, "STORAGE_POLICY_SNAPSHOT_REQUIRED")
            }
            _ => panic!("expected snapshot-required error"),
        }
    }

    #[tokio::test]
    async fn snapshot_storage_limit_needs_no_beta_policy_table() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let snapshot = StoragePolicySnapshot::new(vec![
                ("co-1".to_owned(), Some(5_000)),
                ("co-2".to_owned(), None),
                ("co-zero".to_owned(), Some(0)),
            ])
            .unwrap();
            let ports =
                PostgresAttachmentReserve::with_storage_policy_snapshot(
                    StubAuthority::default(),
                    snapshot,
                );
            let mut tx = (&mut *connection)
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            assert_eq!(
                ports.storage_limit(&mut tx, "co-1").await.unwrap(),
                Some(5_000)
            );
            assert_eq!(ports.storage_limit(&mut tx, "co-2").await.unwrap(), None);
            assert_eq!(ports.storage_limit(&mut tx, "co-zero").await.unwrap(), Some(0));
            match ports.storage_limit(&mut tx, "co-absent").await {
                Err(Error::Business(error)) => {
                    assert_eq!(error.code, "STORAGE_POLICY_SNAPSHOT_REQUIRED")
                }
                _ => panic!("expected snapshot-required error"),
            }
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn migration_storage_limit_reads_beta_policy() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            sqlx::query(
                "CREATE TABLE beta_policy(company_id TEXT PRIMARY KEY,storage_bytes BIGINT)",
            )
            .execute(&mut *connection)
            .await
            .unwrap();
            sqlx::query("INSERT INTO beta_policy VALUES('co-1',7000)")
                .execute(&mut *connection)
                .await
                .unwrap();
            let mut tx = (&mut *connection)
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let implicit =
                PostgresAttachmentReserve::new(StubAuthority::default());
            assert_eq!(
                implicit.storage_limit(&mut tx, "co-1").await.unwrap(),
                Some(7000)
            );
            assert_eq!(
                implicit.storage_limit(&mut tx, "co-absent").await.unwrap(),
                None
            );
            let explicit = PostgresAttachmentReserve::with_migration_beta_policy(
                StubAuthority::default(),
            );
            assert_eq!(
                explicit.storage_limit(&mut tx, "co-1").await.unwrap(),
                Some(7000)
            );
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn snapshot_writes_reject_absent_company() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(1, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let snapshot =
                StoragePolicySnapshot::new(vec![("co-1".to_owned(), Some(5_000))]).unwrap();
            let ports = PostgresAttachmentReserve::with_storage_policy_snapshot(
                StubAuthority::default(),
                snapshot,
            );
            let mut tx = (&mut *connection)
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let intent = InsertUploadIntentFacts {
                token: "token-1",
                target_type: "employee_request",
                target_id: "req-1",
                purpose_key: "request_evidence",
                filename: "evidence.txt",
                media_type: "text/plain",
                bytes: 10,
                object_key: "co-absent/quarantine/token-1/original",
                user_id: "user-1",
                reserve_expires: 2_000,
                now: 1_000,
                expected_target_version: 3,
                set_id: "set-1",
                link_id: "link-1",
                company_id: "co-absent",
            };
            match ports.insert_upload_intent(&mut tx, &intent).await {
                Err(Error::Business(error)) => {
                    assert_eq!(error.code, "STORAGE_POLICY_SNAPSHOT_REQUIRED")
                }
                _ => panic!("expected snapshot-required error"),
            }
            let event = InsertReservedEventFacts {
                company_id: "co-absent",
                link_id: "link-1",
                set_id: "set-1",
                user_id: "user-1",
                details_json: "{}",
                now: 1_000,
            };
            match ports.insert_reserved_event(&mut tx, &event).await {
                Err(Error::Business(error)) => {
                    assert_eq!(error.code, "STORAGE_POLICY_SNAPSHOT_REQUIRED")
                }
                _ => panic!("expected snapshot-required error"),
            }
            tx.rollback().await.unwrap();
        })
        .await;
    }
}
