use erpx_crm_server::public::activity_workspace::{
    ActivityActor, ActivityWorkspaceData, CrmWorkItem, PgActivityDirectory, PgActivityWorkspace,
    activity_work, activity_workspace,
};
use erpx_crm_server::public::collaboration_lead::{
    CollaborationLeadActor, CollaborationLeadRow, PgCollaborationLead,
    crm_collaboration_notification_lead,
};
use erpx_crm_server::public::pipeline::{
    CrmPipelineActor, CrmPipelineCustomerDirectory, CrmPipelineEntitlement,
    CrmPipelineEntitlementPort, CrmPipelineFuture, CrmPipelinePage, CrmPipelinePeopleDirectory,
    CrmPipelineQuery, PgCrmPipelineRead, crm_pipeline,
};
use erpx_crm_server::public::workspace_detail::{
    CrmReferenceCapability, CrmSupportSourcePort, CrmWorkspaceDetailActor,
    CrmWorkspaceDetailFuture, CrmWorkspaceDetailRepository, CrmWorkspacePurchases,
    CrmWorkspacePurchasePort, CrmWorkspaceScope, PgCrmWorkspaceDetail, crm_detail, crm_workspace,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    collections::BTreeMap,
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    }
}

fn denied(error: PgTransactionError<BusinessError>, kind: FailureKind, code: &str) {
    let error = business(error);
    assert_eq!(error.kind, kind);
    assert_eq!(error.code, code);
}

fn pipeline_actor(
    company: &str,
    branch: Option<&str>,
    permissions: &[&str],
) -> CrmPipelineActor {
    CrmPipelineActor {
        user_id: "owner".into(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: None,
        permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
        modules: vec!["crm".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn collab_actor(company: &str) -> CollaborationLeadActor {
    CollaborationLeadActor {
        user_id: "owner".into(),
        company_id: CompanyId::new(company).unwrap(),
        permissions: vec!["commerce.read".into()],
        modules: vec!["crm".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn workspace_actor(company: &str, branch: Option<&str>) -> CrmWorkspaceDetailActor {
    CrmWorkspaceDetailActor {
        user_id: "owner".into(),
        assignment_id: "ws-grant".into(),
        role: "ws_sales".into(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(str::to_owned),
        department_id: None,
        permissions: vec!["commerce.read".into(), "commerce.sales".into()],
        modules: vec!["crm".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn activity_actor() -> ActivityActor {
    ActivityActor {
        user_id: "owner".into(),
        company_id: "company".into(),
        branch_id: Some("branch".into()),
        department_id: None,
        can_sales: true,
        can_manage: true,
        has_read: true,
        same_person_ids: vec![],
    }
}

async fn migrate(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn setup(pool: &DatabasePool) {
    migrate(pool).await;
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('branch','branch','branch','Branch','company','company',NULL,'active',1),\
         ('other-branch','branch','other-branch','Other branch','company','company',NULL,'active',1),\
         ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1),\
         ('foreign-branch','branch','foreign-branch','Foreign branch','foreign','foreign',NULL,'active',1);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','ws_sales','Workspace sales',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','ws_sales',1,'[\"commerce.read\",\"commerce.sales\",\"commerce.approve\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\n         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','ws_other','Workspace other',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','ws_other',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('ws-grant','owner','ws_sales','[]','company',0,9007199254740991,1,'holding');\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('ws-person','owner','company','Owner Name','TH','fixture',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES('ws-engagement','ws-person','company','employee','salaried','active','2000-01-01','Sales','THB','fixture',0,0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('ws-grant-other','other','ws_other','[]','company',0,9007199254740991,1,'holding');\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('ws-person-other','other','company','Other Name','TH','fixture',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES('ws-engagement-other','ws-person-other','company','employee','salaried','active','2000-01-01','Sales','THB','fixture',0,0);\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES \
         ('customer','company','customer','C1','Acme Customer','THB','active',1,10,10),\
         ('foreign-customer','foreign','customer','C1','Foreign Customer','USD','active',1,10,10);\
         INSERT INTO crm_leads(id,company_id,branch_id,department_id,title,contact_name,contact_detail,source,brief,owner_id,due_date,status,version,created_by,created_at,updated_at) VALUES \
         ('lead','company','branch',NULL,'Exit lead','Customer','Contact','Staff','Brief','owner','2026-12-01','open',1,'maker',1,100),\
         ('lead2','company','branch',NULL,'Second exit lead','Customer','Contact','Staff','Brief','stranger','2026-12-02','open',1,'maker',1,90),\
         ('lead-opp','company','branch',NULL,'Exit opportunity lead','Customer','Contact','Staff','Brief','owner','2026-12-10','qualified',2,'maker',1,80),\
         ('lead-foreign','foreign','foreign-branch',NULL,'Foreign exit lead','Customer','Contact','Staff','Brief','owner','2026-12-03','open',1,'maker',1,70);\
         INSERT INTO crm_opportunities(id,lead_id,customer_id,stage,expected_minor,currency,close_date,version,created_by,created_at,updated_at) VALUES \
         ('opp-exit','lead-opp','customer','discovery',1000,'THB','2026-12-20',1,'owner',1,80);\
         INSERT INTO crm_lead_activities(id,company_id,lead_id,activity_type,subject,details,owner_id,due_date,status,outcome,version,created_by,created_at,updated_at) VALUES \
         ('activity','company','lead','call','Exit call','Discuss','owner','2026-11-20','open',NULL,1,'owner',1,2),\
         ('activity-f','foreign','lead-foreign','call','Foreign call','Discuss','owner','2026-11-20','open',NULL,1,'owner',1,2);\
         INSERT INTO crm_lead_activity_events(id,activity_id,version,action,actor_id,owner_id,due_date,note,snapshot_json,created_at) VALUES \
         ('event-activity','activity',1,'create','owner','owner','2026-11-20','Created','{}',1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

struct People;

impl CrmPipelinePeopleDirectory for People {
    type Error = BusinessError;

    fn names<'a>(
        &'a mut self,
        _company_id: &'a str,
        user_ids: &'a [String],
    ) -> CrmPipelineFuture<'a, BTreeMap<String, String>, Self::Error> {
        Box::pin(async move {
            Ok(user_ids
                .iter()
                .map(|id| (id.clone(), format!("Staff {id}")))
                .collect())
        })
    }
}

struct Customers;

impl CrmPipelineCustomerDirectory for Customers {
    type Error = BusinessError;

    fn names<'a>(
        &'a mut self,
        _company_id: &'a str,
        customer_ids: &'a [String],
    ) -> CrmPipelineFuture<'a, BTreeMap<String, String>, Self::Error> {
        Box::pin(async move {
            Ok(customer_ids
                .iter()
                .map(|id| (id.clone(), format!("Customer {id}")))
                .collect())
        })
    }
}

struct Packages {
    revision: String,
    history: bool,
}

impl CrmPipelineEntitlementPort for Packages {
    type Error = BusinessError;

    fn entitlement<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> CrmPipelineFuture<'a, CrmPipelineEntitlement, Self::Error> {
        Box::pin(async move {
            Ok(CrmPipelineEntitlement {
                enforced: true,
                history_allowed: self.history,
                new_work: true,
                settle_existing: true,
                revision: self.revision.clone(),
            })
        })
    }
}

struct Purchases;

impl CrmWorkspacePurchasePort for Purchases {
    type Error = BusinessError;

    fn purchases<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, CrmWorkspacePurchases, Self::Error> {
        Box::pin(async move { Ok(CrmWorkspacePurchases::billing_disabled()) })
    }
}

struct Ports<'a> {
    connection: &'a mut PgConnection,
}

impl CrmWorkspaceDetailRepository for Ports<'_> {
    type Error = PgTransactionError<BusinessError>;

    fn records<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        lead_id: Option<&'a str>,
        filtered: bool,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.records(company_id, branch_id, department_id, lead_id, filtered)
                .await
        })
    }

    fn branches<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.branches(company_id, branch_id).await
        })
    }

    fn campaigns<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.campaigns(company_id).await
        })
    }

    fn currency<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.currency(company_id).await
        })
    }

    fn recipients<'a>(
        &'a mut self,
        company_id: &'a str,
        lead_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.recipients(company_id, lead_id).await
        })
    }

    fn customers<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.customers(company_id).await
        })
    }

    fn quotes<'a>(
        &'a mut self,
        company_id: &'a str,
        customer_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.quotes(company_id, customer_id, branch_id, department_id)
                .await
        })
    }

    fn sales<'a>(
        &'a mut self,
        company_id: &'a str,
        quote_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.sales(company_id, quote_id).await
        })
    }

    fn guest_candidates<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.guest_candidates(company_id, branch_id).await
        })
    }

    fn reservations<'a>(
        &'a mut self,
        contact_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.reservations(contact_id, company_id, branch_id).await
        })
    }

    fn source_orders<'a>(
        &'a mut self,
        company_id: &'a str,
        account_customer_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.source_orders(company_id, account_customer_id, branch_id, department_id)
                .await
        })
    }

    fn source_followups<'a>(
        &'a mut self,
        company_id: &'a str,
        account_customer_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.source_followups(company_id, account_customer_id, branch_id, department_id)
                .await
        })
    }

    fn purchase_source_lead<'a>(
        &'a mut self,
        lead_id: &'a str,
        company_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> CrmWorkspaceDetailFuture<'a, Option<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.purchase_source_lead(lead_id, company_id, branch_id, department_id)
                .await
        })
    }

    fn opportunity_lead_exists<'a>(
        &'a mut self,
        lead_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.opportunity_lead_exists(lead_id).await
        })
    }

    fn purchase_opportunity_exists<'a>(
        &'a mut self,
        lead_id: &'a str,
        company_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.purchase_opportunity_exists(lead_id, company_id).await
        })
    }

    fn assignment_allowed_commerce_read<'a>(
        &'a mut self,
        actor: &'a CrmWorkspaceDetailActor,
        scope: &'a CrmWorkspaceScope,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.assignment_allowed_commerce_read(actor, scope).await
        })
    }

    fn reference_allowed<'a>(
        &'a mut self,
        actor: &'a CrmWorkspaceDetailActor,
        capability: CrmReferenceCapability,
    ) -> CrmWorkspaceDetailFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.reference_allowed(actor, capability).await
        })
    }

    fn history<'a>(
        &'a mut self,
        lead_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move {
            let mut repo = PgCrmWorkspaceDetail::new(&mut *self.connection);
            repo.history(lead_id).await
        })
    }
}

impl CrmSupportSourcePort for Ports<'_> {
    type Error = PgTransactionError<BusinessError>;

    fn customer_source_cases<'a>(
        &'a mut self,
        _customer_id: &'a str,
    ) -> CrmWorkspaceDetailFuture<'a, Vec<Value>, Self::Error> {
        Box::pin(async move { Ok(Vec::new()) })
    }
}

struct ActivityPorts<'a> {
    connection: &'a mut PgConnection,
}

impl erpx_crm_server::public::activity_workspace::ActivityWorkspaceRepository
    for ActivityPorts<'_>
{
    type Error = PgTransactionError<BusinessError>;

    fn lead<'a>(
        &'a mut self,
        actor: &'a ActivityActor,
        lead_id: &'a str,
    ) -> erpx_crm_server::public::activity_workspace::ActivityWorkspaceFuture<
        'a,
        Option<erpx_crm_server::public::activity_workspace::CrmLeadRow>,
        Self::Error,
    > {
        Box::pin(async move {
            let mut repo = PgActivityWorkspace::new(&mut *self.connection);
            repo.lead(actor, lead_id).await
        })
    }

    fn activities<'a>(
        &'a mut self,
        actor: &'a ActivityActor,
        lead_id: &'a str,
    ) -> erpx_crm_server::public::activity_workspace::ActivityWorkspaceFuture<
        'a,
        Vec<erpx_crm_server::public::activity_workspace::CrmActivityRow>,
        Self::Error,
    > {
        Box::pin(async move {
            let mut repo = PgActivityWorkspace::new(&mut *self.connection);
            repo.activities(actor, lead_id).await
        })
    }

    fn history<'a>(
        &'a mut self,
        actor: &'a ActivityActor,
        lead_id: &'a str,
    ) -> erpx_crm_server::public::activity_workspace::ActivityWorkspaceFuture<
        'a,
        Vec<erpx_crm_server::public::activity_workspace::ActivityHistoryRow>,
        Self::Error,
    > {
        Box::pin(async move {
            let mut repo = PgActivityWorkspace::new(&mut *self.connection);
            repo.history(actor, lead_id).await
        })
    }

    fn work_rows<'a>(
        &'a mut self,
        actor: &'a ActivityActor,
    ) -> erpx_crm_server::public::activity_workspace::ActivityWorkspaceFuture<
        'a,
        Vec<erpx_crm_server::public::activity_workspace::CrmActivityRow>,
        Self::Error,
    > {
        Box::pin(async move {
            let mut repo = PgActivityWorkspace::new(&mut *self.connection);
            repo.work_rows(actor).await
        })
    }
}

impl erpx_crm_server::public::activity_workspace::ActivityWorkspaceDirectory for ActivityPorts<'_> {
    type Error = PgTransactionError<BusinessError>;

    fn recipients<'a>(
        &'a mut self,
        company_id: &'a str,
        lead_id: &'a str,
    ) -> erpx_crm_server::public::activity_workspace::ActivityWorkspaceFuture<
        'a,
        Vec<erpx_crm_server::public::activity_workspace::ActivityRecipient>,
        Self::Error,
    > {
        Box::pin(async move {
            let mut directory = PgActivityDirectory::new(&mut *self.connection);
            directory.recipients(company_id, lead_id).await
        })
    }
}

async fn pipeline(
    pool: &DatabasePool,
    actor: CrmPipelineActor,
    query: CrmPipelineQuery,
    revision: &str,
    history: bool,
) -> Result<CrmPipelinePage, PgTransactionError<BusinessError>> {
    let revision = revision.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let query = query.clone();
            let revision = revision.clone();
            Box::pin(async move {
                let mut reader = PgCrmPipelineRead::new(connection);
                let mut people = People;
                let mut customers = Customers;
                let mut packages = Packages {
                    revision: revision.clone(),
                    history,
                };
                crm_pipeline(
                    &actor,
                    &query,
                    &mut reader,
                    &mut people,
                    &mut customers,
                    &mut packages,
                    NOW,
                )
                .await
            })
        })
        .await
}

async fn workspace(
    pool: &DatabasePool,
    actor: CrmWorkspaceDetailActor,
) -> Result<Value, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            Box::pin(async move {
                let mut repo = PgCrmWorkspaceDetail::new(connection);
                let mut purchases = Purchases;
                crm_workspace(&actor, &mut repo, &mut purchases, NOW).await
            })
        })
        .await
}

async fn detail(
    pool: &DatabasePool,
    actor: CrmWorkspaceDetailActor,
    lead_id: &str,
) -> Result<Value, PgTransactionError<BusinessError>> {
    let lead_id = lead_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let lead_id = lead_id.clone();
            Box::pin(async move {
                let mut ports = Ports { connection };
                let mut purchases = Purchases;
                crm_detail(&actor, &lead_id, false, &mut ports, &mut purchases, NOW).await
            })
        })
        .await
}

async fn collab(
    pool: &DatabasePool,
    actor: CollaborationLeadActor,
    record_id: &str,
) -> Result<Option<CollaborationLeadRow>, PgTransactionError<BusinessError>> {
    let record_id = record_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let record_id = record_id.clone();
            Box::pin(async move {
                let mut repo = PgCollaborationLead::new(connection);
                crm_collaboration_notification_lead(&actor, &record_id, &mut repo, NOW).await
            })
        })
        .await
}

async fn activities(
    pool: &DatabasePool,
    actor: ActivityActor,
    lead_id: &str,
) -> Result<ActivityWorkspaceData, PgTransactionError<BusinessError>> {
    let mut rows = pool.raw().begin().await.unwrap();
    let mut directory_connection = pool.raw().begin().await.unwrap();
    for connection in [&mut rows, &mut directory_connection] {
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut **connection)
            .await
            .unwrap();
    }
    let mut repository = PgActivityWorkspace::new(&mut rows);
    let mut directory = PgActivityDirectory::new(&mut directory_connection);
    let result = activity_workspace(&actor, lead_id, &mut repository, &mut directory).await;
    rows.rollback().await.unwrap();
    directory_connection.rollback().await.unwrap();
    result
}

async fn work(
    pool: &DatabasePool,
    actor: ActivityActor,
) -> Result<Vec<CrmWorkItem>, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            Box::pin(async move {
                let mut ports = ActivityPorts { connection };
                activity_work(&actor, &mut ports).await
            })
        })
        .await
}

fn with_database<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    sqlx::test_block_on(async move {
        let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
            .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert!(matches!(admin_options.get_port(), 5432 | 49152));
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let mut admin = PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_DATABASE.fetch_add(1, Ordering::SeqCst)
        );
        let name = format!("erpx_dev_rust_crmexit_{token}");
        let lease = format!("erpx-rust-crm-exit-test:{token}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        test(pool.clone()).await;
        pool.close().await;
        let ownership = sqlx::query(
            "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1",
        )
        .bind(&name)
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
        assert_eq!(ownership.get::<String, _>("lease"), lease);
        for attempt in 0..30 {
            match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut admin)
                .await
            {
                Ok(_) => break,
                Err(error)
                    if error.as_database_error().and_then(|e| e.code()).as_deref()
                        == Some("55006")
                        && attempt < 29 =>
                {
                    std::thread::sleep(Duration::from_millis(100))
                }
                Err(error) => panic!(
                    "owned test database cleanup failed (SQLSTATE {:?})",
                    error.as_database_error().and_then(|e| e.code())
                ),
            }
        }
    });
}

#[test]
fn pipeline_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let granted = pipeline_actor("company", Some("branch"), &["commerce.read", "commerce.sales"]);
            let first = pipeline(&pool, granted.clone(), CrmPipelineQuery::default(), "7", true)
                .await
                .unwrap();
            let ids: Vec<&str> = first.items.iter().map(|row| row.id.as_str()).collect();
            assert_eq!(ids, vec!["lead", "lead2", "lead-opp"]);
            assert!(first.items.iter().all(|row| row.company_id == "company"));
            assert_eq!(
                first.items[0].owner_name.as_deref(),
                Some("Staff owner")
            );
            assert!(first.forecast.contains_key("THB"));
            assert!(first.can_create);
            assert!(!first.has_more);
            assert!(first.next_cursor.is_none());
            let second = pipeline(&pool, granted.clone(), CrmPipelineQuery::default(), "7", true)
                .await
                .unwrap();
            assert_eq!(
                serde_json::to_value(&first).unwrap(),
                serde_json::to_value(&second).unwrap()
            );
            let searched = pipeline(
                &pool,
                granted.clone(),
                CrmPipelineQuery {
                    search: "Exit opportunity".into(),
                    ..CrmPipelineQuery::default()
                },
                "7",
                true,
            )
            .await
            .unwrap();
            assert_eq!(searched.items.len(), 1);
            assert_eq!(searched.items[0].id, "lead-opp");
            assert_eq!(searched.items[0].stage.as_deref(), Some("discovery"));
            let foreign = pipeline(
                &pool,
                pipeline_actor("foreign", Some("foreign-branch"), &["commerce.read"]),
                CrmPipelineQuery::default(),
                "7",
                true,
            )
            .await
            .unwrap();
            assert_eq!(foreign.items.len(), 1);
            assert_eq!(foreign.items[0].id, "lead-foreign");
            let ghost = pipeline(
                &pool,
                pipeline_actor("ghost", None, &["commerce.read"]),
                CrmPipelineQuery::default(),
                "7",
                true,
            )
            .await
            .unwrap();
            assert!(ghost.items.is_empty());
            let unmatched = pipeline(
                &pool,
                granted.clone(),
                CrmPipelineQuery {
                    search: "NO-SUCH-LEAD".into(),
                    ..CrmPipelineQuery::default()
                },
                "7",
                true,
            )
            .await
            .unwrap();
            assert!(unmatched.items.is_empty());
            assert!(!unmatched.has_more);
            denied(
                pipeline(
                    &pool,
                    pipeline_actor("company", Some("branch"), &["commerce.sales"]),
                    CrmPipelineQuery::default(),
                    "7",
                    true,
                )
                .await
                .unwrap_err(),
                FailureKind::Forbidden,
                "CRM_PERMISSION_REQUIRED",
            );
            let mut module_denied = granted.clone();
            module_denied.modules = vec!["marketing".into()];
            denied(
                pipeline(
                    &pool,
                    module_denied,
                    CrmPipelineQuery::default(),
                    "7",
                    true,
                )
                .await
                .unwrap_err(),
                FailureKind::Forbidden,
                "CRM_MODULE_FORBIDDEN",
            );
            let mut expired = granted.clone();
            expired.expires_at = NOW.get();
            denied(
                pipeline(
                    &pool,
                    expired,
                    CrmPipelineQuery::default(),
                    "7",
                    true,
                )
                .await
                .unwrap_err(),
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
            );
            denied(
                pipeline(
                    &pool,
                    granted.clone(),
                    CrmPipelineQuery {
                        stage: Some("bogus".into()),
                        ..CrmPipelineQuery::default()
                    },
                    "7",
                    true,
                )
                .await
                .unwrap_err(),
                FailureKind::InvalidInput,
                "CRM_PIPELINE_STAGE_INVALID",
            );
            denied(
                pipeline(
                    &pool,
                    granted.clone(),
                    CrmPipelineQuery {
                        cursor: Some("bogus-cursor".into()),
                        ..CrmPipelineQuery::default()
                    },
                    "7",
                    true,
                )
                .await
                .unwrap_err(),
                FailureKind::InvalidInput,
                "CRM_PIPELINE_CURSOR_INVALID",
            );
            denied(
                pipeline(&pool, granted.clone(), CrmPipelineQuery::default(), "", true)
                    .await
                    .unwrap_err(),
                FailureKind::Unavailable,
                "CRM_PIPELINE_ENTITLEMENT_UNPROVEN",
            );
            denied(
                pipeline(&pool, granted.clone(), CrmPipelineQuery::default(), "7", false)
                    .await
                    .unwrap_err(),
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
            );
            sqlx::query("UPDATE crm_leads SET title='Renamed exit lead' WHERE id='lead'")
                .execute(pool.raw())
                .await
                .unwrap();
            let renamed = pipeline(
                &pool,
                granted,
                CrmPipelineQuery {
                    search: "Renamed exit".into(),
                    ..CrmPipelineQuery::default()
                },
                "7",
                true,
            )
            .await
            .unwrap();
            assert_eq!(renamed.items.len(), 1);
            assert_eq!(renamed.items[0].id, "lead");
            assert_eq!(renamed.items[0].title, "Renamed exit lead");
        })
    });
}

#[test]
fn workspace_detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let granted = workspace_actor("company", Some("branch"));
            let first = workspace(&pool, granted.clone()).await.unwrap();
            let item_ids: Vec<&str> = first["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|row| row.get("id").and_then(Value::as_str))
                .collect();
            assert_eq!(item_ids, vec!["lead", "lead2", "lead-opp"]);
            assert_eq!(first["canCreate"], true);
            assert!(first["branches"].as_array().unwrap().len() >= 1);
            let second = workspace(&pool, granted.clone()).await.unwrap();
            assert_eq!(first, second);
            let first_detail = detail(&pool, granted.clone(), "lead").await.unwrap();
            assert_eq!(first_detail["row"]["id"], "lead");
            assert_eq!(first_detail["row"]["title"], "Exit lead");
            assert_eq!(first_detail["row"]["status"], "open");
            assert_eq!(first_detail["canAct"], true);
            assert_eq!(first_detail["canManage"], false);
            assert!(first_detail["history"].as_array().unwrap().is_empty());
            let second_detail = detail(&pool, granted.clone(), "lead").await.unwrap();
            assert_eq!(first_detail, second_detail);
            denied(
                detail(&pool, granted.clone(), "missing-lead")
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "CRM_LEAD_NOT_FOUND",
            );
            denied(
                detail(&pool, granted.clone(), "lead-foreign")
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "CRM_LEAD_NOT_FOUND",
            );
            denied(
                detail(
                    &pool,
                    workspace_actor("foreign", Some("foreign-branch")),
                    "lead",
                )
                .await
                .unwrap_err(),
                FailureKind::NotFound,
                "CRM_LEAD_NOT_FOUND",
            );
            let mut no_permission = granted.clone();
            no_permission.permissions = vec!["commerce.sales".into()];
            denied(
                workspace(&pool, no_permission.clone())
                    .await
                    .unwrap_err(),
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
            );
            denied(
                detail(&pool, no_permission, "lead")
                    .await
                    .unwrap_err(),
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
            );
            let mut module_denied = granted.clone();
            module_denied.modules = vec!["sales".into()];
            denied(
                workspace(&pool, module_denied)
                    .await
                    .unwrap_err(),
                FailureKind::Forbidden,
                "CRM_MODULE_FORBIDDEN",
            );
            let mut expired = granted.clone();
            expired.expires_at = NOW.get();
            denied(
                detail(&pool, expired, "lead")
                    .await
                    .unwrap_err(),
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
            );
            sqlx::query("UPDATE crm_leads SET title='Renamed detail lead' WHERE id='lead'")
                .execute(pool.raw())
                .await
                .unwrap();
            let renamed = detail(&pool, granted, "lead").await.unwrap();
            assert_eq!(renamed["row"]["id"], "lead");
            assert_eq!(renamed["row"]["title"], "Renamed detail lead");
        })
    });
}

#[test]
fn collaboration_lead_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let granted = collab_actor("company");
            let first = collab(&pool, granted.clone(), "activity").await.unwrap();
            assert_eq!(
                first,
                Some(CollaborationLeadRow {
                    lead_id: "lead".into()
                })
            );
            let second = collab(&pool, granted.clone(), "activity").await.unwrap();
            assert_eq!(first, second);
            assert_eq!(
                collab(&pool, granted.clone(), "missing-activity")
                    .await
                    .unwrap(),
                None
            );
            assert_eq!(
                collab(&pool, granted.clone(), "activity-f")
                    .await
                    .unwrap(),
                None
            );
            assert_eq!(
                collab(&pool, collab_actor("foreign"), "activity")
                    .await
                    .unwrap(),
                None
            );
            assert_eq!(
                collab(&pool, collab_actor("foreign"), "activity-f")
                    .await
                    .unwrap(),
                Some(CollaborationLeadRow {
                    lead_id: "lead-foreign".into()
                })
            );
            let mut no_permission = granted.clone();
            no_permission.permissions = vec!["commerce.sales".into()];
            denied(
                collab(&pool, no_permission, "activity")
                    .await
                    .unwrap_err(),
                FailureKind::Forbidden,
                "CRM_PERMISSION_REQUIRED",
            );
            let mut module_denied = granted.clone();
            module_denied.modules = vec!["marketing".into()];
            denied(
                collab(&pool, module_denied, "activity")
                    .await
                    .unwrap_err(),
                FailureKind::Forbidden,
                "CRM_MODULE_FORBIDDEN",
            );
            let mut expired = granted.clone();
            expired.expires_at = NOW.get();
            denied(
                collab(&pool, expired, "activity")
                    .await
                    .unwrap_err(),
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
            );
            denied(
                collab(&pool, granted.clone(), "")
                    .await
                    .unwrap_err(),
                FailureKind::InvalidInput,
                "CRM_COLLAB_LEAD_REQUEST_INVALID",
            );
            let rejected = sqlx::query(
                "UPDATE crm_lead_activities SET lead_id='lead2' WHERE id='activity'",
            )
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                rejected.as_database_error().and_then(|e| e.code()).as_deref(),
                Some("23514")
            );
            sqlx::query("UPDATE crm_lead_activities SET details='Discussed' WHERE id='activity'")
                .execute(pool.raw())
                .await
                .unwrap();
            assert_eq!(
                collab(&pool, granted, "activity").await.unwrap(),
                Some(CollaborationLeadRow {
                    lead_id: "lead".into()
                })
            );
        })
    });
}

#[test]
fn activity_workspace_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let granted = activity_actor();
            let first = activities(&pool, granted.clone(), "lead").await.unwrap();
            let value = serde_json::to_value(&first).unwrap();
            assert_eq!(value["lead"]["id"], "lead");
            assert_eq!(value["canCreate"], true);
            assert_eq!(value["items"].as_array().unwrap().len(), 1);
            assert_eq!(value["items"][0]["id"], "activity");
            assert_eq!(value["items"][0]["subject"], "Exit call");
            assert_eq!(value["items"][0]["owner_name"], "Owner Name");
            assert_eq!(
                value["recipients"],
                serde_json::json!([{"id": "owner", "name": "Owner Name"}])
            );
            assert_eq!(first.history.len(), 1);
            assert_eq!(first.history[0].activity_id, "activity");
            let second = activities(&pool, granted.clone(), "lead").await.unwrap();
            assert_eq!(first, second);
            let work_rows = work(&pool, granted.clone()).await.unwrap();
            assert_eq!(work_rows.len(), 1);
            assert_eq!(work_rows[0].id, "activity");
            assert_eq!(work_rows[0].queue, "todo");
            denied(
                activities(&pool, granted.clone(), "missing-lead")
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "CRM_LEAD_NOT_FOUND",
            );
            let mut other_branch = granted.clone();
            other_branch.branch_id = Some("other-branch".into());
            denied(
                activities(&pool, other_branch, "lead")
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "CRM_LEAD_NOT_FOUND",
            );
            let mut foreign = granted.clone();
            foreign.company_id = "foreign".into();
            foreign.branch_id = Some("foreign-branch".into());
            denied(
                activities(&pool, foreign.clone(), "lead")
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "CRM_LEAD_NOT_FOUND",
            );
            denied(
                activities(&pool, granted.clone(), "lead-foreign")
                    .await
                    .unwrap_err(),
                FailureKind::NotFound,
                "CRM_LEAD_NOT_FOUND",
            );
            let foreign_own = activities(&pool, foreign, "lead-foreign").await.unwrap();
            let foreign_value = serde_json::to_value(&foreign_own).unwrap();
            assert_eq!(foreign_value["lead"]["id"], "lead-foreign");
            assert_eq!(foreign_value["items"].as_array().unwrap().len(), 1);
            assert_eq!(foreign_value["items"][0]["id"], "activity-f");
            let mut no_read = granted.clone();
            no_read.has_read = false;
            denied(
                activities(&pool, no_read.clone(), "lead")
                    .await
                    .unwrap_err(),
                FailureKind::Forbidden,
                "CRM_ACTIVITY_READ_REQUIRED",
            );
            assert!(work(&pool, no_read).await.unwrap().is_empty());
            let rejected = sqlx::query(
                "UPDATE crm_lead_activities SET subject='Renamed exit call' WHERE id='activity'",
            )
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                rejected.as_database_error().and_then(|e| e.code()).as_deref(),
                Some("23514")
            );
            sqlx::query("UPDATE crm_lead_activities SET details='Renamed details' WHERE id='activity'")
                .execute(pool.raw())
                .await
                .unwrap();
            let renamed = activities(&pool, granted, "lead").await.unwrap();
            let renamed_value = serde_json::to_value(&renamed).unwrap();
            assert_eq!(renamed_value["items"][0]["subject"], "Exit call");
            assert_eq!(renamed_value["items"][0]["details"], "Renamed details");
        })
    });
}




