//! Ordered source preparation for the same-unit Messaging attachment reader.

use erpx_collaboration_server::public::messaging_attachment_source::lock_messaging_attachment_owner_sources;
use erpx_commercial_server::public::purchase_command_boundary::lock_company_purchase_advisory_sources;
use erpx_platform_administration_server::public::{
    scheduled_engineering_sources::lock_scheduled_engineering_sources,
    scheduled_release_sources::lock_scheduled_release_sources,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

const FILE_AND_QUEUED_AUTHORITY_LOCKS: &[&str] = &[
    // Deferred access-audit effects share these Files relations with writers.
    "LOCK TABLE attachment_links,attachment_sets,attachments,upload_intents,attachment_scan_attempts IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    "LOCK TABLE iam_permissions IN SHARE MODE NOWAIT",
    "LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,iam_revoked_sessions,iam_emergency_sessions,active_work_contexts,iam_access_subjects,um_attributes,um_values,um_groups,um_memberships,um_policies,um_attachments,um_candidates IN SHARE MODE NOWAIT",
    "LOCK TABLE organization_nodes,authority_seats,organization_positions IN SHARE MODE NOWAIT",
    "LOCK TABLE hr_people,hr_engagements,people_access_cutoffs,people_lifecycle_cases,people_lifecycle_grants,people_package_revisions,people_applied_packages,people_provision_operations,people_provision_grants IN SHARE MODE NOWAIT",
];

/// Prepare only relation locks before any data snapshot on the Holding unit.
/// NOWAIT lets the transaction runner release earlier locks and retry the
/// complete unit. Keep Company-specific queries in the separate grant step.
pub async fn lock_messaging_attachment_sources(
    connection: &mut PgConnection,
    scheduled_release: bool,
) -> Result<(), Error> {
    lock_read_sources(connection, scheduled_release, true).await
}

pub(crate) async fn lock_messaging_team_create_sources(
    connection: &mut PgConnection,
    scheduled_release: bool,
) -> Result<(), Error> {
    lock_read_sources(connection, scheduled_release, false).await
}

async fn lock_read_sources(
    connection: &mut PgConnection,
    scheduled_release: bool,
    files: bool,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("MESSAGING_FILE_READ_TRANSACTION_REQUIRED").into());
    }

    // The combined lock covers the legacy ROW EXCLUSIVE fence and the
    // native history reader's SHARE fence without a concurrent lock upgrade.
    lock(
        connection,
        "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    )
    .await?;
    lock(
        connection,
        "LOCK TABLE company_package_history_rights IN SHARE MODE NOWAIT",
    )
    .await?;
    lock_messaging_attachment_owner_sources(connection).await?;
    if files {
        lock_private_file_authority_sources(connection).await?;
    } else {
        for &statement in &FILE_AND_QUEUED_AUTHORITY_LOCKS[1..] {
            lock(connection, statement).await?;
        }
    }
    if scheduled_release {
        lock(
            connection,
            "LOCK TABLE company_feature_rollouts IN SHARE MODE NOWAIT",
        )
        .await?;
        lock_scheduled_release_sources(connection).await?;
        lock_scheduled_engineering_sources(connection).await?;
        lock(
            connection,
            "LOCK TABLE company_business_acceptance,finance_charts,commerce_settings,pos_settings,pms_properties,hr_pay_groups IN SHARE MODE NOWAIT",
        )
        .await?;
    }
    Ok(())
}

/// Common private Files, denied-read, and queued-work authority relations.
pub(crate) async fn lock_private_file_authority_sources(
    connection: &mut PgConnection,
) -> Result<(), Error> {
    for &statement in FILE_AND_QUEUED_AUTHORITY_LOCKS {
        lock(connection, statement).await?;
    }
    Ok(())
}

/// After source preparation and current Company selection, acquire the
/// Company advisory lock followed by its grant rows on the same connection.
/// The SELECTs can establish the first snapshot.
pub async fn lock_messaging_attachment_company_grants(
    connection: &mut PgConnection,
    company_id: &CompanyId,
) -> Result<(), Error> {
    lock_company_purchase_advisory_sources(connection, company_id).await
}

async fn lock(connection: &mut PgConnection, statement: &'static str) -> Result<(), Error> {
    sqlx::query(statement)
        .execute(connection)
        .await
        .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(())
}
