//! Exact Staff Task linked Social post authority for the Staff Task Files
//! read unit.
//!
//! Composes the three owner gates on the caller's Holding transaction:
//! published-post audience assignments (Collaboration
//! `staff_task_post_audience_assignments`, including its fence that a
//! `pms_record`-linked post is admissible only under the selected
//! assignment), every linked `pms_record` source readable under a
//! candidate assignment (PMS `read_pms_social_linked_sources`), and
//! handover `staff_task`/`staff_project` sources
//! (`handover_sources_visible`). Purchased history and selected-actor
//! currency remain caller gates: the classifier port documents them as
//! "separate decisions made by the caller", and the Staff Task record
//! Work policy already applies the `work.social` history check.
//!
//! The caller owns the transaction and its source leases;
//! [`lock_staff_task_social_post_sources`] prepares the social, project
//! and PMS leases before the first data snapshot, in the TS order used
//! by the task-attachment read/purchase units.

use crate::staff_task_social_handover::handover_sources_visible;
use erpx_collaboration_server::public::staff_facts::staff_task_post_audience_assignments;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, RecordId, TimestampMillis, UserId,
};
use erpx_pms_server::public::record_source::read_pms_social_linked_sources;
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

/// TS `workTaskSocialSourceLocks` native statement
/// (`collaboration_lock_work_task_social_sources`).
pub const SOCIAL_SOURCE_LOCK: &str = "LOCK TABLE social_posts,social_comments,social_post_sources,social_post_revisions,social_task_origins IN SHARE ROW EXCLUSIVE MODE";
/// TS `workTaskSocialAudienceSourceLocks` native statement
/// (`collaboration_lock_work_task_social_audience`).
pub const AUDIENCE_LOCK: &str = "LOCK TABLE messaging_teams,messaging_team_members IN SHARE MODE";
/// TS `projectSocialSourceReadLocks` native statement
/// (`projects_lock_project_members_share`).
pub const PROJECT_LOCK: &str = "LOCK TABLE staff_projects,staff_project_members IN SHARE MODE";
/// TS `socialPmsSourceReadLocks` native statement (`pms_lock_social_sources`).
pub const PMS_LOCK: &str = "LOCK TABLE pms_records,pms_properties,pms_transfer_requests,pms_charge_corrections IN SHARE MODE";

const LOCKS: &[&str] = &[SOCIAL_SOURCE_LOCK, AUDIENCE_LOCK, PROJECT_LOCK, PMS_LOCK];

/// Lease the social/project/PMS sources before the first Holding snapshot.
/// The TS-exact statements are executed with a NOWAIT suffix (the
/// `supplier_bill_attachment_leases` pattern) so contention surfaces as
/// 55P03, which `pre_snapshot_lock_conflict` maps to the retryable
/// `PRE_SNAPSHOT_LOCK_CONTENDED` code instead of blocking.
pub async fn lock_staff_task_social_post_sources(
    connection: &mut PgConnection,
) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("STAFF_TASK_SOCIAL_POST_TRANSACTION_REQUIRED").into());
    }
    for statement in LOCKS {
        let nonblocking = format!("{statement} NOWAIT");
        sqlx::query(sqlx::AssertSqlSafe(nonblocking.as_str()))
            .execute(&mut *connection)
            .await
            .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    }
    Ok(())
}

/// The assignments under which the caller may treat this linked post as
/// visible: published and audience-admissible for `user` in `company`,
/// every linked PMS source readable under that assignment, and every
/// handover source readable by the user. An empty result is a denial,
/// never an error; Company/branch/department isolation is enforced by
/// the owner predicates, which bind `company` on every source query.
pub async fn staff_task_social_post_assignments(
    connection: &mut PgConnection,
    company: &CompanyId,
    user: &UserId,
    selected: &AssignmentId,
    post: &RecordId,
    now: TimestampMillis,
) -> Result<Vec<AssignmentId>, Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("STAFF_TASK_SOCIAL_POST_TRANSACTION_REQUIRED").into());
    }
    let candidates =
        staff_task_post_audience_assignments(connection, company, user, selected, post, now)
            .await?;
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    if !handover_sources_visible(connection, company, user, post).await? {
        return Ok(Vec::new());
    }
    let pms_sources: Vec<String> = sqlx::query_scalar(
        "SELECT s.source_id FROM social_post_sources s \
         JOIN social_posts p ON p.id=s.post_id \
         WHERE s.post_id=$1 AND p.company_id=$2 AND s.source_kind='pms_record' \
         ORDER BY s.ordinal",
    )
    .bind(post.as_str())
    .bind(company.as_str())
    .fetch_all(&mut *connection)
    .await?;
    let mut eligible = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let assignment = AssignmentId::new(candidate)?;
        let mut readable = true;
        for source in &pms_sources {
            let source_id = RecordId::new(source.clone())?;
            let rows =
                read_pms_social_linked_sources(connection, company, &source_id, user, &assignment)
                    .await?;
            if !rows.iter().any(|row| row.readable) {
                readable = false;
                break;
            }
        }
        if readable {
            eligible.push(assignment);
        }
    }
    Ok(eligible)
}

/// Whether the selected current assignment admits the user to this
/// linked post in `company`. The owner audience SQL binds every
/// candidate to `company` and its currency window, so a selected
/// assignment from another tenant, user, or window never admits.
/// Purchased history remains a caller gate.
pub async fn staff_task_social_post_authorized(
    connection: &mut PgConnection,
    company: &CompanyId,
    user: &UserId,
    selected: &AssignmentId,
    post: &RecordId,
    now: TimestampMillis,
) -> Result<bool, Error> {
    Ok(staff_task_social_post_assignments(connection, company, user, selected, post, now)
        .await?
        .contains(selected))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_are_the_ts_native_statements_in_ts_order() {
        assert_eq!(
            LOCKS,
            &[
                "LOCK TABLE social_posts,social_comments,social_post_sources,social_post_revisions,social_task_origins IN SHARE ROW EXCLUSIVE MODE",
                "LOCK TABLE messaging_teams,messaging_team_members IN SHARE MODE",
                "LOCK TABLE staff_projects,staff_project_members IN SHARE MODE",
                "LOCK TABLE pms_records,pms_properties,pms_transfer_requests,pms_charge_corrections IN SHARE MODE",
            ]
        );
    }

    /// Composed-authority PG matrix over one migrated scratch database:
    /// (a) non-PMS company post admits every current assignment of the
    /// user, (b/c) a PMS-linked post fences to the selected assignment
    /// at the owner gate and an unreadable PMS source then excludes it
    /// composed (never an error), (d) a handover post denies a
    /// non-participant and admits its task creator, (e) an unknown post
    /// is `Ok(false)`, never an error, (f) no transaction is the exact
    /// `STAFF_TASK_SOCIAL_POST_TRANSACTION_REQUIRED` persistence code,
    /// (g) a held social lease surfaces NOWAIT 55P03 as retryable
    /// `PRE_SNAPSHOT_LOCK_CONTENDED`, (h) a foreign-Company post is
    /// invisible, (i) a selected assignment of another user or tenant
    /// never admits. The owner audience halves of (a)/(b) are witnessed in
    /// the collaboration suites; (c)-(h) are composition-local.
    /// Skips when `ERPX_TEST_ADMIN_URL` is absent (crate pattern in
    /// `commercial.rs` tests).
    #[tokio::test]
    async fn composed_matrix_matches_seeded_expectations() {
        use erpx_platform_runtime_server::public::postgres::{
            connect_pool, load_migrations, migrate_database, DatabaseConfig, MigrationTrack,
            PgTransactionError, PoolLimits,
        };
        use sqlx::Connection;
        use std::str::FromStr as _;

        let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            return;
        };
        let admin_options =
            sqlx::postgres::PgConnectOptions::from_str(&admin_url).expect("valid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert!(matches!(admin_options.get_port(), 5432 | 49152));
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let token = uuid::Uuid::new_v4().simple().to_string();
        let name = format!("erpx_dev_rust_{token}");
        let mut admin = sqlx::postgres::PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let run = async {
            let config =
                DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
            let pool = connect_pool(
                &config,
                PoolLimits {
                    max_connections: 4,
                    acquire_timeout: std::time::Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            let files = load_migrations(
                std::path::Path::new("/nonexistent/erpx-migration-root-absent"),
                MigrationTrack::HoldingWrite,
            )
            .await
            .unwrap();
            migrate_database(&pool, MigrationTrack::HoldingWrite, &files)
                .await
                .unwrap();
            sqlx::raw_sql(
                "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES
                   ('company','company','acme','Acme',NULL,'company',NULL,'active'),
                   ('foreign','company','foreign-co','Foreign',NULL,'foreign',NULL,'active');
                 INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind,scope_node_id,revoked_at) VALUES
                   ('a-holder','holder','employee','[]','company',0,9000000000000000,1,'holding',NULL,NULL),
                   ('a-holder-2','holder','employee','[]','company',0,9000000000000000,1,'holding',NULL,NULL),
                   ('a-outsider','outsider','employee','[]','company',0,9000000000000000,1,'holding',NULL,NULL),
                   ('a-foreign','holder','employee','[]','foreign',0,9000000000000000,1,'holding',NULL,NULL);
                 INSERT INTO social_posts(id,kind,author_id,author_name,company_id,branch_id,department_id,body,state,version,created_at,updated_at,audience_kind,audience_id,purpose) VALUES
                   ('company-post','team','author','Author','company',NULL,NULL,'Company body','published',1,0,0,'company',NULL,'update'),
                   ('pms-post','team','author','Author','company',NULL,NULL,'PMS body','published',1,0,0,'company',NULL,'update'),
                   ('handover-post','team','author','Author','company',NULL,NULL,'Handover body','published',1,0,0,'company',NULL,'handover'),
                   ('foreign-post','team','author','Author','foreign',NULL,NULL,'Foreign body','published',1,0,0,'company',NULL,'update');
                 INSERT INTO social_post_sources(post_id,ordinal,source_kind,source_id) VALUES
                   ('pms-post',0,'pms_record','pms-missing'),
                   ('handover-post',0,'staff_task','task-1');
                 INSERT INTO staff_tasks(id,company_id,title,creator_user_id,assignee_user_id,due_at,created_at,updated_at) VALUES
                   ('task-1','company','Source task','holder','assignee',1,1,1)",
            )
            .execute(pool.raw())
            .await
            .unwrap();

            let company = CompanyId::new("company".to_owned()).unwrap();
            let holder = UserId::new("holder".to_owned()).unwrap();
            let outsider = UserId::new("outsider".to_owned()).unwrap();
            let a_holder = AssignmentId::new("a-holder".to_owned()).unwrap();
            let a_holder_2 = AssignmentId::new("a-holder-2".to_owned()).unwrap();
            let a_outsider = AssignmentId::new("a-outsider".to_owned()).unwrap();
            let a_foreign = AssignmentId::new("a-foreign".to_owned()).unwrap();
            let now = TimestampMillis::new(1_700_000_000_000);

            // (a) + positive lease: locks take, every current assignment admits.
            let mut unit = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *unit)
                .await
                .unwrap();
            lock_staff_task_social_post_sources(&mut unit)
                .await
                .unwrap();
            let company_post = RecordId::new("company-post".to_owned()).unwrap();
            assert_eq!(
                staff_task_social_post_assignments(
                    &mut unit,
                    &company,
                    &holder,
                    &a_holder,
                    &company_post,
                    now
                )
                .await
                .unwrap(),
                vec![a_holder.clone(), a_holder_2.clone()]
            );
            assert!(staff_task_social_post_authorized(
                &mut unit,
                &company,
                &holder,
                &a_holder_2,
                &company_post,
                now
            )
            .await
            .unwrap());
            unit.rollback().await.unwrap();

            // (i) Selected assignment honored: another user's and a
            // foreign-Company assignment never admit, though the
            // holder's own assignments do.
            let mut unit = pool.raw().begin().await.unwrap();
            for selected in [&a_outsider, &a_foreign] {
                assert!(!staff_task_social_post_authorized(
                    &mut unit,
                    &company,
                    &holder,
                    selected,
                    &company_post,
                    now
                )
                .await
                .unwrap());
            }
            unit.rollback().await.unwrap();

            // (b/c) PMS-linked: fence admits only the selected assignment,
            // whose PMS source is unreadable, so composed denies either way.
            let pms_post = RecordId::new("pms-post".to_owned()).unwrap();
            for selected in [&a_holder, &a_holder_2] {
                let mut unit = pool.raw().begin().await.unwrap();
                assert!(staff_task_social_post_assignments(
                    &mut unit, &company, &holder, selected, &pms_post, now
                )
                .await
                .unwrap()
                .is_empty());
                assert!(!staff_task_social_post_authorized(
                    &mut unit, &company, &holder, selected, &pms_post, now
                )
                .await
                .unwrap());
                unit.rollback().await.unwrap();
            }

            // (d) Handover: non-participant denied, task creator admitted.
            let handover_post = RecordId::new("handover-post".to_owned()).unwrap();
            let mut unit = pool.raw().begin().await.unwrap();
            assert!(staff_task_social_post_assignments(
                &mut unit,
                &company,
                &outsider,
                &a_outsider,
                &handover_post,
                now
            )
            .await
            .unwrap()
            .is_empty());
            assert_eq!(
                staff_task_social_post_assignments(
                    &mut unit,
                    &company,
                    &holder,
                    &a_holder,
                    &handover_post,
                    now
                )
                .await
                .unwrap(),
                vec![a_holder.clone(), a_holder_2.clone()]
            );
            unit.rollback().await.unwrap();

            // (e) Unknown post: denial, never an error.
            let mut unit = pool.raw().begin().await.unwrap();
            let missing = RecordId::new("missing-post".to_owned()).unwrap();
            assert!(!staff_task_social_post_authorized(
                &mut unit, &company, &holder, &a_holder, &missing, now
            )
            .await
            .unwrap());
            unit.rollback().await.unwrap();

            // (h) Foreign-Company post invisible under this Company bind.
            let mut unit = pool.raw().begin().await.unwrap();
            let foreign_post = RecordId::new("foreign-post".to_owned()).unwrap();
            assert!(!staff_task_social_post_authorized(
                &mut unit,
                &company,
                &holder,
                &a_holder,
                &foreign_post,
                now
            )
            .await
            .unwrap());
            unit.rollback().await.unwrap();

            // (f) No transaction: exact persistence code from every entry.
            let mut bare = pool.raw().acquire().await.unwrap();
            for error in [
                lock_staff_task_social_post_sources(&mut bare)
                    .await
                    .unwrap_err(),
                staff_task_social_post_assignments(
                    &mut bare,
                    &company,
                    &holder,
                    &a_holder,
                    &company_post,
                    now,
                )
                .await
                .unwrap_err(),
                staff_task_social_post_authorized(
                    &mut bare,
                    &company,
                    &holder,
                    &a_holder,
                    &company_post,
                    now,
                )
                .await
                .unwrap_err(),
            ] {
                match error {
                    PgTransactionError::Persistence(error) => {
                        assert_eq!(error.code, "STAFF_TASK_SOCIAL_POST_TRANSACTION_REQUIRED");
                    }
                    other => panic!("expected persistence refusal, got {other:?}"),
                }
            }
            drop(bare);

            // (g) Held social lease: NOWAIT 55P03 maps to the retryable code.
            let mut holder_tx = pool.raw().begin().await.unwrap();
            sqlx::query("LOCK TABLE social_posts IN SHARE ROW EXCLUSIVE MODE")
                .execute(&mut *holder_tx)
                .await
                .unwrap();
            let mut unit = pool.raw().begin().await.unwrap();
            match lock_staff_task_social_post_sources(&mut unit).await {
                Err(PgTransactionError::Persistence(error)) => {
                    assert_eq!(error.code, "PRE_SNAPSHOT_LOCK_CONTENDED");
                    assert!(error.retryable());
                }
                other => panic!("expected contended lease refusal, got {other:?}"),
            }
            unit.rollback().await.unwrap();
            holder_tx.rollback().await.unwrap();

            pool.close().await;
        };
        run.await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();
    }
}
