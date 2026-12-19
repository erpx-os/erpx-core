use erpx_commercial_server::public::purchase_command_boundary::lock_company_purchase_advisory_sources;
use erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation;
use erpx_platform_administration_server::public::scheduled_release_sources::lock_scheduled_release_sources;
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

const QUEUED_AUTHORITY_LOCKS: &[&str] = &[
    "LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,iam_revoked_sessions,iam_emergency_sessions,active_work_contexts,iam_access_subjects,um_attributes,um_values,um_groups,um_memberships,um_policies,um_attachments,um_candidates IN SHARE MODE NOWAIT",
    "LOCK TABLE organization_nodes,authority_seats,organization_positions IN SHARE MODE NOWAIT",
    "LOCK TABLE hr_people,hr_engagements,people_access_cutoffs,people_lifecycle_cases,people_lifecycle_grants,people_package_revisions,people_applied_packages,people_provision_operations,people_provision_grants IN SHARE MODE NOWAIT",
];

#[derive(Clone, Copy)]
pub struct TalentAttachmentSources {
    pub scheduled_release: bool,
}

impl HoldingWorkSourcePreparation for TalentAttachmentSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(
            async move { lock_talent_attachment_sources(connection, self.scheduled_release).await },
        )
    }
}

pub async fn lock_talent_attachment_sources(
    connection: &mut PgConnection,
    scheduled_release: bool,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("TALENT_FILE_READ_TRANSACTION_REQUIRED").into());
    }
    lock_talent_purchase_first(connection).await?;
    lock_talent_settlement(connection).await?;
    lock_talent_sources_batch(connection).await?;
    lock_talent_queued_authority(connection).await?;
    if scheduled_release {
        lock_talent_scheduled(connection).await?;
    }
    Ok(())
}

pub async fn lock_talent_purchase_first(connection: &mut PgConnection) -> Result<(), Error> {
    lock(
        connection,
        "LOCK TABLE company_package_grants IN ROW EXCLUSIVE MODE NOWAIT",
    )
    .await
}

pub async fn lock_talent_settlement(connection: &mut PgConnection) -> Result<(), Error> {
    lock(
        connection,
        "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    )
    .await?;
    lock(
        connection,
        "LOCK TABLE company_package_history_rights IN SHARE MODE NOWAIT",
    )
    .await
}

pub async fn lock_talent_sources_batch(connection: &mut PgConnection) -> Result<(), Error> {
    let fence = erpx_talent_server::public::native_talent_read_sql::read_statement(
        "talent_rd_attachment_source_locks",
    )
    .ok_or_else(|| PersistenceError::new("TALENT_ATTACHMENT_LOCK_PLAN_UNAVAILABLE"))?;
    let statement = format!("{} NOWAIT", fence.sql);
    lock_owned(connection, &statement).await?;
    lock(
        connection,
        "LOCK TABLE hr_people,hr_engagements,hr_compensation_revisions,hr_pay_groups IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    )
    .await?;
    lock(
        connection,
        "LOCK TABLE attachment_links,attachment_sets,attachments,upload_intents,attachment_scan_attempts IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    )
    .await?;
    lock(
        connection,
        "LOCK TABLE iam_permissions IN SHARE MODE NOWAIT",
    )
    .await
}

pub async fn lock_talent_queued_authority(connection: &mut PgConnection) -> Result<(), Error> {
    for &statement in QUEUED_AUTHORITY_LOCKS {
        lock(connection, statement).await?;
    }
    Ok(())
}

pub async fn lock_talent_scheduled(connection: &mut PgConnection) -> Result<(), Error> {
    lock(
        connection,
        "LOCK TABLE company_feature_rollouts IN SHARE MODE NOWAIT",
    )
    .await?;
    lock_scheduled_release_sources(connection).await
}

pub async fn lock_talent_company_grants(
    connection: &mut PgConnection,
    company_id: &CompanyId,
) -> Result<(), Error> {
    lock_company_purchase_advisory_sources(connection, company_id).await
}

async fn lock(connection: &mut PgConnection, statement: &'static str) -> Result<(), Error> {
    sqlx::query(AssertSqlSafe(statement))
        .execute(connection)
        .await
        .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(())
}

async fn lock_owned(connection: &mut PgConnection, statement: &str) -> Result<(), Error> {
    sqlx::query(AssertSqlSafe(statement))
        .execute(connection)
        .await
        .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(())
}
