//! Native Records employee-request draft save through the Workflow ledger on a
//! disposable Holding database with current Account/IAM authority.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use erpx_platform_composition::records::{RecordsConfiguration, RecordsService};
use erpx_platform_composition::records_command::ActEmployeeRequestInput;
use erpx_platform_composition::records_command::RecordsCommandService;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, Clock, CommandKey, CompanyId, HoldingId};
use erpx_records_server::public::employee_request_save::SaveEmployeeRequestInput;
use serde_json::json;
use std::sync::Arc;

#[derive(Clone)]
struct TestClock(Arc<review::account::fixture::MutableClock>);

impl Clock for TestClock {
    fn now(&self) -> erpx_platform_shared_server::public::TimestampMillis {
        self.0.now()
    }
}

fn key(value: &str) -> CommandKey {
    CommandKey::new(value).unwrap()
}

fn service_input(title: &str) -> SaveEmployeeRequestInput {
    SaveEmployeeRequestInput {
        kind: "service".into(),
        category: "it".into(),
        title: title.into(),
        description: "Need access to the shared drive".into(),
        location: "Head office".into(),
        impact: "normal".into(),
        branch_id: None,
        department_id: None,
        needed_date: String::new(),
        currency: String::new(),
        items: vec![],
        parent_request_id: None,
        expected_version: 1,
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    }
}

async fn setup(
    system: review::account::System,
) -> (review::Prepared, RecordsCommandService<TestClock>) {
    let p = review::setup_without_finance_references(system).await;
    let pool = &p.system.holdings[0];
    let now = p.system.scenario.clock.now().get();
    let _ = now;
    sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_records_writer','Synthetic Records writer',false,1,'active') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
    sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_records_writer',1,'[\"records.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
    sqlx::query("UPDATE assignments SET role='custom_records_writer',modules_json='[\"support\"]',valid_from=0,valid_until=4102444800000,revoked_at=NULL WHERE user_id='fixture-a' AND company_id='company'").execute(pool.raw()).await.unwrap();
    let clock = Arc::new(TestClock(p.system.scenario.clock.clone()));
    let service = RecordsCommandService::new(
        p.authorizer.clone(),
        RecordsConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
        ),
        clock,
    );
    (p, service)
}

#[tokio::test]
async fn saves_and_edits_one_request_with_receipt_audit_outbox_and_replay() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        let created = service
            .save_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                None,
                service_input("  Shared drive access  "),
                key("request:create-1"),
            )
            .await
            .unwrap();
        let id = format!("request-request:create-1");
        assert_eq!(
            created.0.as_str(),
            json!({"id": id, "version": 1, "state": "draft"}).to_string()
        );
        let row: (String, String, String, String, i64, String, String) = sqlx::query_as(
            "SELECT title,description,location,state,version,category,requester_user_id \
             FROM employee_requests WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "Shared drive access".into(),
                "Need access to the shared drive".into(),
                "Head office".into(),
                "draft".into(),
                1,
                "it".into(),
                "fixture-a".into()
            )
        );
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM employee_request_events WHERE request_id=$1 AND action='create'",
        )
        .bind(&id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(events, 1);
        for table in ["command_receipts", "audit_events", "outbox_events"] {
            let sql = format!("SELECT count(*) FROM {table} WHERE command_id='request:create-1'");
            let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(count, 1, "{table}");
        }
        // Exact replay returns the same receipt and writes no second row/event.
        let replay = service
            .save_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                None,
                service_input("  Shared drive access  "),
                key("request:create-1"),
            )
            .await
            .unwrap();
        assert_eq!(replay.0.as_str(), created.0.as_str());
        let events: i64 =
            sqlx::query_scalar("SELECT count(*) FROM employee_request_events WHERE request_id=$1")
                .bind(&id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(events, 1);

        let edited = service
            .save_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                Some(id.clone()),
                SaveEmployeeRequestInput {
                    title: "Shared drive access and printer".into(),
                    description: "Need both before Monday".into(),
                    ..service_input("")
                },
                key("request:edit-1"),
            )
            .await
            .unwrap();
        assert_eq!(
            edited.0.as_str(),
            json!({"id": id, "version": 2, "state": "draft"}).to_string()
        );
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM employee_request_events WHERE request_id=$1 AND action='edit'",
        )
        .bind(&id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(events, 1);
        // A stale edit is rejected before any write.
        let stale = service
            .save_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                Some(id.clone()),
                service_input("Stale edit"),
                key("request:edit-stale"),
            )
            .await
            .unwrap_err();
        assert_eq!(business(stale).code, "VERSION_CONFLICT");
        let version: i64 = sqlx::query_scalar("SELECT version FROM employee_requests WHERE id=$1")
            .bind(&id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(version, 2);
    })
    .await;
}

#[tokio::test]
async fn rejects_non_owner_edit_and_missing_membership() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        let id = format!("request-request:create-3");
        service
            .save_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                None,
                service_input("Owner request"),
                key("request:create-3"),
            )
            .await
            .unwrap();
        let denied = service
            .save_employee_request_with_context(
                "acme.example.test",
                p.reviewer.clone(),
                {
                    let selection = p.reviewer_selection.clone();
                    move || Ok(selection)
                },
                Some(id.clone()),
                SaveEmployeeRequestInput {
                    title: "Hijack".into(),
                    ..service_input("")
                },
                key("request:edit-denied"),
            )
            .await
            .unwrap_err();
        assert_eq!(
            business(denied).kind,
            erpx_platform_shared_server::public::FailureKind::Forbidden
        );
        let title: String = sqlx::query_scalar("SELECT title FROM employee_requests WHERE id=$1")
            .bind(&id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(title, "Owner request");
    })
    .await;
}

#[tokio::test]
async fn acts_on_simple_request_actions_with_events_and_notifications() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        sqlx::query("INSERT INTO service_teams(id,company_id,name,active,version,configuration_json,created_by,created_at,updated_at) VALUES('team-1','company','IT',1,1,'{}','fixture-a',0,0)").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) VALUES('company','team-1','fixture-a','lead')").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES('assignment-other','other-user','custom_records_writer','[\"support\"]','company',NULL,0,4102444800000,NULL,1,'holding',NULL,NULL,'manual',NULL)").execute(pool.raw()).await.unwrap();
        let seed = |id: &str, state: &str, team: Option<&str>, assignee: Option<&str>, requester: &str| {
            "INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,team_id,assignee_user_id,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('{id}','company','service','it','Native action','Need help','Office','normal','[]','','{state}',{team},{assignee},'{requester}','{requester}',1,1,0,0)"
                .replace("{id}", id)
                .replace("{state}", state)
                .replace("{requester}", requester)
                .replace("{team}", team.map(|value| format!("'{value}'")).as_deref().unwrap_or("NULL"))
                .replace("{assignee}", assignee.map(|value| format!("'{value}'")).as_deref().unwrap_or("NULL"))
        };
        for (id, state, team, assignee, requester) in [
            ("request-start", "queued", Some("team-1"), Some("fixture-a"), "fixture-a"),
            ("request-ask", "in_progress", Some("team-1"), Some("fixture-a"), "other-user"),
            ("request-reply", "waiting_requester", Some("team-1"), Some("fixture-a"), "fixture-a"),
            ("request-comment", "in_progress", Some("team-1"), Some("fixture-a"), "other-user"),
            ("request-resolve", "in_progress", Some("team-1"), Some("fixture-a"), "other-user"),
            ("request-foreign", "draft", None, None, "other-user"),
        ] {
            sqlx::query(sqlx::AssertSqlSafe(seed(id, state, team, assignee, requester)))
                .execute(pool.raw())
                .await
                .unwrap();
        }
        let act = |id: &str, action: &str, note: &str, version: i64, command: &str| {
            let clock = p.system.scenario.clock.clone();
            let _ = clock;
            service.act_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                id.to_owned(),
                ActEmployeeRequestInput {
                    action: action.into(),
                    expected_version: version,
                    note: note.into(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: None,
                    override_decision: false,
                    approver_user_id: None,
                    attachment_set_ids: vec![],
                },
                key(command),
            )
        };
        let submit = |id: &str, version: i64, command: &str| {
            service.submit_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                id.to_owned(),
                ActEmployeeRequestInput {
                    action: "submit".into(),
                    expected_version: version,
                    note: String::new(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: None,
                    override_decision: false,
                    approver_user_id: None,
                    attachment_set_ids: vec![],
                },
                key(command),
            )
        };
        let started = act("request-start", "start", "", 1, "act:start-1").await.unwrap();
        assert_eq!(started.0.as_str(), json!({"id": "request-start", "version": 2, "state": "in_progress"}).to_string());
        let asked = act("request-ask", "ask", "Which drive?", 1, "act:ask-1").await.unwrap();
        assert_eq!(asked.0.as_str(), json!({"id": "request-ask", "version": 2, "state": "waiting_requester"}).to_string());
        let replied = act("request-reply", "reply", "The finance share", 1, "act:reply-1").await.unwrap();
        assert_eq!(replied.0.as_str(), json!({"id": "request-reply", "version": 2, "state": "in_progress"}).to_string());
        let commented = act("request-comment", "comment", "Waiting on IT", 1, "act:comment-1").await.unwrap();
        assert_eq!(commented.0.as_str(), json!({"id": "request-comment", "version": 2, "state": "in_progress"}).to_string());
        let resolved = act("request-resolve", "resolve", "Access granted", 1, "act:resolve-1").await.unwrap();
        assert_eq!(resolved.0.as_str(), json!({"id": "request-resolve", "version": 2, "state": "resolved"}).to_string());
        let events: i64 = sqlx::query_scalar("SELECT count(*) FROM employee_request_events WHERE request_id LIKE 'request-%' AND action IN ('start','ask','reply','comment','resolve')").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(events, 5);
        let notices: i64 = sqlx::query_scalar("SELECT count(*) FROM staff_notifications WHERE record_id IN ('request-ask','request-resolve') AND user_id='other-user'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(notices, 2);
        sqlx::query("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company','company','company','Company',NULL,'company',NULL,'active'),('branch','branch','branch','Branch','company','company','branch','active') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES('party-p','company','supplier','SUP','Supplier','THB',0,0)").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('warehouse-p','company','branch','WH','Warehouse')").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) VALUES('product-p','company','SKU-P','Desk','each',1000,0,'active',1)").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at) VALUES('order-p','company','branch',NULL,'purchase','PO-1','party-p','warehouse-p','THB','2026-01-01','2026-01-02',0,0,'fulfilled',1,'fixture-a',0,0)").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,branch_id,team_id,assignee_user_id,requester_user_id,created_by,purchase_order_id,version,evidence_version,created_at,updated_at) VALUES('request-purchase-fulfilled','company','purchase','purchasing','Buy desk','Need a desk','Office','normal','[{\"description\":\"Desk\",\"quantity\":\"2\",\"unit\":\"each\",\"estimatedCost\":\"100\"}]','THB','in_progress','branch','team-1','fixture-a','other-user','other-user','order-p',1,1,0,0)").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO procurement_rfqs(id,company_id,branch_id,department_id,warehouse_id,currency,title,demand_evidence,needed_date,status,created_by,version,created_at,updated_at,request_id,request_items_json,request_evidence_version) VALUES('rfq-p','company','branch',NULL,'warehouse-p','THB','Desk','evidence','2026-01-02','ordered','fixture-a',1,0,0,'request-purchase-fulfilled','[{\"description\":\"Desk\",\"quantity\":\"2\",\"unit\":\"each\",\"estimatedCost\":\"100\"}]',1)").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO procurement_rfq_lines(id,rfq_id,product_id,description,unit,quantity_milli,ordinal,request_item_ordinal,request_quantity_milli,request_unit,request_units_per_product_unit_milli) VALUES('line-p','rfq-p','product-p','Desk','each',2000,0,0,2000,'each',1000)").execute(pool.raw()).await.unwrap();
        let fulfilled = act("request-purchase-fulfilled", "resolve", "Desk received", 1, "act:purchase-fulfilled").await.unwrap();
        assert_eq!(fulfilled.0.as_str(), json!({"id": "request-purchase-fulfilled", "version": 2, "state": "fulfilled"}).to_string());
        sqlx::query("INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) VALUES('company','team-1','other-user','lead') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO service_team_coverage(company_id,team_id,category,scope_kind,scope_node_id) VALUES('company','team-1','it','holding','company') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('request-submit','company','service','it','Submit me','Need IT help','Office','normal','[]','','draft','fixture-a','fixture-a',1,1,0,0)").execute(pool.raw()).await.unwrap();
        let submitted = submit("request-submit", 1, "act:submit-1").await.unwrap();
        assert_eq!(submitted.0.as_str(), json!({"id": "request-submit", "version": 2, "state": "queued"}).to_string());
        let routed: (String, String, String) = sqlx::query_as("SELECT state,team_id,routing_json FROM employee_requests WHERE id='request-submit'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(routed.0, "queued");
        assert_eq!(routed.1, "team-1");
        assert!(routed.2.contains("\"teamId\":\"team-1\""));
        let submitted_notice: i64 = sqlx::query_scalar("SELECT count(*) FROM staff_notifications WHERE record_id='request-submit' AND user_id='other-user'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(submitted_notice, 1);
        sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,needed_date,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('request-equipment','company','equipment','operations','Monitor arm','Need a monitor arm','Office','normal','[{\"description\":\"Arm\",\"quantity\":\"1\",\"unit\":\"each\",\"estimatedCost\":\"\"}]','','draft','2026-12-01','fixture-a','fixture-a',1,1,0,0)").execute(pool.raw()).await.unwrap();
        let equipment = submit("request-equipment", 1, "act:submit-equipment").await;
        match equipment {
            Ok(value) => {
                assert_eq!(value.0.as_str(), json!({"id": "request-equipment", "version": 2, "state": "blocked"}).to_string());
                let reason: String = sqlx::query_scalar("SELECT blocked_reason FROM employee_requests WHERE id='request-equipment'").fetch_one(pool.raw()).await.unwrap();
                assert!(reason.contains("department"), "{reason}");
            }
            Err(error) => assert_eq!(business(error).code, "STAFF_LINK_REQUIRED"),
        }
        sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,needed_date,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('request-equipment-invalid','company','equipment','operations','Monitor arm','Need a monitor arm','Office','normal','[]','','draft','2026-12-01','fixture-a','fixture-a',1,1,0,0)").execute(pool.raw()).await.unwrap();
        let invalid_equipment = submit("request-equipment-invalid", 1, "act:submit-equipment-invalid").await.unwrap_err();
        assert_eq!(business(invalid_equipment).code, "RESOURCE_DETAILS_REQUIRED");
        sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('request-submit-blocked','company','service','facilities','Blocked submit','Need facilities help','Office','normal','[]','','draft','fixture-a','fixture-a',1,1,0,0)").execute(pool.raw()).await.unwrap();
        let blocked = submit("request-submit-blocked", 1, "act:submit-blocked").await.unwrap();
        assert_eq!(blocked.0.as_str(), json!({"id": "request-submit-blocked", "version": 2, "state": "blocked"}).to_string());
        let blocked_reason: String = sqlx::query_scalar("SELECT blocked_reason FROM employee_requests WHERE id='request-submit-blocked'").fetch_one(pool.raw()).await.unwrap();
        assert!(blocked_reason.contains("Facilities coverage"));
        for (id, order) in [("request-purchase-no-link", None), ("request-purchase-unreceived", Some("order-1"))] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,team_id,assignee_user_id,requester_user_id,created_by,purchase_order_id,version,evidence_version,created_at,updated_at) VALUES('{id}','company','purchase','purchasing','Buy desk','Need a desk','Office','normal','[]','THB','in_progress','team-1','fixture-a','fixture-a','fixture-a',{order},1,1,0,0)",
                order = order.map(|value| format!("'{value}'")).unwrap_or_else(|| "NULL".into())
            )))
            .execute(pool.raw())
            .await
            .unwrap();
        }
        let no_link = act("request-purchase-no-link", "resolve", "Bought it", 1, "act:purchase-link").await.unwrap_err();
        assert_eq!(business(no_link).code, "PURCHASE_HANDOFF_REQUIRED");
        let not_received = act("request-purchase-unreceived", "resolve", "Bought it", 1, "act:purchase-receive").await.unwrap_err();
        assert_eq!(business(not_received).code, "PURCHASE_NOT_RECEIVED");
        sqlx::query("INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) VALUES('company','team-1','other-user','member') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES('assignment-other','other-user','custom_records_writer','[\"support\"]','company',NULL,0,4102444800000,NULL,1,'holding',NULL,NULL,'manual',NULL) ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        for (id, state, requester, resolution) in [
            ("request-assign", "queued", "other-user", ""),
            ("request-confirm", "resolved", "fixture-a", "done"),
            ("request-reopen", "resolved", "fixture-a", "done"),
            ("request-comment-keep", "resolved", "fixture-a", "keep"),
        ] {
            sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,team_id,requester_user_id,created_by,resolution,version,evidence_version,created_at,updated_at) VALUES($1,'company','service','it','More actions','Do more','Office','normal','[]','',$2,'team-1',$3,$3,$4,1,1,0,0)")
                .bind(id)
                .bind(state)
                .bind(requester)
                .bind(resolution)
                .execute(pool.raw())
                .await
                .unwrap();
        }
        let assign = service.act_employee_request_with_context(
            "acme.example.test",
            p.maker.clone(),
            { let selection = p.maker_selection.clone(); move || Ok(selection) },
            "request-assign".to_owned(),
            ActEmployeeRequestInput {
                action: "assign".into(),
                expected_version: 1,
                note: String::new(),
                asset_reference: String::new(),
                assignee_user_id: Some("other-user".into()),
                team_id: None,
                purchase_order_id: None,
                override_decision: false,
                approver_user_id: None,
                attachment_set_ids: vec![],
            },
            key("act:assign-1"),
        ).await.unwrap();
        assert_eq!(assign.0.as_str(), json!({"id": "request-assign", "version": 2, "state": "queued"}).to_string());
        let assigned: (String, String) = sqlx::query_as("SELECT assignee_user_id,state FROM employee_requests WHERE id='request-assign'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(assigned, ("other-user".into(), "queued".into()));
        let confirmed = act("request-confirm", "confirm", "", 1, "act:confirm-1").await.unwrap();
        assert_eq!(confirmed.0.as_str(), json!({"id": "request-confirm", "version": 2, "state": "closed"}).to_string());
        let reopened = act("request-reopen", "reopen", "The issue returned", 1, "act:reopen-1").await.unwrap();
        assert_eq!(reopened.0.as_str(), json!({"id": "request-reopen", "version": 2, "state": "in_progress"}).to_string());
        let reopened_resolution: String = sqlx::query_scalar("SELECT resolution FROM employee_requests WHERE id='request-reopen'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(reopened_resolution, "");
        let commented_keep = act("request-comment-keep", "comment", "Still tracking", 1, "act:comment-keep").await.unwrap();
        assert_eq!(commented_keep.0.as_str(), json!({"id": "request-comment-keep", "version": 2, "state": "resolved"}).to_string());
        let kept: String = sqlx::query_scalar("SELECT resolution FROM employee_requests WHERE id='request-comment-keep'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(kept, "keep");
        let denied = act("request-foreign", "cancel", "", 1, "act:forbidden-1").await.unwrap_err();
        assert_eq!(business(denied).kind, erpx_platform_shared_server::public::FailureKind::Forbidden);
        let stale = act("request-start", "start", "", 1, "act:stale-1").await.unwrap_err();
        assert_eq!(business(stale).code, "VERSION_CONFLICT");
    })
    .await;
}

#[tokio::test]
async fn submits_equipment_to_a_seated_department_head() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
             VALUES('company','company','company','Company',NULL,'company',NULL,'active'),\
                   ('branch','branch','branch','Branch','company','company','branch','active'),\
                   ('dept','department','dept','Department','branch','company','branch','active') ON CONFLICT DO NOTHING;\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) \
             VALUES('person-a','fixture-a','company','Fixture A','TH','active',1,'fixture-a',0,0),\
                   ('person-head','head-user','company','Head Person','TH','active',1,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
             DELETE FROM hr_engagements WHERE id IN ('engagement-a','engagement-head');\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,version,created_by,created_at,updated_at) \
             SELECT 'engagement-a',id,'company','branch','dept','employee','salaried','active','2020-01-01','Staff','THB',1,'fixture-a',0,0 FROM hr_people WHERE user_id='fixture-a' AND company_id='company';\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,version,created_by,created_at,updated_at) \
             SELECT 'engagement-head',id,'company','branch','dept','employee','salaried','active','2020-01-01','Head','THB',1,'fixture-a',0,0 FROM hr_people WHERE user_id='head-user' AND company_id='company';\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) \
             VALUES('assignment-head','head-user','custom_records_writer','[\"support\"]','company',NULL,0,4102444800000,NULL,1,'holding',NULL,NULL,'manual',NULL) ON CONFLICT DO NOTHING;\
             INSERT INTO authority_seats(company_id,kind,scope_id,version,person_id,effective_at) \
             VALUES('company','head','dept',1,'person-head',0) ON CONFLICT DO NOTHING;",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,branch_id,department_id,needed_date,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('request-equipment-head','company','equipment','operations','Monitor arm','Need a monitor arm','Office','normal','[{\"description\":\"Arm\",\"quantity\":\"1\",\"unit\":\"each\",\"estimatedCost\":\"\"}]','','draft','branch','dept','2026-12-01','fixture-a','fixture-a',1,1,0,0)").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_records_owner','Synthetic Records owner',false,1,'active') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_records_owner',1,'[\"records.read\",\"company.owner\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("UPDATE assignments SET role='custom_records_owner' WHERE user_id='fixture-a' AND company_id='company'").execute(pool.raw()).await.unwrap();
        let submitted = service
            .submit_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                "request-equipment-head".to_owned(),
                ActEmployeeRequestInput {
                    action: "submit".into(),
                    expected_version: 1,
                    note: String::new(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: None,
                    override_decision: false,
                    approver_user_id: None,
                    attachment_set_ids: vec![],
                },
                key("act:submit-equipment-head"),
            )
            .await
            .unwrap();
        assert_eq!(submitted.0.as_str(), json!({"id": "request-equipment-head", "version": 2, "state": "awaiting_approval"}).to_string());
        let approval: String = sqlx::query_scalar("SELECT approval_json FROM employee_requests WHERE id='request-equipment-head'").fetch_one(pool.raw()).await.unwrap();
        let approval: serde_json::Value = serde_json::from_str(&approval).unwrap();
        assert_eq!(approval["currentStep"], 0);
        assert!(approval["pool"].as_array().unwrap().iter().any(|value| value == "head-user"));
        assert_eq!(approval["route"]["steps"][0]["userId"], "head-user");
        assert_eq!(approval["route"]["steps"][0]["snapshot"]["departmentId"], "dept");
        let notice: i64 = sqlx::query_scalar("SELECT count(*) FROM staff_notifications WHERE record_id='request-equipment-head' AND user_id='head-user'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(notice, 1);
        let repaired = service
            .repair_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                { let selection = p.maker_selection.clone(); move || Ok(selection) },
                "request-equipment-head".to_owned(),
                ActEmployeeRequestInput {
                    action: "repair".into(),
                    expected_version: 2,
                    note: "Re-route the equipment request".into(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: None,
                    override_decision: false,
                    approver_user_id: None,
                    attachment_set_ids: vec![],
                },
                key("act:repair-equipment-head"),
            )
            .await
            .unwrap();
        assert_eq!(repaired.0.as_str(), json!({"id": "request-equipment-head", "version": 3, "state": "awaiting_approval"}).to_string());
        let repaired_approval: String = sqlx::query_scalar("SELECT approval_json FROM employee_requests WHERE id='request-equipment-head'").fetch_one(pool.raw()).await.unwrap();
        let repaired_approval: serde_json::Value = serde_json::from_str(&repaired_approval).unwrap();
        assert_eq!(repaired_approval["repairedBy"], "fixture-a");
        assert!(repaired_approval["pool"].as_array().unwrap().iter().any(|value| value == "head-user"));
    })
    .await;
}

#[tokio::test]
async fn decides_saved_department_approvals_natively() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        sqlx::query("INSERT INTO service_teams(id,company_id,name,active,version,configuration_json,created_by,created_at,updated_at) VALUES('team-1','company','Operations',1,1,'{}','fixture-a',0,0)").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) VALUES('company','team-1','other-user','lead')").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO service_team_coverage(company_id,team_id,category,scope_kind,scope_node_id) VALUES('company','team-1','operations','holding','company')").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES('assignment-other','other-user','custom_records_writer','[\"support\"]','company',NULL,0,4102444800000,NULL,1,'holding',NULL,NULL,'manual',NULL)").execute(pool.raw()).await.unwrap();
        let approval = json!({
            "pool": ["fixture-a"],
            "route": {
                "scope": {"company_id": "company", "branch_id": null, "department_id": null},
                "steps": [{
                    "userId": "fixture-a",
                    "authority": "department",
                    "candidateUserIds": ["fixture-a"],
                    "stage": "department_approval",
                    "snapshot": {"departmentId": "dept", "departmentPolicyVersion": 0}
                }],
                "blockedReason": null
            },
            "currentStep": 0,
            "decisions": [],
            "version": 1,
            "evidenceVersion": 1
        })
        .to_string();
        for id in ["request-approve", "request-return", "request-reject", "request-forbidden", "request-authority"] {
            sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,approval_json,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES($1,'company','equipment','operations','Decision','Decide this','Office','normal','[]','','awaiting_approval',$2,'other-user','other-user',1,1,0,0)")
                .bind(id)
                .bind(&approval)
                .execute(pool.raw())
                .await
                .unwrap();
        }
        let forbidden_approval = json!({
            "pool": ["other-user"],
            "route": {
                "scope": {"company_id": "company", "branch_id": null, "department_id": null},
                "steps": [{
                    "userId": "other-user",
                    "authority": "department",
                    "candidateUserIds": ["other-user"],
                    "stage": "department_approval",
                    "snapshot": {"departmentId": "dept", "departmentPolicyVersion": 0}
                }],
                "blockedReason": null
            },
            "currentStep": 0,
            "decisions": [],
            "version": 1,
            "evidenceVersion": 1
        })
        .to_string();
        sqlx::query("UPDATE employee_requests SET approval_json=$1 WHERE id='request-forbidden'")
            .bind(forbidden_approval)
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,revision,status,created_by,expires_at,created_at,updated_at) VALUES('upload-decision','employee_request','request-approve','request_evidence','Need.pdf','application/pdf',10,10,'checksum-decision','staging-decision','object-decision',1,'ready','fixture-a',4102444800000,0,0)")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at) VALUES('attachment-decision','upload-decision','employee_request','request-approve','request_evidence','object-decision',1,'Need.pdf','application/pdf',10,'checksum-decision','fixture-a',0)")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO spending_approval_templates(company_id,version,exceptions_json,reason,updated_by,updated_at) VALUES('company',1,'[]','Decision authority','fixture-a',0)")
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::raw_sql(
            "CREATE FUNCTION change_spending_authority() RETURNS trigger LANGUAGE plpgsql AS $$ \
             BEGIN UPDATE spending_approval_templates SET version=version+1,updated_at=1 WHERE company_id='company'; \
             RETURN NEW; END $$; \
             CREATE TRIGGER change_spending_authority BEFORE UPDATE ON employee_requests \
             FOR EACH ROW WHEN (NEW.id='request-authority') EXECUTE FUNCTION change_spending_authority();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let decide = |id: &str, action: &str, command: &str| {
            service.decide_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = p.maker_selection.clone();
                    move || Ok(selection)
                },
                id.to_owned(),
                ActEmployeeRequestInput {
                    action: action.into(),
                    expected_version: 1,
                    note: "Reviewed the request".into(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: None,
                    override_decision: false,
                    approver_user_id: None,
                    attachment_set_ids: vec![],
                },
                key(command),
            )
        };
        let approved = decide("request-approve", "approve", "decide:approve-1").await.unwrap();
        assert_eq!(approved.0.as_str(), json!({"id": "request-approve", "version": 2, "state": "queued"}).to_string());
        let saved: String = sqlx::query_scalar("SELECT approval_json FROM employee_requests WHERE id='request-approve'").fetch_one(pool.raw()).await.unwrap();
        let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(saved["decision"], "approved");
        assert_eq!(saved["decidedBy"], "fixture-a");
        assert_eq!(saved["decisions"].as_array().unwrap().len(), 1);
        let team: String = sqlx::query_scalar("SELECT team_id FROM employee_requests WHERE id='request-approve'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(team, "team-1");
        let notice: i64 = sqlx::query_scalar("SELECT count(*) FROM staff_notifications WHERE record_id='request-approve' AND user_id='other-user'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(notice, 1);
        let evidence: String = sqlx::query_scalar("SELECT evidence_json FROM employee_request_events WHERE request_id='request-approve' AND action='approve'").fetch_one(pool.raw()).await.unwrap();
        let evidence: serde_json::Value = serde_json::from_str(&evidence).unwrap();
        assert_eq!(evidence["attachments"][0], json!({
            "id": "attachment-decision",
            "original_name": "Need.pdf",
            "media_type": "application/pdf",
            "bytes": 10,
            "checksum_sha256": "checksum-decision",
            "purpose": "request_evidence",
            "revision": 1,
        }));
        let returned = decide("request-return", "return", "decide:return-1").await.unwrap();
        assert_eq!(returned.0.as_str(), json!({"id": "request-return", "version": 2, "state": "returned"}).to_string());
        let rejected = decide("request-reject", "reject", "decide:reject-1").await.unwrap();
        assert_eq!(rejected.0.as_str(), json!({"id": "request-reject", "version": 2, "state": "rejected"}).to_string());
        let denied = decide("request-forbidden", "approve", "decide:forbidden-1").await.unwrap_err();
        assert_eq!(business(denied).code, "APPROVER_UNAVAILABLE");
        let stale = decide("request-approve", "approve", "decide:stale-1").await.unwrap_err();
        assert_eq!(business(stale).code, "VERSION_CONFLICT");
        // The spending authority changed between the captured snapshot and the
        // committing assertion: the whole decision must roll back.
        let denied = decide("request-authority", "approve", "decide:authority-1").await;
        assert!(denied.is_err(), "authority change must fail the staged guard");
        let unchanged: (String, i64) = sqlx::query_as("SELECT state,version FROM employee_requests WHERE id='request-authority'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(unchanged, ("awaiting_approval".into(), 1));
        let effects: (i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM employee_request_events WHERE request_id='request-authority'),(SELECT count(*) FROM command_receipts WHERE command_id='decide:authority-1')")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(effects, (0, 0));
        sqlx::raw_sql("DROP TRIGGER change_spending_authority ON employee_requests; DROP FUNCTION change_spending_authority();")
            .execute(pool.raw())
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn repairs_service_requests_as_company_owner() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_records_owner','Synthetic Records owner',false,1,'active') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_records_owner',1,'[\"records.read\",\"company.owner\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("UPDATE assignments SET role='custom_records_owner' WHERE user_id='fixture-a' AND company_id='company'").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO service_teams(id,company_id,name,active,version,configuration_json,created_by,created_at,updated_at) VALUES('team-1','company','IT',1,1,'{}','fixture-a',0,0)").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) VALUES('company','team-1','other-user','lead')").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO service_team_coverage(company_id,team_id,category,scope_kind,scope_node_id) VALUES('company','team-1','it','holding','company')").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES('assignment-other','other-user','custom_records_writer','[\"support\"]','company',NULL,0,4102444800000,NULL,1,'holding',NULL,NULL,'manual',NULL)").execute(pool.raw()).await.unwrap();
        for id in ["request-repair", "request-repair-explicit"] {
            sqlx::query("INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES($1,'company','service','it','Repair me','Re-route this','Office','normal','[]','','blocked','other-user','other-user',1,1,0,0)")
                .bind(id)
                .execute(pool.raw())
                .await
                .unwrap();
        }
        let repair = |id: &str, team: Option<&str>, command: &str| {
            service.repair_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                { let selection = p.maker_selection.clone(); move || Ok(selection) },
                id.to_owned(),
                ActEmployeeRequestInput {
                    action: "repair".into(),
                    expected_version: 1,
                    note: "Re-route this request".into(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: team.map(str::to_owned),
                    purchase_order_id: None,
                    override_decision: false,
                    approver_user_id: None,
                    attachment_set_ids: vec![],
                },
                key(command),
            )
        };
        let repaired = repair("request-repair", None, "repair:team-1").await.unwrap();
        assert_eq!(repaired.0.as_str(), json!({"id": "request-repair", "version": 2, "state": "queued"}).to_string());
        let routed: (String, String) = sqlx::query_as("SELECT team_id,state FROM employee_requests WHERE id='request-repair'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(routed, ("team-1".into(), "queued".into()));
        let mismatched = repair("request-repair-explicit", Some("other-team"), "repair:mismatch").await.unwrap_err();
        assert_eq!(business(mismatched).code, "TEAM_COVERAGE_REQUIRED");
        let denied = service.repair_employee_request_with_context(
            "acme.example.test",
            p.reviewer.clone(),
            { let selection = p.reviewer_selection.clone(); move || Ok(selection) },
            "request-repair".to_owned(),
            ActEmployeeRequestInput {
                action: "repair".into(),
                expected_version: 2,
                note: "Not allowed".into(),
                asset_reference: String::new(),
                assignee_user_id: None,
                team_id: None,
                purchase_order_id: None,
                override_decision: false,
                approver_user_id: None,
                attachment_set_ids: vec![],
            },
            key("repair:denied"),
        ).await.unwrap_err();
        assert_eq!(business(denied).kind, erpx_platform_shared_server::public::FailureKind::Forbidden);
    })
    .await;
}

#[tokio::test]
async fn links_approved_purchase_orders_natively() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_records_buyer','Synthetic Records buyer',false,1,'active') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_records_buyer',1,'[\"records.read\",\"commerce.purchase\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("UPDATE assignments SET role='custom_records_buyer' WHERE user_id='fixture-a' AND company_id='company'").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO service_teams(id,company_id,name,active,version,configuration_json,created_by,created_at,updated_at) VALUES('team-1','company','Buying',1,1,'{}','fixture-a',0,0)").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) VALUES('company','team-1','fixture-a','lead')").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('branch-1','branch','branch-1','Branch One',NULL,'company','branch-1','active') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('wh-1','company','branch-1','WH1','Main') ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES('party-1','company','supplier','SUP1','Supplier','THB',0,0) ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        for id in ["order-1", "order-2"] {
            sqlx::query("INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,version,created_by,created_at,updated_at) VALUES($1,'company','branch-1',NULL,'purchase',$2,'party-1','wh-1','THB','2026-11-01','2026-12-01','confirmed',0,0,1,'fixture-a',0,0)")
                .bind(id)
                .bind(id)
                .execute(pool.raw())
                .await
                .unwrap();
        }
        sqlx::query("INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,version,created_by,created_at,updated_at) VALUES('order-scope','company','branch-1','other-department','purchase','scope','party-1','wh-1','THB','2026-11-01','2026-12-01','confirmed',0,0,1,'fixture-a',0,0)")
            .execute(pool.raw())
            .await
            .unwrap();
        for id in ["request-link", "request-order-missing", "request-order-scope", "request-rfq"] {
            sqlx::query("INSERT INTO employee_requests(id,company_id,branch_id,kind,category,title,description,location,impact,items_json,currency,state,team_id,assignee_user_id,approval_json,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES($1,'company','branch-1','purchase','supplies','Buy supplies','Order the listed supplies','Office','normal','[]','THB','in_progress','team-1','fixture-a','{\"decision\":\"approved\"}','fixture-a','fixture-a',1,1,0,0)")
                .bind(id)
                .execute(pool.raw())
                .await
                .unwrap();
        }
        let link = |id: &str, order: &str, command: &str| {
            service.act_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                { let selection = p.maker_selection.clone(); move || Ok(selection) },
                id.to_owned(),
                ActEmployeeRequestInput {
                    action: "link-order".into(),
                    expected_version: 1,
                    note: String::new(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: Some(order.into()),
                    override_decision: false,
                    approver_user_id: None,
                    attachment_set_ids: vec![],
                },
                key(command),
            )
        };
        let linked = link("request-link", "order-1", "link:order-1").await.unwrap();
        assert_eq!(linked.0.as_str(), json!({"id": "request-link", "version": 2, "state": "in_progress"}).to_string());
        let saved: (String, String) = sqlx::query_as("SELECT purchase_order_id,state FROM employee_requests WHERE id='request-link'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(saved, ("order-1".into(), "in_progress".into()));
        let link_row: (String, i64, Option<String>, String) = sqlx::query_as("SELECT order_id,request_version,rfq_id,linked_by FROM procurement_request_orders WHERE request_id='request-link'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(link_row, ("order-1".into(), 2, None, "fixture-a".into()));
        let evidence: String = sqlx::query_scalar("SELECT evidence_json FROM employee_request_events WHERE request_id='request-link' AND action='link-order'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&evidence).unwrap()["purchaseOrderId"], "order-1");
        let missing = link("request-order-missing", "order-unknown", "link:missing").await.unwrap_err();
        assert_eq!(business(missing).code, "ORDER_NOT_FOUND");
        let scope = link("request-order-scope", "order-scope", "link:scope").await.unwrap_err();
        assert_eq!(business(scope).code, "ORDER_SCOPE_INVALID");
        sqlx::query("INSERT INTO procurement_rfqs(id,company_id,request_id,branch_id,department_id,warehouse_id,currency,title,demand_evidence,needed_date,status,created_by,version,created_at,updated_at) VALUES('rfq-1','company','request-rfq','branch-1',NULL,'wh-1','THB','Supplies','Quotes','2026-12-01','review','fixture-a',1,0,0)")
            .execute(pool.raw())
            .await
            .unwrap();
        let rfq = link("request-rfq", "order-2", "link:rfq").await.unwrap_err();
        assert_eq!(business(rfq).code, "REQUEST_RFQ_REQUIRED");
        let forbidden = service.act_employee_request_with_context(
            "acme.example.test",
            p.reviewer.clone(),
            { let selection = p.reviewer_selection.clone(); move || Ok(selection) },
            "request-link".to_owned(),
            ActEmployeeRequestInput {
                action: "link-order".into(),
                expected_version: 2,
                note: String::new(),
                asset_reference: String::new(),
                assignee_user_id: None,
                team_id: None,
                purchase_order_id: Some("order-2".into()),
                override_decision: false,
                approver_user_id: None,
                attachment_set_ids: vec![],
            },
            key("link:forbidden"),
        ).await.unwrap_err();
        assert_eq!(business(forbidden).kind, erpx_platform_shared_server::public::FailureKind::Forbidden);
    })
    .await;
}

#[tokio::test]
async fn overrides_department_steps_for_superiors() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        sqlx::raw_sql(
            "INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) \
             VALUES('level-1','company','L1','Junior',1,1,1,0,0,1),('level-3','company','L3','Head',3,1,1,0,0,3) ON CONFLICT DO NOTHING;\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) \
             VALUES('person-a','fixture-a','company','Fixture A','TH','active',1,'fixture-a',0,0),\
                   ('person-b','fixture-b','company','Fixture B','TH','active',1,'fixture-a',0,0),\
                   ('person-head','head-user','company','Head Person','TH','active',1,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
             DELETE FROM hr_engagements WHERE id IN ('engagement-a','engagement-b','engagement-head');\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,version,created_by,created_at,updated_at,level_id,manager_person_id) \
             VALUES('engagement-a','person-a','company','branch','dept','employee','salaried','active','2020-01-01','Staff','THB',1,'fixture-a',0,0,'level-1',NULL),\
                   ('engagement-b','person-b','company','branch','dept','employee','salaried','active','2020-01-01','Superior','THB',1,'fixture-a',0,0,'level-1',NULL),\
                   ('engagement-head','person-head','company','branch','dept','employee','salaried','active','2020-01-01','Head','THB',1,'fixture-a',0,0,'level-3','person-b');\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) \
             VALUES('assignment-head','head-user','custom_records_writer','[\"support\"]','company',NULL,0,4102444800000,NULL,1,'holding',NULL,NULL,'manual',NULL) ON CONFLICT DO NOTHING;\
             UPDATE authority_seats SET person_id='person-b',effective_at=0,version=version+1 \
             WHERE company_id='company' AND kind='hr' AND scope_id='company';",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',2,'[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\",\"records.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING").execute(pool.raw()).await.unwrap();
        sqlx::query("UPDATE iam_roles SET published_revision=2 WHERE id='custom_finance_review'").execute(pool.raw()).await.unwrap();
        sqlx::query("UPDATE assignments SET valid_from=0, valid_until=4102444800000 WHERE company_id='company' AND user_id='fixture-b'").execute(pool.raw()).await.unwrap();
        let approval = json!({
            "pool": ["head-user"],
            "route": {
                "scope": {"company_id": "company", "branch_id": null, "department_id": "dept"},
                "steps": [{
                    "userId": "head-user",
                    "authority": "department",
                    "candidateUserIds": ["head-user"],
                    "stage": "department_approval",
                    "snapshot": {"departmentId": "dept", "departmentPolicyVersion": 0}
                }],
                "blockedReason": null
            },
            "currentStep": 0,
            "decisions": [],
            "version": 1,
            "evidenceVersion": 1
        })
        .to_string();
        for id in ["request-override", "request-override-stage", "request-override-denied"] {
            sqlx::query("INSERT INTO employee_requests(id,company_id,branch_id,department_id,kind,category,title,description,location,impact,items_json,currency,state,approval_json,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES($1,'company','branch','dept','equipment','operations','Override','Decide this','Office','normal','[]','','awaiting_approval',$2,'other-user','other-user',1,1,0,0)")
                .bind(id)
                .bind(&approval)
                .execute(pool.raw())
                .await
                .unwrap();
        }
        let wrong_stage = json!({
            "pool": ["head-user"],
            "route": {
                "scope": {"company_id": "company", "branch_id": null, "department_id": "dept"},
                "steps": [{
                    "userId": "head-user",
                    "authority": "named",
                    "candidateUserIds": ["head-user"],
                    "stage": "accounts_review",
                    "snapshot": {"spendingPolicy": 1}
                }],
                "blockedReason": null
            },
            "currentStep": 0,
            "decisions": [],
            "version": 1,
            "evidenceVersion": 1
        })
        .to_string();
        sqlx::query("UPDATE employee_requests SET approval_json=$1 WHERE id='request-override-stage'")
            .bind(wrong_stage)
            .execute(pool.raw())
            .await
            .unwrap();
        let decide = |id: &str, command: &str, proof: erpx_identity_access_server::public::DeviceProof, selection: erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest| {
            service.decide_employee_request_with_context(
                "acme.example.test",
                proof,
                move || Ok(selection),
                id.to_owned(),
                ActEmployeeRequestInput {
                    action: "approve".into(),
                    expected_version: 1,
                    note: "Approved as the superior".into(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: None,
                    override_decision: true,
                    approver_user_id: None,
                    attachment_set_ids: vec![],
                },
                key(command),
            )
        };
        let approved = decide("request-override", "override:approve-1", p.reviewer.clone(), p.reviewer_selection.clone()).await.unwrap();
        assert_eq!(approved.0.as_str(), json!({"id": "request-override", "version": 2, "state": "blocked"}).to_string());
        let saved: String = sqlx::query_scalar("SELECT approval_json FROM employee_requests WHERE id='request-override'").fetch_one(pool.raw()).await.unwrap();
        let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(saved["decisions"][0]["override"], true);
        assert_eq!(saved["decisions"][0]["originalApproverUserId"], "head-user");
        assert_eq!(saved["decisions"][0]["actualApproverUserId"], "fixture-b");
        assert_eq!(saved["decidedBy"], "fixture-b");
        let wrong = decide("request-override-stage", "override:stage", p.reviewer.clone(), p.reviewer_selection.clone()).await.unwrap_err();
        assert_eq!(business(wrong).code, "OVERRIDE_STEP_CHANGED");
        let denied = decide("request-override-denied", "override:denied", p.maker.clone(), p.maker_selection.clone()).await.unwrap_err();
        assert_eq!(business(denied).code, "APPROVER_UNAVAILABLE");
    })
    .await;
}

#[tokio::test]
async fn submits_purchase_requests_through_the_expense_route() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        sqlx::raw_sql(
            "INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) \
             VALUES('level-1','company','L1','Executive',1,1,1,0,0,1),('level-2','company','L2','Manager',2,1,1,0,0,2),('level-3','company','L3','Staff',3,1,1,0,0,3) ON CONFLICT DO NOTHING;\
             INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,is_ceo,active,version,created_by,created_at,updated_at) \
             VALUES('pos-req','company','branch','dept','Requester','level-3',0,1,1,'fixture-a',0,0),\
                   ('pos-prep','company','branch','dept','Preparer','level-3',0,1,1,'fixture-a',0,0),\
                   ('pos-head','company','branch','dept','Head','level-2',0,1,1,'fixture-a',0,0),\
                   ('pos-ceo','company',NULL,NULL,'CEO','level-1',1,1,1,'fixture-a',0,0),\
                   ('pos-payer','company','branch','dept','Treasury','level-2',0,1,1,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) \
             VALUES('person-a','fixture-a','company','Fixture A','TH','active',1,'fixture-a',0,0),\
                   ('person-b','fixture-b','company','Fixture B','TH','active',1,'fixture-a',0,0),\
                   ('person-head','head-user','company','Head Person','TH','active',1,'fixture-a',0,0),\
                   ('person-rev','reviewer-user','company','Reviewer Person','TH','active',1,'fixture-a',0,0),\
                   ('person-pay','payer-user','company','Payer Person','TH','active',1,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
             DELETE FROM hr_engagements WHERE id IN ('engagement-a','engagement-b','engagement-head','engagement-rev','engagement-pay');\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,version,created_by,created_at,updated_at,level_id,manager_person_id,position_id) \
             VALUES('engagement-a','person-a','company','branch','dept','employee','salaried','active','2020-01-01','Staff','THB',1,'fixture-a',0,0,'level-3','person-head','pos-req'),\
                   ('engagement-b','person-b','company','branch','dept','employee','salaried','active','2020-01-01','Preparer','THB',1,'fixture-a',0,0,'level-3','person-pay','pos-prep'),\
                   ('engagement-head','person-head','company','branch','dept','employee','salaried','active','2020-01-01','Head','THB',1,'fixture-a',0,0,'level-2','person-rev','pos-head'),\
                   ('engagement-rev','person-rev','company',NULL,NULL,'employee','salaried','active','2020-01-01','CEO','THB',1,'fixture-a',0,0,'level-1',NULL,'pos-ceo'),\
                   ('engagement-pay','person-pay','company','branch','dept','employee','salaried','active','2020-01-01','Treasury','THB',1,'fixture-a',0,0,'level-2','person-rev','pos-payer');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) \
             VALUES('*','custom_preparer','Synthetic preparer',false,1,'active'),\
                   ('*','custom_reviewer','Synthetic reviewer',false,1,'active'),\
                   ('*','custom_payer','Synthetic payer',false,1,'active') ON CONFLICT DO NOTHING;\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
             VALUES('*','custom_records_writer',2,'[\"records.read\",\"workflow.people_manager\",\"company.owner\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0),\
                   ('*','custom_preparer',1,'[\"records.read\",\"workflow.finance_preparer\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0),\
                   ('*','custom_reviewer',1,'[\"records.read\",\"workflow.finance_approver\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0),\
                   ('*','custom_payer',1,'[\"records.read\",\"workflow.treasury\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
             UPDATE iam_roles SET published_revision=2 WHERE id='custom_records_writer';\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) \
             VALUES('assignment-head','head-user','custom_records_writer','[\"support\"]','company',NULL,0,4102444800000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
                   ('assignment-pay','payer-user','custom_payer','[\"support\"]','company',NULL,0,4102444800000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
                   ('assignment-rev','reviewer-user','custom_reviewer','[\"support\"]','company',NULL,0,4102444800000,NULL,1,'holding',NULL,NULL,'manual',NULL) ON CONFLICT DO NOTHING;\
             UPDATE assignments SET role='custom_preparer',valid_from=0,valid_until=4102444800000 WHERE user_id='fixture-b' AND company_id='company';\
             INSERT INTO authority_seats(company_id,kind,scope_id,version,person_id,effective_at) \
             VALUES('company','head','dept',1,'person-head',0) \
             ON CONFLICT(company_id,kind,scope_id) DO UPDATE SET person_id=excluded.person_id,effective_at=excluded.effective_at;",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        for id in ["request-purchase", "request-purchase-blocked"] {
            sqlx::query("INSERT INTO employee_requests(id,company_id,branch_id,department_id,kind,category,title,description,location,impact,items_json,currency,state,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES($1,'company','branch','dept','purchase','supplies','Buy supplies','Order the listed supplies','Office','normal','[{\"description\":\"Paper\",\"quantity\":\"2\"}]','','draft','fixture-a','fixture-a',1,1,0,0)")
                .bind(id)
                .execute(pool.raw())
                .await
                .unwrap();
        }
        let submit = |id: &str, command: &str| {
            service.submit_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                { let selection = p.maker_selection.clone(); move || Ok(selection) },
                id.to_owned(),
                ActEmployeeRequestInput {
                    action: "submit".into(),
                    expected_version: 1,
                    note: String::new(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: None,
                    override_decision: false,
                    approver_user_id: None,
                    attachment_set_ids: vec![],
                },
                key(command),
            )
        };
        let submitted = submit("request-purchase", "purchase:submit-1").await.unwrap();
        assert_eq!(submitted.0.as_str(), json!({"id": "request-purchase", "version": 2, "state": "awaiting_approval"}).to_string());
        let saved: (String, String) = sqlx::query_as("SELECT approval_json,engagement_id FROM employee_requests WHERE id='request-purchase'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(saved.1, "engagement-a");
        let approval: serde_json::Value = serde_json::from_str(&saved.0).unwrap();
        assert_eq!(approval["pool"], json!(["head-user"]));
        let steps = approval["route"]["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0]["stage"], "department_approval");
        assert_eq!(steps[1]["stage"], "accounts_review");
        assert_eq!(steps[1]["requiredRole"], "finance_preparer");
        assert_eq!(steps[1]["candidateUserIds"], json!(["fixture-b"]));
        assert_eq!(steps[2]["stage"], "accounts_approval");
        assert_eq!(steps[2]["requiredRole"], "finance_approver");
        assert_eq!(steps[2]["candidateUserIds"], json!(["reviewer-user"]));
        assert_eq!(steps[1]["snapshot"]["spendingPolicy"], 1);
        assert_eq!(steps[1]["snapshot"]["requestKind"], "purchase");
        let repaired = service
            .repair_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                { let selection = p.maker_selection.clone(); move || Ok(selection) },
                "request-purchase".to_owned(),
                ActEmployeeRequestInput {
                    action: "repair".into(),
                    expected_version: 2,
                    note: "Re-route the purchase approval".into(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: None,
                    override_decision: false,
                    approver_user_id: Some("head-user".into()),
                    attachment_set_ids: vec![],
                },
                key("purchase:repair-1"),
            )
            .await
            .unwrap();
        assert_eq!(repaired.0.as_str(), json!({"id": "request-purchase", "version": 3, "state": "awaiting_approval"}).to_string());
        let repaired_approval: String = sqlx::query_scalar("SELECT approval_json FROM employee_requests WHERE id='request-purchase'").fetch_one(pool.raw()).await.unwrap();
        let repaired_approval: serde_json::Value = serde_json::from_str(&repaired_approval).unwrap();
        assert_eq!(repaired_approval["repairedBy"], "fixture-a");
        assert_eq!(repaired_approval["pool"], json!(["head-user"]));
        assert_eq!(repaired_approval["decisions"], json!([]));
        let ineligible = service
            .repair_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                { let selection = p.maker_selection.clone(); move || Ok(selection) },
                "request-purchase".to_owned(),
                ActEmployeeRequestInput {
                    action: "repair".into(),
                    expected_version: 3,
                    note: "Pick another approver".into(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: None,
                    override_decision: false,
                    approver_user_id: Some("other-user".into()),
                    attachment_set_ids: vec![],
                },
                key("purchase:repair-ineligible"),
            )
            .await
            .unwrap_err();
        assert_eq!(business(ineligible).code, "REPLACEMENT_INELIGIBLE");
        sqlx::query("UPDATE authority_seats SET person_id=NULL WHERE company_id='company' AND kind='head' AND scope_id='dept'")
            .execute(pool.raw())
            .await
            .unwrap();
        let blocked = submit("request-purchase-blocked", "purchase:submit-blocked").await.unwrap();
        assert_eq!(blocked.0.as_str(), json!({"id": "request-purchase-blocked", "version": 2, "state": "blocked"}).to_string());
        let blocked_approval: String = sqlx::query_scalar("SELECT approval_json FROM employee_requests WHERE id='request-purchase-blocked'").fetch_one(pool.raw()).await.unwrap();
        let blocked_approval: serde_json::Value = serde_json::from_str(&blocked_approval).unwrap();
        assert_eq!(blocked_approval["route"]["blockedReason"], "Appoint a department head or publish an acting flow.");
    })
    .await;
}

#[tokio::test]
async fn native_submit_and_resolve_bind_employee_request_attachments_in_the_same_unit() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        sqlx::raw_sql(
            "INSERT INTO service_teams(id,company_id,name,active,version,configuration_json,created_by,created_at,updated_at) \
             VALUES('attachment-team','company','IT attachments',1,1,'{}','fixture-a',0,0);\
             INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) \
             VALUES('company','attachment-team','fixture-a','lead');\
             INSERT INTO service_team_coverage(company_id,team_id,category,scope_kind,scope_node_id) \
             VALUES('company','attachment-team','it','holding','company');\
             INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,team_id,assignee_user_id,requester_user_id,created_by,version,evidence_version,created_at,updated_at) \
             VALUES('request-attachment-submit','company','service','it','Bind submission','Attach proof','Office','normal','[]','','draft',NULL,NULL,'fixture-a','fixture-a',1,1,0,0),\
             ('request-attachment-resolve','company','service','it','Bind fulfillment','Attach completion','Office','normal','[]','','in_progress','attachment-team','fixture-a','other-user','fixture-a',3,1,0,0);\
             INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) \
             VALUES('attachment-upload-submit','employee_request','request-attachment-submit','request_evidence','proof.png','image/png',10,'attachment-staging-submit','ready','fixture-a',4102444800000,0,0),\
             ('attachment-upload-resolve','employee_request','request-attachment-resolve','fulfillment','done.png','image/png',10,'attachment-staging-resolve','ready','fixture-a',4102444800000,0,0);\
             INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) \
             VALUES('attachment-file-submit','attachment-upload-submit','employee_request','request-attachment-submit','request_evidence','attachment-object-submit',1,'proof.png','image/png',10,repeat('a',64),'fixture-a',0,'company','image/png','available',1,1),\
             ('attachment-file-resolve','attachment-upload-resolve','employee_request','request-attachment-resolve','fulfillment','attachment-object-resolve',1,'done.png','image/png',10,repeat('b',64),'fixture-a',0,'company','image/png','available',1,1);\
             INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) \
             VALUES('attachment-set-submit','company',NULL,NULL,'employee_request','request-attachment-submit','action','request:submit','request_evidence',1,1,'confidential','[]',1,2,'draft','fixture-a',0,0),\
             ('attachment-set-resolve','company',NULL,NULL,'employee_request','request-attachment-resolve','action','request:resolve','fulfillment',3,1,'confidential','[]',1,2,'draft','fixture-a',0,0);\
             INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) \
             VALUES('attachment-link-submit','attachment-set-submit','attachment-file-submit','draft','fixture-a',0,4102444800000),\
             ('attachment-link-resolve','attachment-set-resolve','attachment-file-resolve','draft','fixture-a',0,4102444800000)",
        )
        .execute(pool.raw())
        .await
        .unwrap();

        let submit = service
            .submit_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                { let selection = p.maker_selection.clone(); move || Ok(selection) },
                "request-attachment-submit".to_owned(),
                ActEmployeeRequestInput {
                    action: "submit".into(),
                    expected_version: 1,
                    note: String::new(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: None,
                    override_decision: false,
                    approver_user_id: None,
                    attachment_set_ids: vec!["attachment-set-submit".into()],
                },
                key("request:attachment-submit"),
            )
            .await
            .unwrap();
        assert_eq!(submit.0.as_str(), json!({"id":"request-attachment-submit","version":2,"state":"queued"}).to_string());
        let submit_binding: (String, String) = sqlx::query_as(
            "SELECT state,bound_command_id FROM attachment_sets WHERE id='attachment-set-submit'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(submit_binding, ("bound".into(), "request:attachment-submit".into()));
        let submit_link: (String, String, String) = sqlx::query_as(
            "SELECT state,binding_type,binding_id FROM attachment_links WHERE id='attachment-link-submit'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(submit_link, ("bound".into(), "request_submission".into(), "request-attachment-submit:submit:2".into()));
        let submit_event: String = sqlx::query_scalar(
            "SELECT evidence_json FROM employee_request_events WHERE request_id='request-attachment-submit' AND action='submit'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let submit_event: serde_json::Value = serde_json::from_str(&submit_event).unwrap();
        assert_eq!(submit_event["attachmentSetIds"], json!(["attachment-set-submit"]));

        let replay = service
            .submit_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                { let selection = p.maker_selection.clone(); move || Ok(selection) },
                "request-attachment-submit".to_owned(),
                ActEmployeeRequestInput {
                    action: "submit".into(),
                    expected_version: 1,
                    note: String::new(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: None,
                    override_decision: false,
                    approver_user_id: None,
                    attachment_set_ids: vec!["attachment-set-submit".into()],
                },
                key("request:attachment-submit"),
            )
            .await
            .unwrap();
        assert_eq!(replay.0.as_str(), submit.0.as_str());
        let submit_events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM employee_request_events WHERE request_id='request-attachment-submit' AND action='submit'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(submit_events, 1);

        let resolve = service
            .act_employee_request_with_context(
                "acme.example.test",
                p.maker.clone(),
                { let selection = p.maker_selection.clone(); move || Ok(selection) },
                "request-attachment-resolve".to_owned(),
                ActEmployeeRequestInput {
                    action: "resolve".into(),
                    expected_version: 3,
                    note: "Completed".into(),
                    asset_reference: String::new(),
                    assignee_user_id: None,
                    team_id: None,
                    purchase_order_id: None,
                    override_decision: false,
                    approver_user_id: None,
                    attachment_set_ids: vec!["attachment-set-resolve".into()],
                },
                key("request:attachment-resolve"),
            )
            .await
            .unwrap();
        assert_eq!(resolve.0.as_str(), json!({"id":"request-attachment-resolve","version":4,"state":"resolved"}).to_string());
        let resolve_binding: (String, String) = sqlx::query_as(
            "SELECT state,bound_command_id FROM attachment_sets WHERE id='attachment-set-resolve'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(resolve_binding, ("bound".into(), "request:attachment-resolve".into()));
        let resolve_link: (String, String, String) = sqlx::query_as(
            "SELECT state,binding_type,binding_id FROM attachment_links WHERE id='attachment-link-resolve'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(resolve_link, ("bound".into(), "request_fulfillment".into(), "request-attachment-resolve:resolve:4".into()));
        let resolve_event: String = sqlx::query_scalar(
            "SELECT evidence_json FROM employee_request_events WHERE request_id='request-attachment-resolve' AND action='resolve'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let resolve_event: serde_json::Value = serde_json::from_str(&resolve_event).unwrap();
        assert_eq!(resolve_event["attachmentSetIds"], json!(["attachment-set-resolve"]));
    })
    .await;
}
