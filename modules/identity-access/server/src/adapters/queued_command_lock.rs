//! Owner-local identity executor for the retained queued source
//! leases (`lockQueuedCommandAuthority` in
//! `adapters/queued-command-authority.ts`), in exact TS order:
//!
//! 1. Identity share locks (`PC_LOCK_QUEUED_AUTHORITY_SHARE`, plan
//!    [`SQL_LOCK_QUEUED_AUTHORITY_SHARE`]): `assignments, iam_roles,
//!    iam_role_revisions, iam_members, iam_identities,
//!    iam_connections, iam_revoked_sessions, iam_emergency_sessions,
//!    active_work_contexts, iam_access_subjects, um_attributes,
//!    um_values, um_groups, um_memberships, um_policies,
//!    um_attachments, um_candidates IN SHARE MODE`.
//! 2. Organization legacy-authority locks (registered plan
//!    `ORG_LOCK_LEGACY_AUTHORITY`, resolved through the Organization
//!    owner's public `lock_statement`):
//!    `organization_nodes, authority_seats, organization_positions
//!    IN SHARE MODE`.
//! 3. People queued-authority locks (registered plan
//!    `pp_lock_table_queued_authority`, resolved through the People
//!    owner's public `lock_statement`): `hr_people, hr_engagements,
//!    people_access_cutoffs, people_lifecycle_cases,
//!    people_lifecycle_grants, people_package_revisions,
//!    people_applied_packages, people_provision_operations,
//!    people_provision_grants IN SHARE MODE`.
//!
//! The caller owns the transaction and must retain these leases
//! before any owner snapshot (this fn only locks, per the TS
//! "cover inserted and changed authority sources before any owner
//! snapshot"). Outside an open transaction it fails loud with a
//! persistence error, per crate lock precedent — locks acquired in
//! autocommit would release immediately and silently void the
//! queued authority fences. Lock conflicts surface as the driver
//! error (the TS path likewise blocks until acquired).
use super::control_read_plan::SQL_LOCK_QUEUED_AUTHORITY_SHARE;
use erpx_organization_server::public::ORG_LOCK_LEGACY_AUTHORITY;
use erpx_organization_server::public::organization_owner_write::lock_statement as organization_lock_statement;
use erpx_people_payroll_server::public::native_command::lock_statement as people_lock_statement;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

/// Registered people-payroll queued-authority lock kind
/// (`PP_LOCK_TABLE_QUEUED_AUTHORITY` in the People lock registry;
/// only the resolver is exported publicly there).
const PEOPLE_QUEUED_AUTHORITY_LOCK: &str = "pp_lock_table_queued_authority";

fn plan_unavailable() -> Error {
    PersistenceError::new("QUEUED_AUTHORITY_LOCK_UNAVAILABLE").into()
}

/// Acquire every queued source lease on the caller's open
/// transaction, in retained TS order (identity share, organization,
/// people). Fails loud outside a transaction. The caller retains
/// the locks until its unit commits or rolls back, exactly as the
/// TS `lockQueuedCommandAuthority` leases cover the queued
/// authority re-reads that follow.
pub async fn lock_queued_command_authority(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("QUEUED_AUTHORITY_TRANSACTION_REQUIRED").into());
    }
    sqlx::query(sqlx::AssertSqlSafe(SQL_LOCK_QUEUED_AUTHORITY_SHARE))
        .execute(&mut *c)
        .await?;
    let organization =
        organization_lock_statement(ORG_LOCK_LEGACY_AUTHORITY).ok_or_else(plan_unavailable)?;
    sqlx::query(sqlx::AssertSqlSafe(organization.sql))
        .execute(&mut *c)
        .await?;
    let people =
        people_lock_statement(PEOPLE_QUEUED_AUTHORITY_LOCK).ok_or_else(plan_unavailable)?;
    sqlx::query(sqlx::AssertSqlSafe(people.sql))
        .execute(&mut *c)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people_fixture as fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    #[test]
    fn registered_plans_resolve_to_the_retained_table_sets() {
        // Identity share plan (verbatim registry text).
        assert!(
            SQL_LOCK_QUEUED_AUTHORITY_SHARE
                .starts_with("LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members")
        );
        assert!(SQL_LOCK_QUEUED_AUTHORITY_SHARE.ends_with("um_candidates IN SHARE MODE"));
        // Organization legacy-authority plan.
        let organization = organization_lock_statement(ORG_LOCK_LEGACY_AUTHORITY).unwrap();
        assert_eq!(organization.bind_count, 0);
        assert_eq!(
            organization.sql,
            "LOCK TABLE organization_nodes,authority_seats,organization_positions IN SHARE MODE"
        );
        // People queued-authority plan.
        let people = people_lock_statement(PEOPLE_QUEUED_AUTHORITY_LOCK).unwrap();
        assert_eq!(people.bind_count, 0);
        assert_eq!(
            people.sql,
            "LOCK TABLE hr_people,hr_engagements,people_access_cutoffs,people_lifecycle_cases,people_lifecycle_grants,people_package_revisions,people_applied_packages,people_provision_operations,people_provision_grants IN SHARE MODE"
        );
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
    }

    #[tokio::test]
    async fn queued_locks_require_transaction_and_cover_all_sources() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();

            // Outside a transaction the executor fails loud before
            // acquiring anything.
            match lock_queued_command_authority(&mut connection).await {
                Err(PgTransactionError::Persistence(error)) => {
                    assert_eq!(error.code, "QUEUED_AUTHORITY_TRANSACTION_REQUIRED");
                }
                other => panic!("expected persistence refusal, got {other:?}"),
            }

            // Inside a transaction all three retained lock groups are
            // held by this backend before any snapshot read.
            let mut tx = connection.begin().await.unwrap();
            lock_queued_command_authority(&mut tx).await.unwrap();
            let held: Vec<(Option<String>, Option<String>)> = sqlx::query_as(
                "SELECT relation::regclass::text, mode FROM pg_locks \
                 WHERE pid = pg_backend_pid() AND locktype = 'relation' AND granted",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            let held: Vec<(String, String)> = held
                .into_iter()
                .filter_map(|(relation, mode)| match (relation, mode) {
                    (Some(name), Some(mode)) => Some((name, mode)),
                    _ => None,
                })
                .collect();
            for table in [
                // Identity share group.
                "assignments",
                "iam_roles",
                "iam_role_revisions",
                "iam_members",
                "iam_identities",
                "iam_connections",
                "iam_revoked_sessions",
                "iam_emergency_sessions",
                "active_work_contexts",
                "iam_access_subjects",
                "um_attributes",
                "um_values",
                "um_groups",
                "um_memberships",
                "um_policies",
                "um_attachments",
                "um_candidates",
                // Organization group.
                "organization_nodes",
                "authority_seats",
                "organization_positions",
                // People group.
                "hr_people",
                "hr_engagements",
                "people_access_cutoffs",
                "people_lifecycle_cases",
                "people_lifecycle_grants",
                "people_package_revisions",
                "people_applied_packages",
                "people_provision_operations",
                "people_provision_grants",
            ] {
                assert!(
                    held.iter()
                        .any(|(name, mode)| name == table && mode == "ShareLock"),
                    "missing share lock for {table}: {held:?}"
                );
            }
            let mut second = pool.raw().acquire().await.unwrap();
            let mut second_tx = second.begin().await.unwrap();
            lock_queued_command_authority(&mut second_tx).await.unwrap();
            second_tx.rollback().await.unwrap();
            tx.rollback().await.unwrap();
        })
        .await;
    }
}
