//! Native Operations queue reads over real migrated PostgreSQL. These are
//! owner read projections, not commands, source purchase or browser evidence.
#![allow(dead_code)]
#[path = "../../support/operations/rust-operations-database.rs"]
mod fixture;
use erpx_operations_server::public::native_lane_28::{
    ExceptionCandidateRead, PgExceptionCandidateRead,
};
use erpx_operations_server::public::queue_read::*;
use erpx_operations_server::public::staff_tasks::{StaffTaskActor, TaskRow};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Connection;
use std::{future::Future, pin::Pin};

async fn migrate(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

async fn serializable(pool: &DatabasePool) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO operations_queue_policies(id,company_id,area,name,revision,source_kinds_json,target_minutes,status,created_by,reviewed_by,version,created_at,updated_at)VALUES\
         ('policy-service','company','service','Service queue',1,'[\"staff_task\"]',60,'published','maker','reviewer',2,0,1),\
         ('policy-field','company','field','Field queue',1,'[\"field_service_order\"]',30,'published','maker','reviewer',2,0,1),\
         ('policy-foreign','other','service','Foreign queue',1,'[\"staff_task\"]',60,'published','maker','reviewer',2,0,1);\
         INSERT INTO operations_exceptions(id,company_id,branch_id,department_id,area,source_kind,source_id,source_version,source_reference_json,policy_id,policy_snapshot_json,title,issue,priority,status,owner_id,due_at,version,created_by,created_at,updated_at)VALUES\
         ('exception-open','company','branch',NULL,'service','staff_task','task-open',1,'{\"kind\":\"staff_task\",\"id\":\"task-open\"}','policy-service','{\"id\":\"policy-service\"}','Open task','Synthetic open issue','normal','open','owner',100,1,'maker',0,10),\
         ('exception-closed','company','branch',NULL,'service','asset','asset-closed',1,'{\"kind\":\"asset\",\"id\":\"asset-closed\"}','policy-service','{\"id\":\"policy-service\"}','Closed asset','Synthetic closed issue','high','open','owner',50,3,'maker',0,5),\
         ('exception-field','company','branch',NULL,'field','field_service_order','service-order',1,'{\"kind\":\"field_service_order\",\"id\":\"service-order\"}','policy-field','{\"id\":\"policy-field\"}','Field visit','Field source','normal','open','owner',100,1,'maker',0,10),\
         ('exception-foreign-branch','company','south',NULL,'service','staff_task','task-south',1,'{\"kind\":\"staff_task\",\"id\":\"task-south\"}','policy-service','{\"id\":\"policy-service\"}','Foreign branch','Synthetic foreign branch','normal','open','owner',100,1,'maker',0,10),\
         ('exception-foreign-company','other','branch',NULL,'service','staff_task','task-other',1,'{\"kind\":\"staff_task\",\"id\":\"task-other\"}','policy-foreign','{\"id\":\"policy-foreign\"}','Foreign company','Synthetic foreign company','normal','open','owner',100,1,'maker',0,10);\
         INSERT INTO operations_exception_events(id,exception_id,version,action,actor_id,reason,status,details_json,created_at)VALUES\
         ('event-open','exception-open',1,'open','maker','Synthetic open issue','open','{}',0),\
         ('event-closed','exception-closed',1,'open','maker','Synthetic closed issue','open','{}',0),\
         ('event-closed-2','exception-closed',2,'resolve','owner','Resolved evidence','awaiting_review','{}',1),\
         ('event-closed-3','exception-closed',3,'approve','reviewer','Reviewed evidence','resolved','{}',2),\
         ('event-closed-4','exception-closed',4,'close','owner','Closed evidence','closed','{}',3);\
         UPDATE operations_exceptions SET status='closed',resolution='Reviewed evidence',resolved_by='owner',reviewed_by='reviewer' WHERE id='exception-closed';",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn actor() -> OperationsReadActor {
    OperationsReadActor {
        user_id: "user".into(),
        company_id: "company".into(),
        branch_id: Some("branch".into()),
        department_id: None,
        permissions: vec![
            "records.read".into(),
            "records.write".into(),
            "records.review".into(),
        ],
        modules: vec!["operations".into()],
        expires_at: 9_007_199_254_740_991,
    }
}

struct Sources {
    hidden: Vec<String>,
}
impl OperationsSourceVisibility for Sources {
    type Error = BusinessError;
    fn visible<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        row: &'a QueueException,
    ) -> Pin<Box<dyn Future<Output = Result<Option<SourceView>, Self::Error>> + Send + 'a>> {
        let hidden = self.hidden.iter().any(|id| id == &row.id);
        Box::pin(async move {
            if hidden {
                return Ok(None);
            }
            Ok(Some(SourceView {
                kind: row.source_kind.clone(),
                id: row.source_id.clone(),
                version: 1,
                title: format!("Current {}", row.title),
                href: format!("/records/{}", row.source_id),
                label: format!("Source · {}", row.title),
                company_id: row.company_id.clone(),
                branch_id: row.branch_id.clone(),
                department_id: row.department_id.clone(),
                status: row.status.clone(),
            }))
        })
    }
}
/// Stub purchase-history delegate: per-kind grant flags, optional
/// infra failure, and project/work routing counters.
struct PurchaseHistory {
    support: bool,
    pos: bool,
    pms: bool,
    project: bool,
    work: bool,
    fail_code: Option<&'static str>,
}

impl PurchaseHistory {
    fn granting() -> Self {
        Self {
            support: true,
            pos: true,
            pms: true,
            project: true,
            work: true,
            fail_code: None,
        }
    }

    fn result(&self, granted: bool) -> Result<bool, BusinessError> {
        match self.fail_code {
            Some(code) => Err(BusinessError::new(
                FailureKind::Unavailable,
                code,
                "Stub purchase infra failure.",
            )),
            None => Ok(granted),
        }
    }
}

impl OperationsPurchaseHistory for PurchaseHistory {
    fn support_ticket_history<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _company_id: &'a str,
    ) -> OperationsReadFuture<'a, bool, BusinessError> {
        Box::pin(async move { self.result(self.support) })
    }

    fn pos_sale_history<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _company_id: &'a str,
    ) -> OperationsReadFuture<'a, bool, BusinessError> {
        Box::pin(async move { self.result(self.pos) })
    }

    fn pms_record_history<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _company_id: &'a str,
    ) -> OperationsReadFuture<'a, bool, BusinessError> {
        Box::pin(async move { self.result(self.pms) })
    }

    fn project_task_history<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _actor: &'a StaffTaskActor,
        _task: &'a TaskRow,
    ) -> OperationsReadFuture<'a, bool, BusinessError> {
        Box::pin(async move { self.result(self.project) })
    }

    fn work_task_history<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _actor: &'a StaffTaskActor,
        _task: &'a TaskRow,
    ) -> OperationsReadFuture<'a, bool, BusinessError> {
        Box::pin(async move { self.result(self.work) })
    }
}

/// Stub assignment-grant delegate. `DbProbe` mirrors the Records
/// grant plan's assignment-current half against the seeded
/// assignments (the production delegate executes that registered
/// plan verbatim; this harness proves the wiring semantics).
struct GrantStub(u8);

impl GrantStub {
    const DB_PROBE: u8 = 0;
    const ALWAYS_TRUE: u8 = 1;
    const ALWAYS_FALSE: u8 = 2;
    const INFRA: u8 = 3;
}

impl OperationsAssignmentGrant for GrantStub {
    fn assignment_grant<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        assignment_id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        role: &'a str,
        now: i64,
    ) -> OperationsReadFuture<'a, bool, BusinessError> {
        let mode = self.0;
        Box::pin(async move {
            match mode {
                GrantStub::ALWAYS_TRUE => Ok(true),
                GrantStub::ALWAYS_FALSE => Ok(false),
                GrantStub::INFRA => Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "TEST_GRANT_INFRA",
                    "Synthetic grant infrastructure failure.",
                )),
                _ => {
                    let connection = unit.expect("grant probe requires the lent unit");
                    sqlx::query_scalar::<_, bool>(
                        "SELECT EXISTS(SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND user_id=$3 AND role=$4 AND revoked_at IS NULL AND valid_from<=$5 AND valid_until>$5)",
                    )
                    .bind(assignment_id)
                    .bind(company_id)
                    .bind(user_id)
                    .bind(role)
                    .bind(now)
                    .fetch_one(connection)
                    .await
                    .map_err(|_| {
                        BusinessError::new(
                            FailureKind::Unavailable,
                            "TEST_GRANT_PROBE_FAILED",
                            "Synthetic grant probe failure.",
                        )
                    })
                }
            }
        })
    }
}

struct People;
impl OperationsPeopleDirectory for People {
    type Error = BusinessError;
    fn people(
        &mut self,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<PersonOption>, Self::Error>> + Send + '_>> {
        Box::pin(async {
            Ok(vec![PersonOption {
                id: "owner".into(),
                name: "Synthetic Owner".into(),
            }])
        })
    }
}

#[tokio::test]
async fn workspace_read_is_company_branch_scoped_and_preserves_owner_rows() {
    fixture::with_database(2, |holding| async move {
        migrate(&holding).await;
        seed(&holding).await;
        let mut tx = serializable(&holding).await;
        lock_operations_read_sources(&mut tx).await.unwrap();
        let mut repository = PgOperationsRead::new(&mut tx);
        let mut sources = Sources { hidden: vec![] };
        let mut people = People;
        let workspace =
            operations_workspace(&actor(), &mut repository, &mut sources, &mut people, 200)
                .await
                .unwrap();
        assert_eq!(workspace.exceptions.len(), 2);
        assert!(
            workspace
                .exceptions
                .iter()
                .all(|row| row.row.id != "exception-field"
                    && row.row.id != "exception-foreign-branch"
                    && row.row.id != "exception-foreign-company")
        );
        let open = workspace
            .exceptions
            .iter()
            .find(|row| row.row.id == "exception-open")
            .unwrap();
        assert_eq!(open.row.company_id, "company");
        assert_eq!(open.row.branch_id.as_deref(), Some("branch"));
        assert_eq!(open.source.kind, "staff_task");
        assert_eq!(open.source.title, "Current Open task");
        assert_eq!(workspace.policies.len(), 1);
        assert_eq!(workspace.policies[0].id, "policy-service");
        assert_eq!(workspace.summary.active, 1);
        assert_eq!(workspace.summary.overdue, 1);
        assert_eq!(workspace.people[0].name, "Synthetic Owner");
        assert!(workspace.can_write && workspace.can_review);

        let detail = operations_detail(
            &actor(),
            &mut repository,
            &mut sources,
            &mut people,
            "exception-closed",
            200,
        )
        .await
        .unwrap();
        assert_eq!(detail.row.row.status, "closed");
        assert_eq!(detail.history.len(), 4);
        assert_eq!(detail.history[0].action, "open");
        assert_eq!(detail.history[3].action, "close");
        assert_eq!(detail.value()["row"]["source"]["id"], "asset-closed");
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn hidden_sources_are_excluded_and_detail_is_a_scoped_not_found() {
    fixture::with_database(2, |holding| async move {
        migrate(&holding).await;
        seed(&holding).await;
        let mut tx = serializable(&holding).await;
        let mut repository = PgOperationsRead::new(&mut tx);
        let mut sources = Sources {
            hidden: vec!["exception-open".into()],
        };
        let mut people = People;
        let workspace =
            operations_workspace(&actor(), &mut repository, &mut sources, &mut people, 200)
                .await
                .unwrap();
        assert_eq!(workspace.exceptions.len(), 1);
        assert_eq!(workspace.exceptions[0].row.id, "exception-closed");
        assert_eq!(workspace.summary.active, 0);
        let error = operations_detail(
            &actor(),
            &mut repository,
            &mut sources,
            &mut people,
            "exception-open",
            200,
        )
        .await
        .unwrap_err();
        assert!(matches!(
            error,
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(ref error)
                if error.kind == FailureKind::NotFound
                    && error.code == "OPERATIONS_EXCEPTION_NOT_FOUND"
        ));

        // A different Company is separated by the owner SQL before visibility.
        let mut foreign = actor();
        foreign.company_id = "other".into();
        foreign.branch_id = None;
        let mut sources = Sources { hidden: vec![] };
        let other = operations_workspace(&foreign, &mut repository, &mut sources, &mut people, 200)
            .await
            .unwrap();
        assert_eq!(other.exceptions.len(), 1);
        assert_eq!(other.exceptions[0].row.id, "exception-foreign-company");
        assert_eq!(other.policies[0].id, "policy-foreign");
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn native_exception_candidates_are_owner_scoped_and_sqlx_executed() {
    fixture::with_database(1, |holding| async move {
        migrate(&holding).await;
        seed(&holding).await;
        let reader = PgExceptionCandidateRead::new(holding.clone());
        let rows = reader.candidates("company", "branch", "").await.unwrap();
        let ids = rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>();
        assert!(ids.contains(&"exception-open"));
        assert!(ids.contains(&"exception-closed"));
        assert!(!ids.iter().any(|id| matches!(
            *id,
            "exception-field" | "exception-foreign-branch" | "exception-foreign-company"
        )));
        let other = reader.candidates("company", "south", "").await.unwrap();
        assert_eq!(other.len(), 1);
        assert_eq!(other[0].id, "exception-foreign-branch");
        let foreign = reader.candidates("other", "", "").await.unwrap();
        assert_eq!(foreign.len(), 1);
        assert_eq!(foreign[0].id, "exception-foreign-company");
    })
    .await;
}

#[tokio::test]
async fn reads_require_a_serializable_owner_transaction() {
    fixture::with_database(1, |holding| async move {
        migrate(&holding).await;
        seed(&holding).await;
        let mut connection = holding.raw().acquire().await.unwrap();
        let error = read_operations_workspace(&mut connection, "company", Some("branch"), None)
            .await
            .unwrap_err();
        assert!(format!("{error:?}").contains("OPERATIONS_TRANSACTION_REQUIRED"));
        let mut tx = connection.begin().await.unwrap();
        let error = read_operations_workspace(&mut tx, "company", Some("branch"), None)
            .await
            .unwrap_err();
        assert!(format!("{error:?}").contains("OPERATIONS_SERIALIZABLE_REQUIRED"));
        tx.rollback().await.unwrap();
    })
    .await;
}

fn exception_row(id: &str, kind: &str, source_id: &str, company: &str) -> QueueException {
    QueueException {
        id: id.into(),
        company_id: company.into(),
        branch_id: Some("branch".into()),
        department_id: None,
        area: "service".into(),
        source_kind: kind.into(),
        source_id: source_id.into(),
        source_version: 1,
        source_reference_json: "{}".into(),
        policy_id: "policy-service".into(),
        policy_snapshot_json: "{}".into(),
        title: format!("Synthetic {id}"),
        issue: "Synthetic issue".into(),
        priority: "normal".into(),
        status: "open".into(),
        owner_id: "owner".into(),
        escalation_owner_id: None,
        resolution: None,
        resolved_by: None,
        reviewed_by: None,
        version: 1,
        created_by: "maker".into(),
        created_at: 0,
        updated_at: 1,
        due_at: 100,
    }
}

#[tokio::test]
async fn pg_source_visibility_proves_staff_tasks_and_hides_unproven_sources() {
    fixture::with_database(1, |holding| async move {
        migrate(&holding).await;
        seed(&holding).await;
        sqlx::raw_sql(
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,assignee_user_id,due_at,state,version,created_at,updated_at)VALUES\
             ('task-visible','company','branch',NULL,'Visible task','maker','user',1790000000000,'ready',3,0,0),\
             ('task-south','company','south',NULL,'South task','maker','user',1790000000000,'ready',1,0,0),\
             ('task-stranger','company','branch',NULL,'Stranger task','maker','other-person',1790000000000,'ready',1,0,0),\
             ('task-foreign','other','branch',NULL,'Foreign task','maker','user',1790000000000,'ready',1,0,0);",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        let mut tx = serializable(&holding).await;
        let mut port = PgOperationsSourceVisibility::new(&actor(), "assignment-1", "ops_agent", 200)
            .with_purchase_history(PurchaseHistory::granting())
            .with_assignment_grant(GrantStub(GrantStub::ALWAYS_TRUE));

        // Visible: assignee participant in the selected branch scope.
        let visible = port
            .visible(
                Some(&mut tx),
                &exception_row("e-visible", "staff_task", "task-visible", "company"),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(visible.kind, "staff_task");
        assert_eq!(visible.id, "task-visible");
        assert_eq!(visible.version, 3);
        assert_eq!(visible.title, "Visible task");
        assert_eq!(visible.status, "ready");
        assert_eq!(visible.href, "/staff-tasks/task-visible");
        assert_eq!(visible.label, "Task · Visible task");
        assert_eq!(visible.company_id, "company");
        assert_eq!(visible.branch_id.as_deref(), Some("branch"));
        assert_eq!(visible.department_id, None);

        // Missing record, out-of-scope branch, non-participant and
        // foreign-company sources are all hidden (403/404 contract).
        for (id, kind, source_id, company) in [
            ("e-absent", "staff_task", "task-absent", "company"),
            ("e-south", "staff_task", "task-south", "company"),
            ("e-stranger", "staff_task", "task-stranger", "company"),
            ("e-foreign", "staff_task", "task-foreign", "company"),
            ("e-foreign-row", "staff_task", "task-visible", "other"),
            // Dep-blocked owner kinds fail closed (hidden), never shown.
            ("e-asset", "asset", "asset-1", "company"),
            ("e-commerce", "commerce_order", "order-1", "company"),
            ("e-support", "support_ticket", "ticket-1", "company"),
            ("e-pos", "pos_sale", "sale-1", "company"),
            ("e-pms", "pms_record", "stay-1", "company"),
            ("e-unknown", "unknown_kind", "x-1", "company"),
        ] {
            let hidden = port
                .visible(Some(&mut tx), &exception_row(id, kind, source_id, company))
                .await
                .unwrap();
            assert!(hidden.is_none(), "{id} ({kind}/{source_id}) must be hidden");
        }

        // Without records.read the staff_task gate hides even a participant task.
        let mut no_read = actor();
        no_read.permissions.retain(|p| p != "records.read");
        let mut gated = PgOperationsSourceVisibility::new(&no_read, "assignment-1", "ops_agent", 200);
        assert!(
            gated
                .visible(
                    Some(&mut tx),
                    &exception_row("e-gated", "staff_task", "task-visible", "company"),
                )
                .await
                .unwrap()
                .is_none()
        );

        // The SQL-backed port refuses to fabricate a fact without the lent unit.
        let refused = port
            .visible(
                None,
                &exception_row("e-raised", "staff_task", "task-visible", "company"),
            )
            .await
            .unwrap_err();
        assert!(format!("{refused:?}").contains("OPERATIONS_SOURCE_UNAVAILABLE"));

        // The lent unit flows through the repository exactly as composition will call it.
        let mut repository = PgOperationsRead::new(&mut tx);
        let unit = repository.connection();
        let lent = port
            .visible(
                unit,
                &exception_row("e-lent", "staff_task", "task-visible", "company"),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(lent.id, "task-visible");
        drop(repository);
        tx.rollback().await.unwrap();
    })
    .await;
}

/// Full-grant actor for the owner-kind visibility cases below.
fn owner_actor() -> OperationsReadActor {
    let mut actor = actor();
    actor.permissions.extend(
        ["commerce.read", "support.read", "pos.read", "pms.read", "pms.frontdesk"]
            .map(str::to_owned),
    );
    actor.modules.extend(
        ["assets", "field_service", "maintenance"].map(str::to_owned),
    );
    actor
}

#[tokio::test]
async fn pg_source_visibility_proves_owner_kinds_and_hides_foreign_or_out_of_scope() {
    fixture::with_database(1, |holding| async move {
        migrate(&holding).await;
        seed(&holding).await;
        // Current-authority fixture for the assignment predicates (support
        // detail, POS/PMS visibility): one published role granting every
        // per-kind permission, one holding-scope assignment for `user`.
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','ops_agent','Synthetic ops agent',false,1,'active') ON CONFLICT DO NOTHING;\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES\
              ('*','ops_agent',1,'[\"records.read\",\"records.write\",\"records.review\",\"support.read\",\"pos.read\",\"pms.read\",\"pms.frontdesk\",\"commerce.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at)VALUES\
              ('person-user','user','company','Synthetic User','TH','active',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at)VALUES\
              ('engagement-user','person-user','company','employee','salaried','active','2026-01-01',NULL,'Operations','THB',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version)VALUES\
              ('company','user','local:user','person-user','active','local',1) ON CONFLICT DO NOTHING;\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind,scope_node_id)VALUES\
              ('assignment-1','user','ops_agent','[\"support\",\"operations\",\"assets\",\"field_service\",\"maintenance\"]','company',0,9007199254740991,3,'holding',NULL) ON CONFLICT DO NOTHING;\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind,scope_node_id,revoked_at)VALUES\
              ('assignment-revoked','user','ops_agent','[]','company',0,9007199254740991,3,'holding',NULL,1),\
              ('assignment-foreign','other-user','ops_agent','[]','company',0,9007199254740991,3,'holding',NULL,NULL) ON CONFLICT DO NOTHING;\
             INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at)VALUES\
              ('session-1','user','company','assignment-1',3,7,9007199254740991,0) ON CONFLICT DO NOTHING;\
             INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)VALUES\
              ('company','company','company','Company',NULL,'company',NULL,'active'),\
              ('branch','branch','branch','Branch One','company','company',NULL,'active'),\
              ('south','branch','south','Branch South','company','company',NULL,'active') ON CONFLICT DO NOTHING;",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at)VALUES\
              ('party-1','company','customer','CUS-1','Visible Customer','THB',0,0),\
              ('party-other','other','customer','CUS-2','Foreign Customer','THB',0,0);\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version)VALUES\
              ('wh-1','company','branch','WH-1','Main Warehouse','active',1),\
              ('wh-other','other','branch','WH-2','Foreign Warehouse','active',1);\
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,version,created_by,created_at,updated_at)VALUES\
              ('order-visible','company','branch',NULL,'sales','SO-VIS','party-1','wh-1','THB','2026-11-01','2026-11-10','confirmed',0,0,2,'maker',0,0),\
              ('order-south','company','south',NULL,'sales','SO-SOU','party-1','wh-1','THB','2026-11-01','2026-11-10','confirmed',0,0,1,'maker',0,0),\
              ('order-foreign','other','branch',NULL,'sales','SO-FOR','party-other','wh-other','THB','2026-11-01','2026-11-10','confirmed',0,0,1,'maker',0,0);\
             INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,condition,lifecycle_status,version,created_by,created_at,updated_at)VALUES\
              ('asset-visible','company','branch',NULL,'AST-VIS','Visible asset','equipment','THB',0,'good','registered',3,'maker',0,0),\
              ('asset-south','company','south',NULL,'AST-SOU','South asset','equipment','THB',0,'good','registered',1,'maker',0,0),\
              ('asset-foreign','other','branch',NULL,'AST-FOR','Foreign asset','equipment','THB',0,'good','registered',1,'maker',0,0);\
             INSERT INTO support_tickets(id,company_id,branch_id,department_id,title,issue,owner_id,due_date,status,version,created_by,created_at,updated_at,source_kind)VALUES\
              ('ticket-visible','company','branch',NULL,'Visible support case','Visible issue.','user','2026-11-15','open',2,'maker',0,0,'general'),\
              ('ticket-south','company','south',NULL,'South support case','South issue.','user','2026-11-15','open',1,'maker',0,0,'general'),\
              ('ticket-foreign','other','branch',NULL,'Foreign support case','Foreign issue.','user','2026-11-15','open',1,'maker',0,0,'general');\
             INSERT INTO field_service_agreements(id,company_id,branch_id,customer_id,asset_id,title,start_date,end_date,currency,visit_rate_minor,warranty_discount_bps,status,created_by,reviewed_by,reviewed_at,version,created_at,updated_at)VALUES\
              ('fs-agreement','company','branch','party-1',NULL,'Visible agreement','2026-01-01','2027-12-31','THB',10000,0,'draft','maker','reviewer',1,2,0,0),\
              ('fs-agreement-other','other','branch','party-other',NULL,'Foreign agreement','2026-01-01','2027-12-31','THB',10000,0,'draft','maker','reviewer',1,2,0,0);\
             INSERT INTO field_service_orders(id,company_id,branch_id,ticket_id,ticket_version,agreement_id,agreement_version,issue,site,technician_id,scheduled_at,status,created_by,version,created_at,updated_at)VALUES\
              ('fs-visible','company','branch','ticket-visible',2,'fs-agreement',2,'Visible field issue','Visible site','tech',1790000000000,'scheduled','maker',4,0,0),\
              ('fs-foreign','other','branch','ticket-foreign',1,'fs-agreement-other',2,'Foreign field issue','Foreign site','tech',1790000000000,'scheduled','maker',1,0,0);\
             INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active)VALUES\
              ('pos-reg-1','company','branch','wh-1','Register One','retail',true),\
              ('pos-reg-other','other','branch','wh-other','Foreign Register','retail',true);\
             INSERT INTO pos_shifts(id,register_id,company_id,branch_id,opened_by,opened_at,opening_minor)VALUES\
              ('pos-shift-1','pos-reg-1','company','branch','maker',0,0),\
              ('pos-shift-other','pos-reg-other','other','branch','maker',0,0);\
             INSERT INTO pos_sales(id,company_id,branch_id,register_id,shift_id,number,currency,business_date,state,version,created_by,created_at,updated_at,accounts_json)VALUES\
              ('sale-visible','company','branch','pos-reg-1','pos-shift-1','S-VIS','THB','2026-11-01','completed',5,'maker',0,0,'{}'),\
              ('sale-foreign','other','branch','pos-reg-other','pos-shift-other','S-FOR','THB','2026-11-01','completed',1,'maker',0,0,'{}');\
             INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,created_by,updated_at)VALUES\
              ('prop-1','company','branch','Hotel One','2026-11-01','open','{}','maker',0),\
              ('prop-other','other','branch','Foreign Hotel','2026-11-01','open','{}','maker',0);\
             INSERT INTO pms_records(id,property_id,kind,data_json,updated_at)VALUES\
              ('stay-visible','prop-1','stay','{\"state\":\"open\",\"number\":\"101\"}',0),\
              ('stay-foreign','prop-other','stay','{\"state\":\"open\",\"number\":\"102\"}',0);\
             INSERT INTO staff_projects(id,company_id,title,owner_user_id,created_at,updated_at)VALUES\
              ('project-1','company','Purchase project','maker',0,0);\
             INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,assignee_user_id,due_at,project_id,state,version,created_at,updated_at)VALUES\
              ('task-work','company','branch',NULL,'Work task','maker','user',1790000000000,NULL,'ready',1,0,0),\
              ('task-project','company','branch',NULL,'Project task','maker','user',1790000000000,'project-1','ready',1,0,0);\
             INSERT INTO maintenance_preventive_plans(id,company_id,branch_id,asset_id,title,priority,owner_id,interval_days,time_zone,first_due_local,next_due_local,next_due_at,created_by,edited_by,created_at,updated_at)VALUES\
              ('plan-visible','company','branch','asset-visible','Visible plan','normal','user',30,'Asia/Bangkok','2026-12-01','2026-12-31',1790000000000,'maker','maker',0,0),\
              ('plan-foreign','other','branch','asset-foreign','Foreign plan','normal','user',30,'Asia/Bangkok','2026-12-01','2026-12-31',1790000000000,'maker','maker',0,0);\
             INSERT INTO maintenance_work_orders(id,company_id,branch_id,asset_id,title,priority,owner_id,created_by,created_at,updated_at)VALUES\
              ('work-visible','company','branch','asset-visible','Visible work','normal','user','maker',0,0),\
              ('work-foreign','other','branch','asset-foreign','Foreign work','normal','user','maker',0,0);\
             INSERT INTO maintenance_preventive_events(id,plan_id,version,action,actor_id,reason,snapshot_json,created_at) SELECT 'plan-event-1',id,version,'create','maker','Seed plan created',to_jsonb(p),1 FROM maintenance_preventive_plans p WHERE id='plan-visible';\
             INSERT INTO maintenance_preventive_events(id,plan_id,version,action,actor_id,reason,snapshot_json,created_at) SELECT 'plan-event-2',id,version,'create','maker','Seed plan created',to_jsonb(p),1 FROM maintenance_preventive_plans p WHERE id='plan-foreign';",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        let mut tx = serializable(&holding).await;
        let mut port = PgOperationsSourceVisibility::new(&owner_actor(), "assignment-1", "ops_agent", 200)
            .with_purchase_history(PurchaseHistory::granting())
            .with_work_context("session-1", 7, 3);
        for (kind, source_id, href, label, version, status) in [
            ("commerce_order", "order-visible", "/commerce/orders/order-visible", "Commerce order · SO-VIS", 2, "confirmed"),
            ("support_ticket", "ticket-visible", "/support/ticket-visible", "Support ticket · Visible support case", 2, "open"),
            ("field_service_order", "fs-visible", "/field-service/fs-visible", "Field service order · Visible field issue", 4, "scheduled"),
            ("pos_sale", "sale-visible", "/pos?sale=sale-visible", "Pos sale · S-VIS", 5, "completed"),
            ("pms_record", "stay-visible", "/pms/front-desk?property=prop-1&record=stay-visible", "Hotel work · Hotel One · Stay 101", 1, "open"),
            ("asset", "asset-visible", "/assets/asset-visible", "Asset · Visible asset", 3, "registered"),
            ("maintenance_plan", "plan-visible", "/maintenance/plans/plan-visible", "Preventive maintenance · Visible plan", 1, "draft"),
            ("maintenance_work", "work-visible", "/maintenance/work-visible", "Maintenance work · Visible work", 1, "open"),
        ] {
            let view = port
                .visible(
                    Some(&mut tx),
                    &exception_row("e-owner", kind, source_id, "company"),
                )
                .await
                .unwrap()
                .unwrap_or_else(|| panic!("{kind} visible source must resolve"));
            assert_eq!(view.kind, kind, "{kind}");
            assert_eq!(view.id, source_id, "{kind}");
            assert_eq!(view.href, href, "{kind}");
            assert_eq!(view.label, label, "{kind}");
            assert_eq!(view.version, version, "{kind}");
            assert_eq!(view.status, status, "{kind}");
            assert_eq!(view.company_id, "company", "{kind}");
        }
        for (id, kind, source_id) in [
            ("e-c-foreign", "commerce_order", "order-foreign"),
            ("e-c-south", "commerce_order", "order-south"),
            ("e-c-absent", "commerce_order", "order-absent"),
            ("e-s-foreign", "support_ticket", "ticket-foreign"),
            ("e-s-south", "support_ticket", "ticket-south"),
            ("e-f-foreign", "field_service_order", "fs-foreign"),
            ("e-p-foreign", "pos_sale", "sale-foreign"),
            ("e-m-foreign", "pms_record", "stay-foreign"),
            ("e-a-foreign", "asset", "asset-foreign"),
            ("e-a-south", "asset", "asset-south"),
            ("e-mp-foreign", "maintenance_plan", "plan-foreign"),
            ("e-mw-foreign", "maintenance_work", "work-foreign"),
        ] {
            let hidden = port
                .visible(
                    Some(&mut tx),
                    &exception_row(id, kind, source_id, "company"),
                )
                .await
                .unwrap();
            assert!(hidden.is_none(), "{id} ({kind}/{source_id}) must be hidden");
        }

        // Purchase gates behind the proofs: denial hides proven rows.
        let mut denied = PurchaseHistory::granting();
        denied.support = false;
        denied.pos = false;
        denied.pms = false;
        let mut denied_port =
            PgOperationsSourceVisibility::new(&owner_actor(), "assignment-1", "ops_agent", 200)
                .with_purchase_history(denied);
        for (kind, source_id) in [
            ("support_ticket", "ticket-visible"),
            ("pos_sale", "sale-visible"),
            ("pms_record", "stay-visible"),
        ] {
            let hidden = denied_port
                .visible(
                    Some(&mut tx),
                    &exception_row("e-denied", kind, source_id, "company"),
                )
                .await
                .unwrap();
            assert!(hidden.is_none(), "{kind} denied history must hide");
        }

        // Staff-task wrapper selection: actual project_id chooses the
        // projects foundation; ordinary tasks keep the work gate.
        let mut project_denied = PurchaseHistory::granting();
        project_denied.project = false;
        let mut routing_port =
            PgOperationsSourceVisibility::new(&owner_actor(), "assignment-1", "ops_agent", 200)
                .with_purchase_history(project_denied)
                .with_assignment_grant(GrantStub(GrantStub::DB_PROBE));
        assert!(
            routing_port
                .visible(
                    Some(&mut tx),
                    &exception_row("e-proj-denied", "staff_task", "task-project", "company"),
                )
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            routing_port
                .visible(
                    Some(&mut tx),
                    &exception_row("e-work-granted", "staff_task", "task-work", "company"),
                )
                .await
                .unwrap()
                .is_some()
        );
        let mut work_denied = PurchaseHistory::granting();
        work_denied.work = false;
        let mut routing_port =
            PgOperationsSourceVisibility::new(&owner_actor(), "assignment-1", "ops_agent", 200)
                .with_purchase_history(work_denied)
                .with_assignment_grant(GrantStub(GrantStub::DB_PROBE));
        assert!(
            routing_port
                .visible(
                    Some(&mut tx),
                    &exception_row("e-work-denied", "staff_task", "task-work", "company"),
                )
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            routing_port
                .visible(
                    Some(&mut tx),
                    &exception_row("e-proj-granted", "staff_task", "task-project", "company"),
                )
                .await
                .unwrap()
                .is_some()
        );

        // Assignment-grant re-proof behind the participant proof:
        // revoked / foreign-user / absent DB assignments hide the
        // participant-proven task; unbound refuses loudly; infra
        // propagates.
        for assignment in ["assignment-revoked", "assignment-foreign", "assignment-absent"] {
            let mut stale_grant = PgOperationsSourceVisibility::new(
                &owner_actor(),
                assignment,
                "ops_agent",
                200,
            )
            .with_purchase_history(PurchaseHistory::granting())
            .with_assignment_grant(GrantStub(GrantStub::DB_PROBE));
            assert!(
                stale_grant
                    .visible(
                        Some(&mut tx),
                        &exception_row("e-grant-stale", "staff_task", "task-work", "company"),
                    )
                    .await
                    .unwrap()
                    .is_none(),
                "{assignment} must hide on stale grant"
            );
        }
        let mut unbound_grant =
            PgOperationsSourceVisibility::new(&owner_actor(), "assignment-1", "ops_agent", 200)
                .with_purchase_history(PurchaseHistory::granting());
        match unbound_grant
            .visible(
                Some(&mut tx),
                &exception_row("e-grant-unbound", "staff_task", "task-work", "company"),
            )
            .await
            .unwrap_err()
        {
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e) => {
                assert_eq!(e.kind, FailureKind::Unavailable);
                assert_eq!(e.code, "OPERATIONS_ASSIGNMENT_GRANT_SOURCE_REQUIRED");
            }
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
                panic!("business error must stay business")
            }
        }
        let mut infra_grant =
            PgOperationsSourceVisibility::new(&owner_actor(), "assignment-1", "ops_agent", 200)
                .with_purchase_history(PurchaseHistory::granting())
                .with_assignment_grant(GrantStub(GrantStub::INFRA));
        match infra_grant
            .visible(
                Some(&mut tx),
                &exception_row("e-grant-infra", "staff_task", "task-work", "company"),
            )
            .await
            .unwrap_err()
        {
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e) => {
                assert_eq!(e.code, "TEST_GRANT_INFRA");
            }
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
                panic!("business error must stay business")
            }
        }

        // Delegate infra errors propagate (never collapse to hidden).
        let mut infra = PurchaseHistory::granting();
        infra.fail_code = Some("TEST_PURCHASE_INFRA");
        let mut infra_port =
            PgOperationsSourceVisibility::new(&owner_actor(), "assignment-1", "ops_agent", 200)
                .with_purchase_history(infra);
        match infra_port
            .visible(
                Some(&mut tx),
                &exception_row("e-infra", "support_ticket", "ticket-visible", "company"),
            )
            .await
            .unwrap_err()
        {
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e) => {
                assert_eq!(e.kind, FailureKind::Unavailable);
                assert_eq!(e.code, "TEST_PURCHASE_INFRA");
            }
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
                panic!("business error must stay business")
            }
        }

        // Unbound delegate fails loud on proven gated rows.
        let mut unbound =
            PgOperationsSourceVisibility::new(&owner_actor(), "assignment-1", "ops_agent", 200);
        match unbound
            .visible(
                Some(&mut tx),
                &exception_row("e-unbound", "support_ticket", "ticket-visible", "company"),
            )
            .await
            .unwrap_err()
        {
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e) => {
                assert_eq!(e.kind, FailureKind::Unavailable);
                assert_eq!(e.code, "OPERATIONS_SUPPORT_PURCHASE_SOURCE_REQUIRED");
            }
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
                panic!("business error must stay business")
            }
        }
        match unbound
            .visible(
                Some(&mut tx),
                &exception_row("e-unbound-task", "staff_task", "task-work", "company"),
            )
            .await
            .unwrap_err()
        {
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e) => {
                // Grant re-proof runs before the purchase gate.
                assert_eq!(e.code, "OPERATIONS_ASSIGNMENT_GRANT_SOURCE_REQUIRED");
            }
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
                panic!("business error must stay business")
            }
        }

        // Capture-kind assignment re-proof: the snapshot actor snapshot
        // still passes gate(), but a revoked, foreign-user or absent
        // DB assignment hides commerce/asset/maintenance rows (the
        // registered source plans re-prove assignment-current).
        for assignment in ["assignment-revoked", "assignment-foreign", "assignment-absent"] {
            let mut stale = PgOperationsSourceVisibility::new(
                &owner_actor(),
                assignment,
                "ops_agent",
                200,
            )
            .with_purchase_history(PurchaseHistory::granting());
            for (kind, source_id) in [
                ("commerce_order", "order-visible"),
                ("asset", "asset-visible"),
                ("maintenance_plan", "plan-visible"),
                ("maintenance_work", "work-visible"),
            ] {
                let hidden = stale
                    .visible(
                        Some(&mut tx),
                        &exception_row("e-stale", kind, source_id, "company"),
                    )
                    .await
                    .unwrap();
                assert!(
                    hidden.is_none(),
                    "{assignment} ({kind}/{source_id}) must hide on stale assignment"
                );
            }
        }

        // Maintenance work-context re-proof: stale revision /
        // assignment-version and unbound snapshots propagate
        // WORK_CONTEXT_CHANGED (409, never hidden); current passes
        // (main visible loop above).
        for (label, builder) in [
            ("stale-revision", Some(("session-1", 8, 3))),
            ("stale-assignment-version", Some(("session-1", 7, 99))),
            ("unbound", None),
        ] {
            let mut context_port =
                PgOperationsSourceVisibility::new(&owner_actor(), "assignment-1", "ops_agent", 200)
                    .with_purchase_history(PurchaseHistory::granting());
            if let Some((session, revision, version)) = builder {
                context_port = context_port.with_work_context(session, revision, version);
            }
            match context_port
                .visible(
                    Some(&mut tx),
                    &exception_row("e-ctx", "maintenance_plan", "plan-visible", "company"),
                )
                .await
                .unwrap_err()
            {
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e) => {
                    assert_eq!(e.kind, FailureKind::Conflict, "{label}");
                    assert_eq!(e.code, "WORK_CONTEXT_CHANGED", "{label}");
                }
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
        }

        // Asset digest recheck (TS double-read): absent first read
        // hides; drift or deletion before the recheck propagates
        // SOURCE_RECORD_CHANGED (409) through the assets owner
        // digest surface the asset branch now calls.
        assert!(
            port.visible(
                Some(&mut tx),
                &exception_row("e-asset-absent", "asset", "asset-absent", "company"),
            )
            .await
            .unwrap()
            .is_none(),
            "absent first asset read must hide"
        );
        let asset_company = erpx_platform_shared_server::public::CompanyId::new("company").unwrap();
        for drift in ["update", "delete"] {
            // The delete case needs an unreferenced row (maintenance
            // work orders FK the seeded visible asset).
            let target_id = if drift == "delete" {
                sqlx::query(
                    "INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,condition,lifecycle_status,version,created_by,created_at,updated_at) VALUES ('asset-drift','company','branch',NULL,'AST-DRIFT','Drift asset','equipment','THB',0,'good','registered',1,'maker',0,0)",
                )
                .execute(&mut *tx)
                .await
                .unwrap();
                "asset-drift"
            } else {
                "asset-visible"
            };
            let current = erpx_assets_server::public::record_source::read_record_source(
                &mut tx,
                &asset_company,
                target_id,
            )
            .await
            .unwrap()
            .unwrap();
            // The asset history guard forbids DELETE; disable it only
            // around this test-side drift mutation.
            sqlx::query("ALTER TABLE operational_assets DISABLE TRIGGER operational_asset_guard")
                .execute(&mut *tx)
                .await
                .unwrap();
            if drift == "update" {
                sqlx::query("UPDATE operational_assets SET name='Drifted asset' WHERE id='asset-visible'")
                    .execute(&mut *tx)
                    .await
                    .unwrap();
            } else {
                sqlx::query("DELETE FROM operational_assets WHERE id='asset-drift'")
                    .execute(&mut *tx)
                    .await
                    .unwrap();
            }
            match current.require_current(&mut tx).await.unwrap_err() {
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e) => {
                    assert_eq!(e.kind, FailureKind::Conflict, "{drift}");
                    assert_eq!(e.code, "SOURCE_RECORD_CHANGED", "{drift}");
                }
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            sqlx::query("ALTER TABLE operational_assets ENABLE TRIGGER operational_asset_guard")
                .execute(&mut *tx)
                .await
                .unwrap();
            // Restore the seeded row for any later assertion in this tx.
            sqlx::query(
                "INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,condition,lifecycle_status,version,created_by,created_at,updated_at) VALUES ('asset-visible','company','branch',NULL,'AST-VIS','Visible asset','equipment','THB',0,'good','registered',3,'maker',0,0) ON CONFLICT (id) DO NOTHING",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        tx.rollback().await.unwrap();
    })
    .await;
}

/// Fake Collaboration readable-post witness: 0 readable, 1 unreadable,
/// 2 forbidden denial, 3 infrastructure failure.
struct PostWitness(u8);

impl OperationsReadablePost for PostWitness {
    fn readable_post<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _actor: &'a erpx_operations_server::public::staff_tasks::StaffTaskActor,
        post_id: &'a str,
    ) -> OperationsReadFuture<'a, Option<()>, BusinessError> {
        let mode = self.0;
        Box::pin(async move {
            assert_eq!(post_id, "post-1");
            match mode {
                0 => Ok(Some(())),
                1 => Ok(None),
                2 => Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "WORK_TASK_SOURCE_UNAVAILABLE",
                    "The linked conversation source is unavailable.",
                )),
                _ => Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "TEST_POST_INFRA",
                    "Synthetic infrastructure failure.",
                )),
            }
        })
    }
}

#[tokio::test]
async fn pg_source_visibility_readable_post_witness_gates_social_origin_tasks() {
    fixture::with_database(1, |holding| async move {
        migrate(&holding).await;
        seed(&holding).await;
        sqlx::raw_sql(
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,assignee_user_id,due_at,state,version,created_at,updated_at)VALUES\
             ('task-social','company','branch',NULL,'Social task','maker','user',1790000000000,'ready',2,0,0),\
             ('task-plain','company','branch',NULL,'Plain task','maker','user',1790000000000,'ready',1,0,0);\
             INSERT INTO social_posts(id,company_id,author_id,author_name,body,state,version,created_at,updated_at)VALUES\
             ('post-1','company','maker','Maker','Team update','published',1,0,0);\
             INSERT INTO social_task_origins(post_id,task_id,source_version,source_hash,ai_draft_id,created_by,created_at)VALUES\
             ('post-1','task-social',1,'synthetic-hash',NULL,'maker',0);",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        let mut tx = serializable(&holding).await;
        let social = exception_row("e-social", "staff_task", "task-social", "company");
        let plain = exception_row("e-plain", "staff_task", "task-plain", "company");

        // Unbound delegate: social-origin task hides fail-closed, plain
        // task (no origin post) is unchanged and visible.
        let mut unbound = PgOperationsSourceVisibility::new(&actor(), "assignment-1", "ops_agent", 200)
            .with_purchase_history(PurchaseHistory::granting())
            .with_assignment_grant(GrantStub(GrantStub::ALWAYS_TRUE));
        assert!(
            unbound.visible(Some(&mut tx), &social).await.unwrap().is_none(),
            "unbound delegate must hide social-origin tasks"
        );
        let plain_view = unbound
            .visible(Some(&mut tx), &plain)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(plain_view.id, "task-plain");
        assert_eq!(plain_view.href, "/staff-tasks/task-plain");

        // Readable witness: social-origin task resolves.
        let mut readable = PgOperationsSourceVisibility::new(
            &actor(),
            "assignment-1",
            "ops_agent",
            200,
        )
        .with_readable_post(PostWitness(0))
        .with_purchase_history(PurchaseHistory::granting())
        .with_assignment_grant(GrantStub(GrantStub::ALWAYS_TRUE));
        let view = readable
            .visible(Some(&mut tx), &social)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(view.id, "task-social");
        assert_eq!(view.href, "/staff-tasks/task-social");
        assert_eq!(view.label, "Task · Social task");

        // Unreadable (None) and forbidden denials collapse to hidden.
        for mode in [1u8, 2] {
            let mut denied = PgOperationsSourceVisibility::new(
                &actor(),
                "assignment-1",
                "ops_agent",
                200,
            )
            .with_readable_post(PostWitness(mode))
            .with_purchase_history(PurchaseHistory::granting())
            .with_assignment_grant(GrantStub(GrantStub::ALWAYS_TRUE));
            assert!(
                denied
                    .visible(Some(&mut tx), &social)
                    .await
                    .unwrap()
                    .is_none(),
                "witness mode {mode} must hide"
            );
        }

        // Infrastructure failures propagate (never silently dropped).
        let mut infra = PgOperationsSourceVisibility::new(
            &actor(),
            "assignment-1",
            "ops_agent",
            200,
        )
        .with_readable_post(PostWitness(3))
        .with_purchase_history(PurchaseHistory::granting())
        .with_assignment_grant(GrantStub(GrantStub::ALWAYS_TRUE));
        let error = infra.visible(Some(&mut tx), &social).await.unwrap_err();
        assert!(format!("{error:?}").contains("TEST_POST_INFRA"));
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn queue_people_read_executes_identity_assignment_plan_verbatim() {
    fixture::with_database(1, |holding| async move {
        migrate(&holding).await;
        seed(&holding).await;
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','ops_agent','Synthetic ops agent',false,1,'active') ON CONFLICT DO NOTHING;\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES\
              ('*','ops_agent',1,'[\"records.read\"]','[]','[\"holding\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at,merged_into_id)VALUES\
              ('person-alice','alice','company','Alice A','TH','active',1,'synthetic-fixture',0,0,NULL),\
              ('person-bob','bob','company','Bob B','TH','active',1,'synthetic-fixture',0,0,NULL),\
              ('person-carol','carol','company','Carol C','TH','inactive',1,'synthetic-fixture',0,0,NULL),\
              ('person-dave','dave','company','Dave D','TH','active',1,'synthetic-fixture',0,0,'person-alice'),\
              ('person-erin','erin','other','Erin E','TH','active',1,'synthetic-fixture',0,0,NULL) ON CONFLICT DO NOTHING;\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id)VALUES\
              ('assign-alice','alice','ops_agent','[\"operations\"]','company',0,9007199254740991,NULL,3,'holding',NULL),\
              ('assign-bob','bob','ops_agent','[\"operations\"]','company',0,9007199254740991,100,3,'holding',NULL),\
              ('assign-carol','carol','ops_agent','[\"operations\"]','company',0,9007199254740991,NULL,3,'holding',NULL),\
              ('assign-dave','dave','ops_agent','[\"operations\"]','company',0,9007199254740991,NULL,3,'holding',NULL),\
              ('assign-erin','erin','ops_agent','[\"operations\"]','other',0,9007199254740991,NULL,3,'holding',NULL),\
              ('assign-frank','frank','ops_agent','[\"operations\"]','company',0,9007199254740991,NULL,3,'holding',NULL) ON CONFLICT DO NOTHING;",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        let mut tx = serializable(&holding).await;
        // Only alice survives every plan predicate: bob's assignment is
        // revoked at the read instant, carol's person is inactive, dave
        // is merged, erin is another company, frank has no people row.
        let people = read_operations_queue_people(&mut tx, "company", 200)
            .await
            .unwrap();
        assert_eq!(
            people
                .iter()
                .map(|person| (person.id.as_str(), person.name.as_str()))
                .collect::<Vec<_>>(),
            vec![("alice", "Alice A")]
        );
        // An empty company bind is refused by the registered plan itself.
        let refused = read_operations_queue_people(&mut tx, "", 200)
            .await
            .unwrap_err();
        assert!(format!("{refused:?}").contains("IDENTITY_CONTROL_READ_PLAN_INVALID"));
        tx.rollback().await.unwrap();
    })
    .await;
}

/// Queue census delta 1 (DB pin): TS candidates silently truncate at
/// `LIMIT 200` (newest first) instead of erroring, and the TS policies
/// read has no limit or count bound. 205 candidates in the actor scope
/// return exactly the newest 200 with no error.
#[tokio::test]
async fn pg_workspace_candidates_truncate_at_200_silently() {
    fixture::with_database(2, |holding| async move {
        migrate(&holding).await;
        seed(&holding).await;
        sqlx::raw_sql(
            "INSERT INTO operations_exceptions(id,company_id,branch_id,department_id,area,source_kind,source_id,source_version,source_reference_json,policy_id,policy_snapshot_json,title,issue,priority,status,owner_id,due_at,version,created_by,created_at,updated_at)\
             SELECT 'trunc-'||lpad(g::text,4,'0'),'company','branch',NULL,'service','staff_task','task-'||g,1,'{\"kind\":\"staff_task\",\"id\":\"task\"}','policy-service','{\"id\":\"policy-service\"}','Trunc task','Bulk issue','normal','open','owner',100,1,'maker',0,1000+g FROM generate_series(0,204) g;",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        let mut tx = serializable(&holding).await;
        let mut repository = PgOperationsRead::new(&mut tx);
        let mut sources = Sources { hidden: vec![] };
        let mut people = People;
        let workspace =
            operations_workspace(&actor(), &mut repository, &mut sources, &mut people, 200)
                .await
                .unwrap();
        assert_eq!(workspace.exceptions.len(), 200);
        let ids: Vec<&str> = workspace
            .exceptions
            .iter()
            .map(|view| view.row.id.as_str())
            .collect();
        // Newest-first: updated_at 1000..1204 trunc rows plus the two
        // older seeded rows compete; the newest 200 trunc rows win.
        assert_eq!(ids[0], "trunc-0204");
        assert_eq!(ids[199], "trunc-0005");
        assert!(!ids.contains(&"trunc-0004"));
        assert!(!ids.contains(&"exception-open"));
        assert!(!ids.contains(&"exception-closed"));
        tx.rollback().await.unwrap();
    })
    .await;
}

/// Queue census delta 2 (DB pin): the policies field-exclusion keeps
/// the original TS ARRAY containment semantics — only a non-empty
/// array holding nothing but `field_service_order` is excluded.
/// Mixed, empty and (never writer-produced) scalar shapes stay
/// visible; the scalar plan form would exclude only the scalar shape
/// and leak every field-only array, which no writer can produce.
#[tokio::test]
async fn pg_workspace_policies_exclude_only_field_only_arrays() {
    fixture::with_database(2, |holding| async move {
        migrate(&holding).await;
        seed(&holding).await;
        sqlx::raw_sql(
            "INSERT INTO operations_queue_policies(id,company_id,area,name,revision,source_kinds_json,target_minutes,status,created_by,reviewed_by,version,created_at,updated_at)VALUES\
             ('policy-mixed','company','mixed','Mixed queue',1,'[\"staff_task\",\"field_service_order\"]',60,'published','maker','reviewer',2,0,1),\
             ('policy-empty','company','empty','Empty queue',1,'[]',60,'published','maker','reviewer',2,0,1),\
             ('policy-scalar','company','scalar','Scalar queue',1,'\"field_service_order\"',60,'published','maker','reviewer',2,0,1);",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        let mut tx = serializable(&holding).await;
        let mut repository = PgOperationsRead::new(&mut tx);
        let mut sources = Sources { hidden: vec![] };
        let mut people = People;
        let workspace =
            operations_workspace(&actor(), &mut repository, &mut sources, &mut people, 200)
                .await
                .unwrap();
        let ids: Vec<&str> = workspace
            .policies
            .iter()
            .map(|policy| policy.id.as_str())
            .collect();
        assert!(ids.contains(&"policy-service"), "{ids:?}");
        assert!(ids.contains(&"policy-mixed"), "{ids:?}");
        assert!(ids.contains(&"policy-empty"), "{ids:?}");
        assert!(ids.contains(&"policy-scalar"), "{ids:?}");
        // Seeded field-only array policy is the one exclusion.
        assert!(!ids.contains(&"policy-field"), "{ids:?}");
        assert_eq!(ids.len(), 4, "{ids:?}");
        tx.rollback().await.unwrap();
    })
    .await;
}

/// TS parity (DB pin): policies and history reads carry no LIMIT or
/// count bound — 505 bulk policies and 501 history events pass
/// without the retired >500 errors (payload octet caps remain).
#[tokio::test]
async fn pg_workspace_policies_and_history_have_no_count_bound() {
    fixture::with_database(2, |holding| async move {
        migrate(&holding).await;
        seed(&holding).await;
        sqlx::raw_sql(
            "INSERT INTO operations_queue_policies(id,company_id,area,name,revision,source_kinds_json,target_minutes,status,created_by,reviewed_by,version,created_at,updated_at)\
             SELECT 'policy-bulk-'||lpad(g::text,4,'0'),'company','bulk','Bulk queue',1,'[\"staff_task\"]',60,'published','maker','reviewer',2,0,1 FROM generate_series(1,505) g;\
             INSERT INTO operations_exception_events(id,exception_id,version,action,actor_id,reason,status,details_json,created_at)\
             SELECT 'event-bulk-'||lpad(g::text,4,'0'),'exception-open',100+g,'open','maker','Bulk issue','open','{}',g FROM generate_series(1,500) g;",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        let mut tx = serializable(&holding).await;
        let mut repository = PgOperationsRead::new(&mut tx);
        let mut sources = Sources { hidden: vec![] };
        let mut people = People;
        let workspace =
            operations_workspace(&actor(), &mut repository, &mut sources, &mut people, 200)
                .await
                .unwrap();
        // 505 bulk + seeded policy-service; seeded policy-field excluded.
        assert_eq!(workspace.policies.len(), 506);
        let history = read_operations_history(&mut tx, "exception-open")
            .await
            .unwrap();
        // 500 bulk + seeded event-open.
        assert_eq!(history.len(), 501);
        tx.rollback().await.unwrap();
    })
    .await;
}
