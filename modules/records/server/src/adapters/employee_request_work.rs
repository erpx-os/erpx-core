//! PostgreSQL adapter for the Records employee-request work projection.
//!
//! The read reuses the retained scoped `FOR SHARE` employee-request
//! source read ([`PgEmployeeRequestSource`]) and its row validation;
//! no SQL is duplicated here. The caller connection must be in a
//! SERIALIZABLE transaction (the scoped read's `ready` fence), exactly
//! as the retained source witness and the native Work Projection
//! snapshot require.
use crate::adapters::employee_request_source::PgEmployeeRequestSource;
use crate::application::employee_request_work::prepare_employee_request_work_facts;
use crate::domain::employee_request_source::EmployeeRequestScope;
use crate::domain::employee_request_work::EmployeeRequestWorkFacts;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// Read the Records-owned work-projection facts for one employee
/// request on the caller's already-open connection.
///
/// `scope` is the caller's selected-work scope (department before
/// branch before holding); a holding scope reads any row in the
/// company. Missing, foreign and out-of-selection rows fail with
/// Business `REQUEST_NOT_FOUND` (NotFound); a malformed retained row
/// fails with Business `REQUEST_SOURCE_INVALID` (Unavailable); a
/// missing/non-serializable transaction fails with Persistence
/// `RECORDS_REQUEST_SOURCE_TRANSACTION_REQUIRED` /
/// `RECORDS_REQUEST_SOURCE_SERIALIZABLE_REQUIRED`.
///
/// Returned facts prove only the retained row shape and selected
/// scope. They do **not** prove request visibility (`requestAccess`);
/// the composition/WP binding must apply that gate on this same
/// connection and feed the resulting facts to the pure mapper
/// (`employee_request_work_item`).
pub async fn read_employee_request_work_facts(
    connection: &mut PgConnection,
    scope: &EmployeeRequestScope,
    id: &str,
) -> Result<EmployeeRequestWorkFacts, Error> {
    let mut port = PgEmployeeRequestSource::new(connection);
    prepare_employee_request_work_facts(&mut port, scope, id).await
}

/// Read work-projection facts for candidate ids, in input order, on
/// the caller's connection (the retained per-row detail read shape:
/// the WP binding enumerates candidates from the retained list read,
/// applies `requestAccess` per row, then maps each surviving row).
///
/// Deny-to-empty mapping mirrors the retained owner-side list: a
/// candidate that is missing, foreign or out of the selected scope
/// (`REQUEST_NOT_FOUND`) is skipped silently — the retained
/// `listEmployeeRequests` drops exactly those rows — while every
/// other failure (malformed retained row, persistence) propagates so
/// the snapshot degrades this source instead of publishing a partial
/// empty-looking list.
pub async fn read_employee_request_work_facts_for_ids(
    connection: &mut PgConnection,
    scope: &EmployeeRequestScope,
    ids: &[String],
) -> Result<Vec<EmployeeRequestWorkFacts>, Error> {
    let mut facts = Vec::with_capacity(ids.len());
    for id in ids {
        match read_employee_request_work_facts(&mut *connection, scope, id).await {
            Ok(row) => facts.push(row),
            Err(PgTransactionError::Business(error)) if error.kind == FailureKind::NotFound => {
                continue;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(facts)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::domain::employee_request_work::{
        EmployeeRequestWorkAccess, employee_request_work_item,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    fn scope(
        company: &str,
        branch: Option<&str>,
        department: Option<&str>,
    ) -> EmployeeRequestScope {
        EmployeeRequestScope {
            company_id: company.into(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('other-co','company','other-company','Other company','other-co',NULL),\
             ('branch-1','branch','one','Branch One','company','branch-1'),\
             ('branch-2','branch','two','Branch Two','company','branch-2'),\
             ('dept-1','department','dept-one','Dept One','company','branch-1'),\
             ('dept-2','department','dept-two','Dept Two','company','branch-1');\
             INSERT INTO employee_requests(id,company_id,branch_id,department_id,kind,category,title,state,version,evidence_version,items_json,approval_json,needed_date,blocked_reason,requester_user_id,created_by,team_id,assignee_user_id,created_at,updated_at) VALUES \
             ('req-1','company','branch-1','dept-1','service','it','Laptop help','draft',1,1,'[]','{\"decision\":\"pending\"}','2026-11-10',NULL,'requester-1','creator-1',NULL,NULL,10,111),\
             ('req-2','company','branch-1','dept-2','purchase','purchasing','','in_progress',2,1,'[]','{\"decision\":\"approved\"}',NULL,'Supplier quote missing','requester-2','creator-2',NULL,'handler-1',20,222),\
             ('req-bad','company','branch-1','dept-1','service','it','Broken','draft',1,1,'[]','[]',NULL,NULL,'requester-1','creator-1',NULL,NULL,30,333),\
             ('req-foreign','other-co','branch-1','dept-1','service','it','Foreign','draft',1,1,'[]','{\"decision\":\"pending\"}',NULL,NULL,'requester-9','creator-9',NULL,NULL,40,444);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn work_facts_scope_deny_empty_and_presentation_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let holding = scope("company", None, None);

            // Single scoped read: exact retained facts.
            let facts = read_employee_request_work_facts(&mut transaction, &holding, "req-1")
                .await
                .unwrap();
            assert_eq!(facts.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(facts.department_id.as_deref(), Some("dept-1"));
            assert_eq!(facts.kind, "service");
            assert_eq!(facts.state, "draft");
            assert_eq!(facts.title, "Laptop help");
            assert_eq!(facts.needed_date.as_deref(), Some("2026-11-10"));
            assert_eq!(facts.blocked_reason, None);
            assert_eq!(facts.updated_at, 111);
            assert_eq!(facts.requester_user_id, "requester-1");

            // The pure mapper lays the retained presentation over the
            // DB facts for an owning requester in a draft.
            let own = EmployeeRequestWorkAccess {
                own: true,
                ..Default::default()
            };
            let item = employee_request_work_item(&facts, &own).unwrap();
            assert_eq!(item.work_type, "service_request");
            assert_eq!(item.due_at, Some(1_794_355_199_000));
            assert_eq!(item.href, "/requests/req-1");
            assert_eq!(item.next_action, "Complete and submit your request");

            // Batch: input order preserved; missing and foreign
            // candidates are deny-to-empty skips, never errors.
            let candidates = vec![
                "req-1".to_owned(),
                "req-missing".to_owned(),
                "req-foreign".to_owned(),
                "req-2".to_owned(),
            ];
            let rows =
                read_employee_request_work_facts_for_ids(&mut transaction, &holding, &candidates)
                    .await
                    .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(ids, ["req-1", "req-2"]);
            assert_eq!(rows[1].title, "");
            assert_eq!(
                rows[1].blocked_reason.as_deref(),
                Some("Supplier quote missing")
            );
            assert_eq!(rows[1].updated_at, 222);

            // Empty candidate list reads nothing.
            assert!(
                read_employee_request_work_facts_for_ids(&mut transaction, &holding, &[])
                    .await
                    .unwrap()
                    .is_empty()
            );

            // Branch selection comes from the retained scope binds.
            let branch = scope("company", Some("branch-1"), None);
            let rows =
                read_employee_request_work_facts_for_ids(&mut transaction, &branch, &candidates)
                    .await
                    .unwrap();
            assert_eq!(rows.len(), 2);
            let other_branch = scope("company", Some("branch-2"), None);
            assert!(
                read_employee_request_work_facts_for_ids(
                    &mut transaction,
                    &other_branch,
                    &candidates,
                )
                .await
                .unwrap()
                .is_empty()
            );

            // Department selection (retained precedence over branch).
            let department = scope("company", Some("branch-2"), Some("dept-1"));
            let rows = read_employee_request_work_facts_for_ids(
                &mut transaction,
                &department,
                &candidates,
            )
            .await
            .unwrap();
            let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(ids, ["req-1"]);

            // Single missing read stays an explicit NotFound...
            match read_employee_request_work_facts(&mut transaction, &holding, "req-missing")
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "REQUEST_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // ...while a malformed retained row fails the batch as
            // Unavailable instead of being silently dropped.
            match read_employee_request_work_facts_for_ids(
                &mut transaction,
                &holding,
                &["req-bad".to_owned()],
            )
            .await
            .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "REQUEST_SOURCE_INVALID");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
