//! Native CRM activity workspace read over real migrated PostgreSQL.
//!
//! Owner-side parity only: the exact repository/directory SELECTs are exercised
//! on the caller's serializable unit and their projected JSON is compared with
//! the retained TypeScript reader shape. No composition, purchase gate,
//! Workflow ledger, selected-actor authority or browser evidence is claimed.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_crm_server::public::activity_workspace::{
    ActivityActor, PgActivityDirectory, PgActivityWorkspace, activity_work, activity_workspace,
    due_date_millis,
};
use erpx_crm_server::public::collaboration_lead::{
    CollaborationLeadActor, PgCollaborationLead, crm_collaboration_notification_lead,
};
use erpx_crm_server::public::crm_work::{CrmSalesPurchase, PgCrmWork, crm_work};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    // Current Identity assignment, People workforce facts and one eligible
    // salesperson; a second company user holds only a non-sales assignment
    // (ineligible owner, and must not appear in workspace recipients).
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
          ('company','company','company','Company',NULL,'company',NULL,'active',1),\
          ('branch','branch','branch','Branch','company','company',NULL,'active',1),\
          ('other','branch','other','Other','company','company',NULL,'active',1);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','ws_sales','Workspace sales',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','ws_sales',1,'[\"commerce.read\",\"commerce.sales\",\"commerce.approve\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','ws_other','Workspace other',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','ws_other',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('ws-grant','owner','ws_sales','[]','company',0,9007199254740991,1,'holding');\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('ws-person','owner','company','Owner Name','TH','fixture',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES('ws-engagement','ws-person','company','employee','salaried','active','2000-01-01','Sales','THB','fixture',0,0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('ws-grant-other','other','ws_other','[]','company',0,9007199254740991,1,'holding');\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('ws-person-other','other','company','Other Name','TH','fixture',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES('ws-engagement-other','ws-person-other','company','employee','salaried','active','2000-01-01','Sales','THB','fixture',0,0);\
         INSERT INTO crm_leads(id,company_id,branch_id,department_id,title,contact_name,contact_detail,source,brief,owner_id,due_date,status,version,created_by,created_at,updated_at) VALUES \
          ('lead','company','branch',NULL,'Lead','Customer','Contact','Staff','Brief','owner','2026-12-01','open',1,'maker',1,1),\
          ('lead2','company','branch',NULL,'Second lead','Customer','Contact','Staff','Brief','stranger','2026-12-02','open',1,'maker',1,1);\
         INSERT INTO crm_lead_activities(id,company_id,lead_id,activity_type,subject,details,owner_id,due_date,status,outcome,version,created_by,created_at,updated_at) VALUES \
          ('activity','company','lead','call','Call','Discuss','owner','2026-11-20','open',NULL,1,'owner',1,2),\
          ('other-activity','company','lead2','email','Email','Follow up','stranger','2026-11-21','open',NULL,1,'maker',1,2);\
         INSERT INTO crm_lead_activity_events(id,activity_id,version,action,actor_id,owner_id,due_date,note,snapshot_json,created_at) VALUES \
          ('event-activity','activity',1,'create','owner','owner','2026-11-20','Created','{}',1),\
          ('event-other','other-activity',1,'create','maker','stranger','2026-11-21','Created','{}',1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn actor() -> ActivityActor {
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

#[tokio::test]
async fn native_workspace_and_work_match_the_retained_reader_shape() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut rows_connection = pool.raw().begin().await.unwrap();
        let mut directory_connection = pool.raw().begin().await.unwrap();
        for connection in [&mut rows_connection, &mut directory_connection] {
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut **connection)
                .await
                .unwrap();
        }
        let a = actor();
        let mut repository = PgActivityWorkspace::new(&mut rows_connection);
        let mut directory = PgActivityDirectory::new(&mut directory_connection);
        let data = activity_workspace(&a, "lead", &mut repository, &mut directory)
            .await
            .unwrap();

        let value = serde_json::to_value(&data).unwrap();
        assert_eq!(
            value["lead"],
            serde_json::json!({
                "id": "lead", "title": "Lead", "status": "open", "stage": null, "version": 1
            })
        );
        assert_eq!(value["canCreate"], true);
        assert_eq!(value["canManage"], true);
        assert_eq!(value["items"].as_array().unwrap().len(), 1);
        assert_eq!(
            value["items"][0],
            serde_json::json!({
                "id": "activity", "company_id": "company", "lead_id": "lead",
                "activity_type": "call", "subject": "Call", "details": "Discuss",
                "owner_id": "owner", "due_date": "2026-11-20", "status": "open", "outcome": null,
                "version": 1, "created_by": "owner", "created_at": 1, "updated_at": 2,
                "lead_title": "Lead", "lead_status": "open", "lead_stage": null,
                "branch_id": "branch", "department_id": null, "owner_name": "Owner Name",
                "owner_eligible": 1, "ownerEligible": true, "canComplete": true,
                "canManage": true, "canChange": true
            })
        );
        assert_eq!(
            value["recipients"],
            serde_json::json!([
                {"id": "owner", "name": "Owner Name"}
            ])
        );
        assert_eq!(data.history.len(), 1);
        assert_eq!(
            serde_json::to_value(&data.history[0]).unwrap(),
            serde_json::json!({
                "id": "event-activity", "activity_id": "activity", "version": 1,
                "action": "create", "actor_id": "owner", "owner_id": "owner",
                "due_date": "2026-11-20", "note": "Created",
                "snapshot_json": {}, "created_at": 1
            })
        );

        // The second lead's owner has no active sales assignment: ineligible
        // owner, no completion control, but the manager still sees a row.
        let other = activity_workspace(&a, "lead2", &mut repository, &mut directory)
            .await
            .unwrap();
        let other_value = serde_json::to_value(&other).unwrap();
        assert_eq!(other_value["items"][0]["owner_eligible"], 0);
        assert_eq!(other_value["items"][0]["ownerEligible"], false);
        assert_eq!(other_value["items"][0]["canComplete"], false);
        assert_eq!(other_value["items"][0]["canChange"], true);
        assert_eq!(other_value["history"][0]["activity_id"], "other-activity");

        let work = activity_work(&a, &mut repository).await.unwrap();
        assert_eq!(work.len(), 2);
        let work_value = serde_json::to_value(&work).unwrap();
        assert_eq!(work_value[0]["type"], "crm_activity");
        assert_eq!(work_value[0]["queue"], "todo");
        assert_eq!(work_value[0]["href"], "/crm/lead#crm-activities");
        assert_eq!(work_value[0]["dueAt"], due_date_millis("2026-11-20"));
        assert!(work_value[0]["blocker"].is_null());
        assert_eq!(work_value[1]["queue"], "waiting");
        assert_eq!(
            work_value[1]["blocker"],
            "Assigned owner is no longer eligible; a sales manager must reassign with a reason"
        );

        rows_connection.rollback().await.unwrap();
        directory_connection.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn scoped_read_requires_current_unit_and_in_scope_lead() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;

        // A non-serializable unit is refused before any row is observed.
        let mut plain = pool.raw().begin().await.unwrap();
        let denied = PgActivityWorkspace::new(&mut plain)
            .lead(&actor(), "lead")
            .await;
        assert!(matches!(denied, Err(PgTransactionError::Persistence(_))));
        plain.rollback().await.unwrap();

        let mut connection = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *connection)
            .await
            .unwrap();
        let mut foreign = actor();
        foreign.branch_id = Some("other".into());
        assert!(
            PgActivityWorkspace::new(&mut connection)
                .lead(&foreign, "lead")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            PgActivityWorkspace::new(&mut connection)
                .activities(&foreign, "lead")
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            PgActivityWorkspace::new(&mut connection)
                .work_rows(&foreign)
                .await
                .unwrap()
                .is_empty()
        );
        connection.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn site_measurement_tracks_the_committed_activity_version() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *connection)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO crm_lead_activities (
                id, company_id, lead_id, activity_type, subject, details,
                owner_id, due_date, version, created_by, created_at, updated_at
             ) VALUES (
                'measurement', 'company', 'lead', 'meeting', 'Site measurement for Kitchen A',
                'Prepared', 'owner', '2026-12-02', 1, 'maker', 1, 1
             )",
        )
        .execute(&mut *connection)
        .await
        .unwrap();
        assert!(PgActivityWorkspace::new(&mut connection)
            .next_site_measurement(&actor()).await.unwrap().is_none());

        sqlx::raw_sql(
            "INSERT INTO outbox_events (
                id, command_id, event_type, aggregate_type, aggregate_id, aggregate_version,
                payload_json, created_at
             ) VALUES
                ('notice', 'create', 'crm.activity.create', 'crm_activity', 'measurement', 1, '{}', 1),
                ('replay', 'replayed', 'crm.activity.create', 'crm_activity', 'measurement', 1, '{}', 1);",
        )
        .execute(&mut *connection)
        .await
        .unwrap();
        let mut crm = PgActivityWorkspace::new(&mut connection);
        let card = crm.next_site_measurement(&actor()).await.unwrap().unwrap();
        assert_eq!(
            serde_json::to_value(card).unwrap(),
            serde_json::json!({
                "leadId": "lead",
                "subject": "Site measurement for Kitchen A",
                "dueDate": "2026-12-02"
            }),
        );
        let mut outsider = actor();
        outsider.can_manage = false;
        outsider.user_id = "stranger".into();
        assert!(crm.next_site_measurement(&outsider).await.unwrap().is_none());
        outsider = actor();
        outsider.branch_id = Some("other".into());
        assert!(crm.next_site_measurement(&outsider).await.unwrap().is_none());
        outsider = actor();
        outsider.company_id = "foreign".into();
        assert!(crm.next_site_measurement(&outsider).await.unwrap().is_none());

        sqlx::query(
            "UPDATE crm_lead_activities SET status='completed', version=2, updated_at=2
             WHERE id='measurement'",
        )
        .execute(&mut *connection)
        .await
        .unwrap();
        assert!(PgActivityWorkspace::new(&mut connection)
            .next_site_measurement(&actor()).await.unwrap().is_none());
        connection.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn combined_crm_work_scope_presentation_and_purchase_gates() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('dept','department','dept','Dept','branch','company','branch','active',1);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES \
             ('customer','company','customer','C1','Acme Customer','THB','active',1,10,10);\
             INSERT INTO crm_leads(id,company_id,branch_id,department_id,title,contact_name,contact_detail,source,brief,owner_id,due_date,status,version,created_by,created_at,updated_at) VALUES \
             ('lead-opp','company','branch','dept','Deal lead','Customer','Contact','Staff','Qualified brief','owner','2026-12-10','open',1,'maker',1,50),\
             ('lead-won','company','branch',NULL,'Won lead','Customer','Contact','Staff','Won brief','owner','2026-12-05','open',1,'maker',1,40),\
             ('lead-disq','company','branch',NULL,'Dead lead','Customer','Contact','Staff','Dead brief','stranger','2026-12-03','disqualified',1,'maker',1,30);\
             INSERT INTO crm_opportunities(id,lead_id,customer_id,stage,expected_minor,currency,close_date,version,created_by,created_at,updated_at) VALUES \
             ('opp-deal','lead-opp','customer','discovery',100,'THB','2026-12-24',1,'owner',1,1),\
             ('opp-won','lead-won','customer','won',100,'THB','2026-12-20',1,'owner',1,1);\
             INSERT INTO crm_lead_activities(id,company_id,lead_id,activity_type,subject,details,owner_id,due_date,status,version,created_by,created_at,updated_at) VALUES \
             ('activity-done','company','lead-opp','call','Wrapped','Done notes','owner','2026-11-19','completed',1,'owner',1,2);",
        )
        .execute(pool.raw())
        .await
        .unwrap();

        let mut transaction = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *transaction)
            .await
            .unwrap();
        let mut repository = PgCrmWork::new(&mut transaction);

        // Branch actor, enforcement disabled: leads (updated_at DESC)
        // then activities (due_date, updated_at DESC).
        let entries = crm_work(&mut repository, &actor(), None).await.unwrap();
        let ids: Vec<(&str, &str)> = entries
            .iter()
            .map(|entry| (entry.kind, entry.id.as_str()))
            .collect();
        assert_eq!(
            ids,
            [
                ("crm_lead", "lead-opp"),
                ("crm_lead", "lead-won"),
                ("crm_lead", "lead-disq"),
                ("crm_lead", "lead"),
                ("crm_lead", "lead2"),
                ("crm_activity", "activity-done"),
                ("crm_activity", "activity"),
                ("crm_activity", "other-activity"),
            ]
        );
        let by_id = |id: &str| entries.iter().find(|entry| entry.id == id).unwrap();
        let deal = by_id("lead-opp");
        assert_eq!(deal.title, "Opportunity · Deal lead");
        assert_eq!(deal.status, "discovery");
        assert_eq!(deal.queue, "todo");
        assert_eq!(deal.can_act, Some(true));
        assert_eq!(deal.due_at, due_date_millis("2026-12-24"));
        assert_eq!(deal.next_action, "Review quotation and next sales action");
        let won = by_id("lead-won");
        assert_eq!(won.queue, "completed");
        assert_eq!(won.can_act, Some(false));
        assert_eq!(won.status, "won");
        assert_eq!(won.blocker, None);
        let dead = by_id("lead-disq");
        assert_eq!(dead.queue, "completed");
        assert_eq!(dead.blocker, None);
        let second = by_id("lead2");
        assert_eq!(second.queue, "waiting");
        assert_eq!(
            second.blocker.as_deref(),
            Some("Assigned salesperson is no longer eligible; a sales manager must reassign with a reason")
        );
        // Activity entries keep the retained canAct absence pre-stage.
        assert_eq!(by_id("activity").can_act, None);
        assert_eq!(by_id("activity").queue, "todo");
        assert_eq!(by_id("activity-done").queue, "completed");
        assert_eq!(by_id("activity-done").next_action, "Activity outcome recorded");

        // Department scope narrows both halves to the dept lead/activity.
        let mut dept_actor = actor();
        dept_actor.branch_id = None;
        dept_actor.department_id = Some("dept".into());
        let entries = crm_work(&mut repository, &dept_actor, None).await.unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|entry| (entry.kind, entry.id.as_str()))
                .collect::<Vec<_>>(),
            [("crm_lead", "lead-opp"), ("crm_activity", "activity-done")]
        );

        // Deny + history gate: empty without error.
        let mut denied = actor();
        denied.has_read = false;
        assert!(crm_work(&mut repository, &denied, None).await.unwrap().is_empty());
        let historyless = CrmSalesPurchase {
            new_work: true,
            settle_existing: true,
            history: false,
        };
        assert!(
            crm_work(&mut repository, &actor(), Some(&historyless))
                .await
                .unwrap()
                .is_empty()
        );

        // Draining purchase selects the filtered lead plan (no grant
        // fixtures here, so lead visibility is the plan's to decide)
        // and drains every entry: activity entries gain canAct=false.
        let draining = CrmSalesPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
        };
        let entries = crm_work(&mut repository, &actor(), Some(&draining))
            .await
            .unwrap();
        let done = entries.iter().find(|entry| entry.id == "activity-done").unwrap();
        assert_eq!(done.can_act, Some(false));
        assert_eq!(done.queue, "completed");
        let open_activity = entries.iter().find(|entry| entry.id == "activity").unwrap();
        assert_eq!(open_activity.can_act, Some(false));
        assert_eq!(open_activity.queue, "waiting");

        transaction.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn detail_by_id_foreign_opportunity_stays_hidden_via_collaboration_fallback() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('foreign-company','company','foreign-company','Foreign Company',NULL,'foreign-company',NULL,'active',1),\
             ('foreign-branch','branch','foreign-branch','Foreign Branch','foreign-company','foreign-company',NULL,'active',1);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES \
             ('customer-own','company','customer','C-OWN','Own Customer','THB','active',1,10,10),\
             ('customer-foreign','foreign-company','customer','C-FGN','Foreign Customer','THB','active',1,10,10);\
             INSERT INTO crm_leads(id,company_id,branch_id,department_id,title,contact_name,contact_detail,source,brief,owner_id,due_date,status,version,created_by,created_at,updated_at) VALUES \
             ('lead-own','company','branch',NULL,'Own deal','Customer','Contact','Staff','Qualified','owner','2026-12-10','open',1,'maker',1,1),\
             ('lead-foreign','foreign-company','foreign-branch',NULL,'Foreign deal','Customer','Contact','Staff','Qualified','foreign-owner','2026-12-10','open',1,'maker',1,1);\
             INSERT INTO crm_opportunities(id,lead_id,customer_id,stage,expected_minor,currency,close_date,version,created_by,created_at,updated_at) VALUES \
             ('opp-own','lead-own','customer-own','proposal',100,'THB','2026-12-24',1,'owner',1,1),\
             ('opp-foreign','lead-foreign','customer-foreign','negotiation',999,'THB','2026-12-24',1,'foreign-owner',1,1);\
             INSERT INTO crm_lead_activities(id,company_id,lead_id,activity_type,subject,details,owner_id,due_date,status,outcome,version,created_by,created_at,updated_at) VALUES \
             ('activity-own','company','lead-own','call','Own call','Discuss','owner','2026-11-20','open',NULL,1,'owner',1,2),\
             ('activity-foreign','foreign-company','lead-foreign','call','Foreign call','Secret','foreign-owner','2026-11-20','open',NULL,1,'foreign-owner',1,2);",
        )
        .execute(pool.raw())
        .await
        .unwrap();

        let mut connection = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *connection)
            .await
            .unwrap();
        let now = TimestampMillis::new(100);
        let collab = |company: &str| CollaborationLeadActor {
            user_id: "owner".into(),
            company_id: CompanyId::new(company).unwrap(),
            permissions: vec!["commerce.read".into()],
            modules: vec!["crm".into()],
            expires_at: 500,
        };
        let own = collab("company");
        let hit = {
            let mut repo = PgCollaborationLead::new(&mut connection);
            crm_collaboration_notification_lead(&own, "activity-own", &mut repo, now)
                .await
                .unwrap()
                .unwrap()
        };
        assert_eq!(hit.lead_id, "lead-own");
        let row = PgActivityWorkspace::new(&mut connection)
            .lead(&actor(), &hit.lead_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.id, "lead-own");
        assert_eq!(row.title, "Own deal");
        assert_eq!(row.stage.as_deref(), Some("proposal"));
        let rows = PgActivityWorkspace::new(&mut connection)
            .activities(&actor(), "lead-own")
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "activity-own");
        assert_eq!(rows[0].lead_stage.as_deref(), Some("proposal"));
        let text = serde_json::to_value(&rows).unwrap().to_string();
        assert!(!text.contains("Foreign"));
        assert!(!text.contains("customer-foreign"));
        assert!(!text.contains("negotiation"));

        let miss = {
            let mut repo = PgCollaborationLead::new(&mut connection);
            crm_collaboration_notification_lead(&own, "activity-foreign", &mut repo, now)
                .await
                .unwrap()
        };
        assert!(miss.is_none());
        assert!(PgActivityWorkspace::new(&mut connection)
            .lead(&actor(), "lead-foreign")
            .await
            .unwrap()
            .is_none());
        assert!(PgActivityWorkspace::new(&mut connection)
            .activities(&actor(), "lead-foreign")
            .await
            .unwrap()
            .is_empty());

        let foreign = collab("foreign-company");
        let hit = {
            let mut repo = PgCollaborationLead::new(&mut connection);
            crm_collaboration_notification_lead(&foreign, "activity-foreign", &mut repo, now)
                .await
                .unwrap()
                .unwrap()
        };
        assert_eq!(hit.lead_id, "lead-foreign");
        let mut foreign_actor = actor();
        foreign_actor.company_id = "foreign-company".into();
        foreign_actor.branch_id = Some("foreign-branch".into());
        let row = PgActivityWorkspace::new(&mut connection)
            .lead(&foreign_actor, "lead-foreign")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.stage.as_deref(), Some("negotiation"));
        connection.rollback().await.unwrap();
    })
    .await;
}

fn assert_business_code<T>(result: &Result<T, PgTransactionError<BusinessError>>, code: &str) {
    match result {
        Err(PgTransactionError::Business(error)) => assert_eq!(error.code, code),
        Err(PgTransactionError::Persistence(_)) => panic!("expected business error {code}"),
        Ok(_) => panic!("expected business error {code}"),
    }
}

#[tokio::test]
async fn timeline_and_by_id_reads_hide_other_holding_after_access_change() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('foreign-company','company','foreign-company','Foreign Company',NULL,'foreign-company',NULL,'active',1),\
             ('foreign-branch','branch','foreign-branch','Foreign Branch','foreign-company','foreign-company',NULL,'active',1);\
             INSERT INTO crm_leads(id,company_id,branch_id,department_id,title,contact_name,contact_detail,source,brief,owner_id,due_date,status,version,created_by,created_at,updated_at) VALUES \
             ('lead-iso','company','branch',NULL,'Iso lead','Customer','Contact','Staff','Brief','owner','2026-12-01','open',1,'maker',1,1),\
             ('lead-iso-foreign','foreign-company','foreign-branch',NULL,'Foreign lead','Customer','Contact','Staff','Brief','foreign-owner','2026-12-01','open',1,'maker',1,1);\
             INSERT INTO crm_lead_activities(id,company_id,lead_id,activity_type,subject,details,owner_id,due_date,status,outcome,version,created_by,created_at,updated_at) VALUES \
             ('iso-a','company','lead-iso','call','Iso A','Discuss A','owner','2026-11-20','open',NULL,1,'owner',1,2),\
             ('iso-b','company','lead-iso','call','Iso B','Discuss B','owner','2026-11-19','open',NULL,1,'owner',5,6),\
             ('iso-c','company','lead-iso','email','Iso C','Discuss C','owner','2026-11-20','open',NULL,1,'owner',3,4),\
             ('iso-foreign','foreign-company','lead-iso-foreign','call','Foreign secret call','Secret','foreign-owner','2026-11-20','open',NULL,1,'foreign-owner',1,2);\
             INSERT INTO crm_lead_activity_events(id,activity_id,version,action,actor_id,owner_id,due_date,note,snapshot_json,created_at) VALUES \
             ('ev-a1','iso-a',1,'create','owner','owner','2026-11-20','Created','{}',10),\
             ('ev-a2','iso-a',2,'complete','owner','owner','2026-11-20','Done','{}',30),\
             ('ev-b1','iso-b',1,'create','owner','owner','2026-11-19','Created','{}',20),\
             ('ev-foreign','iso-foreign',1,'create','foreign-owner','foreign-owner','2026-11-20','Created','{}',40);",
        )
        .execute(pool.raw())
        .await
        .unwrap();

        let mut rows_connection = pool.raw().begin().await.unwrap();
        let mut directory_connection = pool.raw().begin().await.unwrap();
        for connection in [&mut rows_connection, &mut directory_connection] {
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut **connection)
                .await
                .unwrap();
        }
        let own = actor();
        let mut repository = PgActivityWorkspace::new(&mut rows_connection);
        let mut directory = PgActivityDirectory::new(&mut directory_connection);

        let lead = repository.lead(&own, "lead-iso").await.unwrap().unwrap();
        assert_eq!(lead.title, "Iso lead");
        let activities = repository.activities(&own, "lead-iso").await.unwrap();
        assert_eq!(
            activities
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>(),
            ["iso-b", "iso-a", "iso-c"]
        );
        let history = repository.history(&own, "lead-iso").await.unwrap();
        assert_eq!(
            history.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["ev-a2", "ev-b1", "ev-a1"]
        );
        let data = activity_workspace(&own, "lead-iso", &mut repository, &mut directory)
            .await
            .unwrap();
        assert_eq!(data.view.items.len(), 3);
        assert_eq!(data.history.len(), 3);
        let text = serde_json::to_value(&data).unwrap().to_string();
        assert!(!text.contains("Foreign secret"));
        assert!(!text.contains("iso-foreign"));
        let rows = repository.work_rows(&own).await.unwrap();
        let work_ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert!(work_ids.contains(&"iso-a"));
        assert!(work_ids.contains(&"iso-b"));
        assert!(work_ids.contains(&"iso-c"));
        assert!(!work_ids.contains(&"iso-foreign"));

        let mut branch_other = own.clone();
        branch_other.branch_id = Some("other".into());
        assert!(
            repository
                .lead(&branch_other, "lead-iso")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            repository
                .activities(&branch_other, "lead-iso")
                .await
                .unwrap()
                .is_empty()
        );
        assert!(repository.work_rows(&branch_other).await.unwrap().is_empty());
        let denied =
            activity_workspace(&branch_other, "lead-iso", &mut repository, &mut directory).await;
        assert_business_code(&denied, "CRM_LEAD_NOT_FOUND");

        let mut department = own.clone();
        department.branch_id = None;
        department.department_id = Some("dept".into());
        assert!(
            repository
                .lead(&department, "lead-iso")
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            repository
                .activities(&department, "lead-iso")
                .await
                .unwrap()
                .is_empty()
        );
        let denied =
            activity_workspace(&department, "lead-iso", &mut repository, &mut directory).await;
        assert_business_code(&denied, "CRM_LEAD_NOT_FOUND");

        let mut foreign = own.clone();
        foreign.company_id = "foreign-company".into();
        foreign.branch_id = Some("foreign-branch".into());
        assert!(repository.lead(&foreign, "lead-iso").await.unwrap().is_none());
        assert!(
            repository
                .activities(&foreign, "lead-iso")
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            repository
                .history(&foreign, "lead-iso")
                .await
                .unwrap()
                .is_empty()
        );
        let foreign_rows = repository.work_rows(&foreign).await.unwrap();
        assert!(
            foreign_rows
                .iter()
                .all(|row| row.id != "iso-a" && row.id != "iso-b" && row.id != "iso-c")
        );
        let denied =
            activity_workspace(&foreign, "lead-iso", &mut repository, &mut directory).await;
        assert_business_code(&denied, "CRM_LEAD_NOT_FOUND");
        let foreign_data =
            activity_workspace(&foreign, "lead-iso-foreign", &mut repository, &mut directory)
                .await
                .unwrap();
        assert_eq!(foreign_data.view.items.len(), 1);
        assert_eq!(foreign_data.view.items[0].row.id, "iso-foreign");

        let mut no_read = own.clone();
        no_read.has_read = false;
        let denied = activity_workspace(&no_read, "lead-iso", &mut repository, &mut directory).await;
        assert_business_code(&denied, "CRM_ACTIVITY_READ_REQUIRED");
        assert!(
            activity_work(&no_read, &mut repository)
                .await
                .unwrap()
                .is_empty()
        );

        drop(repository);
        drop(directory);
        rows_connection.rollback().await.unwrap();
        directory_connection.rollback().await.unwrap();

        let mut connection = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *connection)
            .await
            .unwrap();
        let now = TimestampMillis::new(100);
        let collab = |company: &str| CollaborationLeadActor {
            user_id: "owner".into(),
            company_id: CompanyId::new(company).unwrap(),
            permissions: vec!["commerce.read".into()],
            modules: vec!["crm".into()],
            expires_at: 500,
        };
        let own_collab = collab("company");
        let hit = {
            let mut repo = PgCollaborationLead::new(&mut connection);
            crm_collaboration_notification_lead(&own_collab, "iso-a", &mut repo, now)
                .await
                .unwrap()
                .unwrap()
        };
        assert_eq!(hit.lead_id, "lead-iso");
        let foreign_collab = collab("foreign-company");
        let miss = {
            let mut repo = PgCollaborationLead::new(&mut connection);
            crm_collaboration_notification_lead(&foreign_collab, "iso-a", &mut repo, now)
                .await
                .unwrap()
        };
        assert!(miss.is_none());
        let hit = {
            let mut repo = PgCollaborationLead::new(&mut connection);
            crm_collaboration_notification_lead(&foreign_collab, "iso-foreign", &mut repo, now)
                .await
                .unwrap()
                .unwrap()
        };
        assert_eq!(hit.lead_id, "lead-iso-foreign");
        let mut revoked = own_collab.clone();
        revoked.permissions = vec!["commerce.sales".into()];
        let denied = {
            let mut repo = PgCollaborationLead::new(&mut connection);
            crm_collaboration_notification_lead(&revoked, "iso-a", &mut repo, now).await
        };
        assert_business_code(&denied, "CRM_PERMISSION_REQUIRED");
        let mut moduleless = own_collab.clone();
        moduleless.modules = vec!["marketing".into()];
        let denied = {
            let mut repo = PgCollaborationLead::new(&mut connection);
            crm_collaboration_notification_lead(&moduleless, "iso-a", &mut repo, now).await
        };
        assert_business_code(&denied, "CRM_MODULE_FORBIDDEN");
        let denied = {
            let mut repo = PgCollaborationLead::new(&mut connection);
            crm_collaboration_notification_lead(
                &own_collab,
                "iso-a",
                &mut repo,
                TimestampMillis::new(500),
            )
            .await
        };
        assert_business_code(&denied, "WORK_CONTEXT_CHANGED");
        connection.rollback().await.unwrap();
    })
    .await;
}
