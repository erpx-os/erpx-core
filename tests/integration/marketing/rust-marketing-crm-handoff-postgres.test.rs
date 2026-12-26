#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_marketing_server::public::lead_candidate::{
    CrmLeadHandoffPort, MarketingCommandReceipt, MarketingCrmHandoffPort, MarketingCrmLeadRequest,
    MarketingCrmLeadResult, MarketingLeadActionInput, MarketingLeadActor, PgMarketingLead,
    handoff_candidate_on_connection,
};
use erpx_marketing_server::public::native_r3_marketing::{
    DirectNativeR3CrmActorFactory, NativeR3CrmActorFactory, crm_actor_from_marketing_actor,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, RecordId, TimestampMillis};
use sqlx::PgConnection;

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected owner business failure, got {other:?}"),
    }
}

fn lead_actor(user: &str, assignment: &str, permissions: &[&str]) -> MarketingLeadActor {
    MarketingLeadActor {
        user_id: user.into(),
        company_id: "company".into(),
        branch_id: Some(RecordId::new("branch").unwrap()),
        department_id: None,
        assignment_id: assignment.into(),
        role: Some("sales_manager".into()),
        authority_revision: Some(1),
        assignment_version: Some(1),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        modules: vec!["marketing".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn owner() -> MarketingLeadActor {
    lead_actor(
        "owner",
        "assignment-owner",
        &[
            "records.read",
            "records.write",
            "commerce.read",
            "commerce.sales",
        ],
    )
}

fn reviewer() -> MarketingLeadActor {
    lead_actor(
        "reviewer",
        "assignment-reviewer",
        &[
            "records.read",
            "records.write",
            "commerce.read",
            "commerce.sales",
        ],
    )
}

fn handoff_action(expected_version: i64, due_date: Option<&str>) -> MarketingLeadActionInput {
    MarketingLeadActionInput {
        action: "handoff".into(),
        expected_version,
        reason: "Reviewed current candidate".into(),
        event_type: None,
        channel: None,
        due_date: due_date.map(|value| value.to_owned()),
    }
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
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('branch','branch','branch','Branch','company','company','branch','active',1),\
         ('department','department','department','Department','branch','company','branch','active',1);\
         INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) VALUES \
         ('company','owner','local:owner','active','local',1),\
         ('company','reviewer','local:reviewer','active','local',1);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,scope_kind,scope_node_id,source) VALUES \
         ('assignment-owner','owner','sales_manager','[\"marketing\"]','company','branch',0,9000000000000,NULL,'branch','branch','manual'),\
         ('assignment-reviewer','reviewer','sales_manager','[\"marketing\"]','company','branch',0,9000000000000,NULL,'branch','branch','manual');\
         INSERT INTO marketing_assets(id,company_id,kind,name,configuration_json,preview_json,status,created_by,reviewed_by,version,created_at,updated_at) VALUES \
         ('form-company','company','form','Lead form','{\"consentRequired\":true}','{}','active','owner','reviewer',1,10,10),\
         ('form-foreign','foreign','form','Foreign form','{\"consentRequired\":true}','{}','active','owner','reviewer',1,10,10);\
         INSERT INTO marketing_campaigns(id,company_id,code,name,created_by,created_at) VALUES \
         ('campaign-autumn','company','AUTUMN','Autumn demand','owner',10),\
         ('campaign-foreign','foreign','FOREIGN','Foreign demand','owner',11);\
         INSERT INTO marketing_asset_events(id,asset_id,version,action,actor_id,reason,status,created_at) VALUES \
         ('activation-company','form-company',1,'activate','reviewer','approved','active',10),\
         ('activation-foreign','form-foreign',1,'activate','reviewer','approved','active',10);\
         INSERT INTO marketing_lead_candidates(id,company_id,branch_id,department_id,form_id,form_version,contact_name,contact_detail,consent_evidence,attribution_json,brief,status,crm_lead_id,created_by,reviewed_by,version,created_at,updated_at) VALUES \
         ('candidate-handoff','company','branch',NULL,'form-company',1,'Native candidate','native@example.test','Signed web consent','{\"campaign\":\"AUTUMN\",\"source\":\"web\",\"campaignId\":\"campaign-autumn\"}','Requested a call','pending',NULL,'owner',NULL,1,100,100),\
         ('candidate-plain','company','branch',NULL,'form-company',1,'Plain candidate','plain@example.test','Signed web consent','{\"campaign\":\"SPRING\",\"source\":\"email\"}','Requested a callback','pending',NULL,'owner',NULL,1,101,101),\
         ('candidate-foreign','foreign','foreign-branch',NULL,'form-foreign',1,'Foreign candidate','foreign@example.test','Signed web consent','{\"campaign\":\"FOREIGN\",\"source\":\"web\",\"campaignId\":\"campaign-foreign\"}','Foreign brief','pending',NULL,'owner',NULL,1,102,102);\
         INSERT INTO marketing_engagement_events(id,candidate_id,version,event_type,channel,evidence,actor_id,created_at) VALUES \
         ('submission-handoff','candidate-handoff',1,'form_submit','web','evidence','owner',100),\
         ('submission-plain','candidate-plain',1,'form_submit','web','evidence','owner',101),\
         ('submission-foreign','candidate-foreign',1,'form_submit','web','evidence','owner',102);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn run_handoff(
    pool: &DatabasePool,
    actor: &MarketingLeadActor,
    candidate_id: &str,
    input: &MarketingLeadActionInput,
    key: &str,
) -> Result<MarketingCommandReceipt, BusinessError> {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), {
            let actor = actor.clone();
            let candidate_id = candidate_id.to_owned();
            let input = input.clone();
            let key = key.to_owned();
            move |c| {
                let actor = actor.clone();
                let candidate_id = candidate_id.clone();
                let input = input.clone();
                let key = key.clone();
                Box::pin(async move {
                    let (crm_actor, department_id) =
                        match DirectNativeR3CrmActorFactory.crm_actor(&actor) {
                            Ok(value) => value,
                            Err(error) => return Err(PgTransactionError::Business(error)),
                        };
                    let mut repository = PgMarketingLead;
                    handoff_candidate_on_connection(
                        &actor,
                        &candidate_id,
                        &input,
                        &key,
                        &mut repository,
                        crm_actor,
                        department_id,
                        c,
                        NOW,
                    )
                    .await
                })
            }
        })
        .await
        .map_err(business)
}

async fn direct_create(
    c: &mut PgConnection,
    actor: &MarketingLeadActor,
    department_id: Option<String>,
    request: &MarketingCrmLeadRequest,
    key: &str,
) -> Result<MarketingCrmLeadResult, PgTransactionError<BusinessError>> {
    let (crm_actor, _) = crm_actor_from_marketing_actor(actor);
    let mut port = CrmLeadHandoffPort {
        actor: crm_actor,
        department_id,
    };
    port.create_lead(c, request, key, NOW.get()).await
}

fn request_fixture(campaign_id: Option<&str>) -> MarketingCrmLeadRequest {
    MarketingCrmLeadRequest {
        branch_id: "branch".into(),
        title: "Marketing lead · Native candidate".into(),
        contact_name: "Native candidate".into(),
        contact_detail: "native@example.test".into(),
        source: "Marketing form form-company; campaign campaign-autumn; source web".into(),
        source_evidence: "Reviewed candidate candidate-handoff from form form-company version 1"
            .into(),
        source_kind: "form".into(),
        source_id: "candidate-handoff".into(),
        campaign_id: campaign_id.map(|value| value.to_owned()),
        brief: "Requested a call".into(),
        due_date: "2026-11-20".into(),
    }
}

async fn crm_counts(pool: &DatabasePool) -> (i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM crm_leads),\
         (SELECT count(*) FROM crm_accounts),\
         (SELECT count(*) FROM crm_contacts),\
         (SELECT count(*) FROM crm_case_events)",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn candidate_state(
    pool: &DatabasePool,
    candidate_id: &str,
) -> (String, i64, Option<String>, Option<String>) {
    sqlx::query_as(
        "SELECT status,version,reviewed_by,crm_lead_id FROM marketing_lead_candidates WHERE id=$1",
    )
    .bind(candidate_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn assert_no_handoff_effects(pool: &DatabasePool, key: &str) {
    assert_eq!(
        candidate_state(pool, "candidate-handoff").await,
        ("pending".into(), 1, None, None)
    );
    assert_eq!(crm_counts(pool).await, (0, 0, 0, 0));
    let engagements: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM marketing_engagement_events WHERE candidate_id='candidate-handoff'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    assert_eq!(engagements, 1);
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .fetch_one(pool.raw())
            .await
            .unwrap();
    assert_eq!(receipts, 0);
}

#[tokio::test]
async fn real_handoff_creates_crm_graph_and_replays_once() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let receipt = run_handoff(
            &pool,
            &reviewer(),
            "candidate-handoff",
            &handoff_action(1, Some("2026-11-20")),
            "handoff-real-1",
        )
        .await
        .unwrap();
        assert_eq!(receipt.id, "candidate-handoff");
        assert_eq!(receipt.status, "handed_off");
        assert_eq!(receipt.version, 2);
        assert_eq!(
            receipt.crm_lead_id.as_deref(),
            Some("lead-handoff-real-1-crm")
        );
        let lead: (String, String, String, String) = sqlx::query_as(
            "SELECT title,source,owner_id,due_date FROM crm_leads \
             WHERE id='lead-handoff-real-1-crm'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            lead,
            (
                "Marketing lead · Native candidate".into(),
                "Marketing form form-company; campaign campaign-autumn; source web".into(),
                "reviewer".into(),
                "2026-11-20".into(),
            )
        );
        let facts: (String, String, String, String) = sqlx::query_as(
            "SELECT brief,contact_name,contact_detail,branch_id FROM crm_leads \
             WHERE id='lead-handoff-real-1-crm'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            facts,
            (
                "Requested a call".into(),
                "Native candidate".into(),
                "native@example.test".into(),
                "branch".into(),
            )
        );
        let links: (Option<String>, String, String) = sqlx::query_as(
            "SELECT department_id,account_id,contact_id FROM crm_leads \
             WHERE id='lead-handoff-real-1-crm'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            links,
            (
                None,
                "account-handoff-real-1-crm".into(),
                "contact-handoff-real-1-crm".into(),
            )
        );
        let account: (String, String, String) = sqlx::query_as(
            "SELECT kind,name,company_id FROM crm_accounts \
             WHERE id='account-handoff-real-1-crm'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            account,
            (
                "individual".into(),
                "Native candidate".into(),
                "company".into()
            )
        );
        let contact: (String, String, String) = sqlx::query_as(
            "SELECT account_id,name,detail FROM crm_contacts \
             WHERE id='contact-handoff-real-1-crm'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            contact,
            (
                "account-handoff-real-1-crm".into(),
                "Native candidate".into(),
                "native@example.test".into(),
            )
        );
        let event: (String, i64, String, String) = sqlx::query_as(
            "SELECT action,version,actor_id,reason FROM crm_case_events \
             WHERE id='crm-event-handoff-real-1-crm-lead'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            event,
            ("create".into(), 1, "reviewer".into(), "Requested a call".into())
        );
        let snapshot: serde_json::Value = sqlx::query_scalar(
            "SELECT snapshot_json FROM crm_case_events \
             WHERE id='crm-event-handoff-real-1-crm-lead'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(snapshot["branchId"], "branch");
        assert_eq!(snapshot["title"], "Marketing lead · Native candidate");
        assert_eq!(snapshot["contactName"], "Native candidate");
        assert_eq!(snapshot["contactDetail"], "native@example.test");
        assert_eq!(
            snapshot["source"],
            "Marketing form form-company; campaign campaign-autumn; source web"
        );
        assert_eq!(snapshot["brief"], "Requested a call");
        assert_eq!(snapshot["dueDate"], "2026-11-20");
        assert_eq!(
            snapshot["sourceEvidence"],
            "Reviewed candidate candidate-handoff from form form-company version 1"
        );
        assert_eq!(snapshot["sourceKind"], "form");
        assert_eq!(snapshot["sourceId"], "candidate-handoff");
        assert_eq!(snapshot["campaignId"], "campaign-autumn");
        assert!(snapshot.get("accountId").is_none());
        assert!(snapshot.get("contactId").is_none());
        assert_eq!(
            candidate_state(&pool, "candidate-handoff").await,
            (
                "handed_off".into(),
                2,
                Some("reviewer".into()),
                Some("lead-handoff-real-1-crm".into()),
            )
        );
        let engagement: (i64, String, String, String) = sqlx::query_as(
            "SELECT version,event_type,channel,evidence FROM marketing_engagement_events \
             WHERE candidate_id='candidate-handoff' AND version=2",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            engagement,
            (
                2,
                "crm_handoff".into(),
                "internal".into(),
                "Reviewed current candidate".into(),
            )
        );
        assert_eq!(crm_counts(&pool).await, (1, 1, 1, 1));
        let replay = run_handoff(
            &pool,
            &reviewer(),
            "candidate-handoff",
            &handoff_action(1, Some("2026-11-20")),
            "handoff-real-1",
        )
        .await
        .unwrap();
        assert_eq!(replay, receipt);
        assert_eq!(crm_counts(&pool).await, (1, 1, 1, 1));
        let conflict = run_handoff(
            &pool,
            &reviewer(),
            "candidate-handoff",
            &handoff_action(1, Some("2026-11-21")),
            "handoff-real-1",
        )
        .await
        .unwrap_err();
        assert_eq!(conflict.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(crm_counts(&pool).await, (1, 1, 1, 1));
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id='handoff-real-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 1);
        let engagements: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM marketing_engagement_events WHERE candidate_id='candidate-handoff'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(engagements, 2);
    })
    .await;
}

#[tokio::test]
async fn handoff_without_campaign_omits_campaign_and_defaults_due_date() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let receipt = run_handoff(
            &pool,
            &reviewer(),
            "candidate-plain",
            &handoff_action(1, None),
            "handoff-plain-1",
        )
        .await
        .unwrap();
        assert_eq!(receipt.status, "handed_off");
        assert_eq!(receipt.version, 2);
        assert_eq!(
            receipt.crm_lead_id.as_deref(),
            Some("lead-handoff-plain-1-crm")
        );
        let lead: (String, String) = sqlx::query_as(
            "SELECT source,due_date FROM crm_leads WHERE id='lead-handoff-plain-1-crm'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            lead,
            (
                "Marketing form form-company; campaign Unspecified; source email".into(),
                "2027-01-22".into(),
            )
        );
        let snapshot: serde_json::Value = sqlx::query_scalar(
            "SELECT snapshot_json FROM crm_case_events \
             WHERE lead_id='lead-handoff-plain-1-crm'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(snapshot.get("campaignId").is_none());
        assert_eq!(snapshot["dueDate"], "2027-01-22");
        assert_eq!(snapshot["sourceId"], "candidate-plain");
        assert_eq!(snapshot["sourceKind"], "form");
        assert_eq!(crm_counts(&pool).await, (1, 1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn handoff_negatives_leave_no_crm_rows() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let due = Some("2026-11-20");
        let independent = run_handoff(
            &pool,
            &owner(),
            "candidate-handoff",
            &handoff_action(1, due),
            "neg-owner",
        )
        .await
        .unwrap_err();
        assert_eq!(independent.code, "MARKETING_INDEPENDENT_REVIEW_REQUIRED");
        assert_no_handoff_effects(&pool, "neg-owner").await;
        let stale = run_handoff(
            &pool,
            &reviewer(),
            "candidate-handoff",
            &handoff_action(2, due),
            "neg-stale",
        )
        .await
        .unwrap_err();
        assert_eq!(stale.code, "MARKETING_CANDIDATE_CHANGED");
        assert_no_handoff_effects(&pool, "neg-stale").await;
        let missing = run_handoff(
            &pool,
            &reviewer(),
            "candidate-missing",
            &handoff_action(1, due),
            "neg-missing",
        )
        .await
        .unwrap_err();
        assert_eq!(missing.code, "MARKETING_CANDIDATE_NOT_FOUND");
        assert_no_handoff_effects(&pool, "neg-missing").await;
        let foreign = run_handoff(
            &pool,
            &reviewer(),
            "candidate-foreign",
            &handoff_action(1, due),
            "neg-foreign",
        )
        .await
        .unwrap_err();
        assert_eq!(foreign.code, "MARKETING_CANDIDATE_NOT_FOUND");
        assert_no_handoff_effects(&pool, "neg-foreign").await;
        let wrong_action = MarketingLeadActionInput {
            action: "record-engagement".into(),
            expected_version: 1,
            reason: "Reviewed current candidate".into(),
            event_type: Some("email_open".into()),
            channel: Some("email".into()),
            due_date: None,
        };
        let wrong = run_handoff(
            &pool,
            &reviewer(),
            "candidate-handoff",
            &wrong_action,
            "neg-action",
        )
        .await
        .unwrap_err();
        assert_eq!(wrong.code, "MARKETING_REQUEST_INVALID");
        assert_no_handoff_effects(&pool, "neg-action").await;
        let no_sales = lead_actor(
            "reviewer",
            "assignment-reviewer",
            &["records.read", "records.write", "commerce.read"],
        );
        let sales = run_handoff(
            &pool,
            &no_sales,
            "candidate-handoff",
            &handoff_action(1, due),
            "neg-nosales",
        )
        .await
        .unwrap_err();
        assert_eq!(sales.code, "CRM_LEAD_SALES_REQUIRED");
        assert_no_handoff_effects(&pool, "neg-nosales").await;
        let no_read = lead_actor(
            "reviewer",
            "assignment-reviewer",
            &["records.read", "records.write", "commerce.sales"],
        );
        let read = run_handoff(
            &pool,
            &no_read,
            "candidate-handoff",
            &handoff_action(1, due),
            "neg-noread",
        )
        .await
        .unwrap_err();
        assert_eq!(read.code, "CRM_PERMISSION_REQUIRED");
        assert_no_handoff_effects(&pool, "neg-noread").await;
        let mut expired = reviewer();
        expired.expires_at = NOW.get();
        let expiry = run_handoff(
            &pool,
            &expired,
            "candidate-handoff",
            &handoff_action(1, due),
            "neg-expired",
        )
        .await
        .unwrap_err();
        assert_eq!(expiry.code, "WORK_CONTEXT_CHANGED");
        assert_no_handoff_effects(&pool, "neg-expired").await;
        let no_write = lead_actor(
            "reviewer",
            "assignment-reviewer",
            &["records.read", "commerce.read", "commerce.sales"],
        );
        let write = run_handoff(
            &pool,
            &no_write,
            "candidate-handoff",
            &handoff_action(1, due),
            "neg-nowrite",
        )
        .await
        .unwrap_err();
        assert_eq!(write.code, "MARKETING_RECORD_WRITE_REQUIRED");
        assert_no_handoff_effects(&pool, "neg-nowrite").await;
        let recovered = run_handoff(
            &pool,
            &reviewer(),
            "candidate-handoff",
            &handoff_action(1, due),
            "neg-recover",
        )
        .await
        .unwrap();
        assert_eq!(recovered.status, "handed_off");
        assert_eq!(recovered.version, 2);
        assert_eq!(
            recovered.crm_lead_id.as_deref(),
            Some("lead-neg-recover-crm")
        );
        assert_eq!(crm_counts(&pool).await, (1, 1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn crm_port_writes_on_caller_connection_and_rolls_back_with_caller() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let created = PgUnitOfWork::new(pool.clone())
            .run::<MarketingCrmLeadResult, BusinessError, _>(TransactionOptions::default(), {
                let actor = reviewer();
                let request = request_fixture(Some("campaign-autumn"));
                move |c| {
                    let actor = actor.clone();
                    let request = request.clone();
                    Box::pin(async move {
                        direct_create(c, &actor, Some("department".into()), &request, "direct-1")
                            .await
                    })
                }
            })
            .await
            .map_err(business)
            .unwrap();
        assert_eq!(created.lead_id, "lead-direct-1");
        let lead: (Option<String>, String, String) = sqlx::query_as(
            "SELECT department_id,account_id,contact_id FROM crm_leads WHERE id='lead-direct-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            lead,
            (
                Some("department".into()),
                "account-direct-1".into(),
                "contact-direct-1".into(),
            )
        );
        let snapshot: serde_json::Value = sqlx::query_scalar(
            "SELECT snapshot_json FROM crm_case_events WHERE lead_id='lead-direct-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(snapshot["campaignId"], "campaign-autumn");
        assert_eq!(snapshot["sourceKind"], "form");
        let plain = PgUnitOfWork::new(pool.clone())
            .run::<MarketingCrmLeadResult, BusinessError, _>(TransactionOptions::default(), {
                let actor = reviewer();
                let request = request_fixture(None);
                move |c| {
                    let actor = actor.clone();
                    let request = request.clone();
                    Box::pin(
                        async move { direct_create(c, &actor, None, &request, "direct-2").await },
                    )
                }
            })
            .await
            .map_err(business)
            .unwrap();
        assert_eq!(plain.lead_id, "lead-direct-2");
        let plain_snapshot: serde_json::Value = sqlx::query_scalar(
            "SELECT snapshot_json FROM crm_case_events WHERE lead_id='lead-direct-2'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(plain_snapshot.get("campaignId").is_none());
        assert_eq!(crm_counts(&pool).await, (2, 2, 2, 2));
        let rolled_back = PgUnitOfWork::new(pool.clone())
            .run::<(), BusinessError, _>(TransactionOptions::default(), {
                let actor = reviewer();
                let request = request_fixture(Some("campaign-autumn"));
                move |c| {
                    let actor = actor.clone();
                    let request = request.clone();
                    Box::pin(async move {
                        let created = direct_create(c, &actor, None, &request, "direct-3").await?;
                        assert_eq!(created.lead_id, "lead-direct-3");
                        Err(
                            BusinessError::invalid("TEST_ROLLBACK", "Intentional caller rollback.")
                                .into(),
                        )
                    })
                }
            })
            .await
            .map_err(business)
            .unwrap_err();
        assert_eq!(rolled_back.code, "TEST_ROLLBACK");
        assert_eq!(crm_counts(&pool).await, (2, 2, 2, 2));
        let no_sales = lead_actor(
            "reviewer",
            "assignment-reviewer",
            &["records.read", "records.write", "commerce.read"],
        );
        let denied = PgUnitOfWork::new(pool.clone())
            .run::<MarketingCrmLeadResult, BusinessError, _>(TransactionOptions::default(), {
                let actor = no_sales;
                let request = request_fixture(Some("campaign-autumn"));
                move |c| {
                    let actor = actor.clone();
                    let request = request.clone();
                    Box::pin(
                        async move { direct_create(c, &actor, None, &request, "direct-4").await },
                    )
                }
            })
            .await
            .map_err(business)
            .unwrap_err();
        assert_eq!(denied.code, "CRM_LEAD_SALES_REQUIRED");
        let empty_key = PgUnitOfWork::new(pool.clone())
            .run::<MarketingCrmLeadResult, BusinessError, _>(TransactionOptions::default(), {
                let actor = reviewer();
                let request = request_fixture(Some("campaign-autumn"));
                move |c| {
                    let actor = actor.clone();
                    let request = request.clone();
                    Box::pin(async move { direct_create(c, &actor, None, &request, "").await })
                }
            })
            .await
            .map_err(business)
            .unwrap_err();
        assert_eq!(empty_key.code, "CRM_LEAD_INPUT_INVALID");
        assert_eq!(crm_counts(&pool).await, (2, 2, 2, 2));
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM command_receipts")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(receipts, 0);
    })
    .await;
}
