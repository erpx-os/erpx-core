//! Marketing candidate handoff through the real CRM lead port over real
//! migrated PostgreSQL. The CRM lead rows are created by the CRM owner on
//! the handoff transaction's connection: one commit persists candidate +
//! lead together, a CRM rejection rolls the candidate back to `pending`,
//! and a key replay returns the same receipt without a second lead.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_crm_server::public::leads_native::LeadActor;
use erpx_marketing_server::public::lead_candidate::{
    CrmLeadHandoffPort, MarketingLeadActionInput, MarketingLeadActor, MarketingLeadCandidateInput,
    PgMarketingLead, create_candidate, handoff_candidate,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, RecordId, TimestampMillis};
use std::collections::BTreeMap;

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(value) => value,
        PgTransactionError::Persistence(_) => panic!("unexpected persistence error"),
    }
}

fn lead_actor(user: &str, assignment: &str) -> MarketingLeadActor {
    MarketingLeadActor {
        user_id: user.into(),
        company_id: "company".into(),
        branch_id: Some(RecordId::new("branch").unwrap()),
        department_id: None,
        assignment_id: assignment.into(),
        role: Some("sales_manager".into()),
        authority_revision: Some(1),
        assignment_version: Some(1),
        permissions: vec!["records.read".into(), "records.write".into()],
        modules: vec!["marketing".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn crm_actor(can_sales: bool) -> LeadActor {
    LeadActor {
        user_id: "reviewer".into(),
        company_id: "company".into(),
        can_read: true,
        can_sales,
        can_manage: false,
        can_pms: false,
        can_support: false,
        same_person_ids: vec![],
    }
}

fn candidate_input() -> MarketingLeadCandidateInput {
    let mut attribution = BTreeMap::new();
    attribution.insert("campaignId".into(), "campaign-autumn".into());
    attribution.insert("source".into(), "web".into());
    MarketingLeadCandidateInput {
        form_id: "form-company".into(),
        form_version: 1,
        branch_id: "branch".into(),
        contact_name: "Native candidate".into(),
        contact_detail: "native@example.test".into(),
        consent_evidence: "Signed web consent".into(),
        attribution,
        brief: "Requested a call".into(),
    }
}

fn handoff_action() -> MarketingLeadActionInput {
    MarketingLeadActionInput {
        action: "handoff".into(),
        expected_version: 1,
        reason: "Reviewed current candidate".into(),
        event_type: None,
        channel: None,
        due_date: Some("2026-11-20".into()),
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
         ('branch','branch','branch','Branch','company','company','branch','active',1);\
         INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) VALUES \
         ('company','owner','local:owner','active','local',1),\
         ('company','reviewer','local:reviewer','active','local',1);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,scope_kind,scope_node_id,source) VALUES \
         ('assignment-owner','owner','sales_manager','[\"marketing\"]','company','branch',0,9000000000000,NULL,'branch','branch','manual'),\
         ('assignment-reviewer','reviewer','sales_manager','[\"marketing\"]','company','branch',0,9000000000000,NULL,'branch','branch','manual');\
         INSERT INTO marketing_assets(id,company_id,kind,name,configuration_json,preview_json,status,created_by,reviewed_by,version,created_at,updated_at) VALUES \
         ('form-company','company','form','Lead form','{\"consentRequired\":true}','{}','active','owner','reviewer',1,10,10);\
         INSERT INTO marketing_asset_events(id,asset_id,version,action,actor_id,reason,status,created_at) VALUES \
         ('activation-company','form-company',1,'activate','reviewer','approved','active',10);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn create_pending(pool: &DatabasePool, key: &str) -> String {
    let owner = lead_actor("owner", "assignment-owner");
    let created = PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), {
            let owner = owner.clone();
            let key = key.to_owned();
            move |c| {
                let owner = owner.clone();
                let key = key.clone();
                Box::pin(async move {
                    let mut repository = PgMarketingLead;
                    create_candidate(&owner, &candidate_input(), &key, &mut repository, c, NOW)
                        .await
                })
            }
        })
        .await
        .unwrap();
    assert_eq!(created.status, "pending");
    created.id
}

#[tokio::test]
async fn handoff_creates_crm_lead_in_same_transaction_and_replays() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let candidate_id = create_pending(&pool, "candidate-handoff").await;
        assert_eq!(candidate_id, "marketing-candidate-candidate-handoff");

        let reviewer = lead_actor("reviewer", "assignment-reviewer");
        let handed = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), {
                let reviewer = reviewer.clone();
                move |c| {
                    let reviewer = reviewer.clone();
                    Box::pin(async move {
                        let mut repository = PgMarketingLead;
                        let mut crm = CrmLeadHandoffPort {
                            actor: crm_actor(true),
                            department_id: None,
                        };
                        handoff_candidate(
                            &reviewer,
                            "marketing-candidate-candidate-handoff",
                            &handoff_action(),
                            "handoff-reviewer",
                            &mut repository,
                            &mut crm,
                            c,
                            NOW,
                        )
                        .await
                    })
                }
            })
            .await
            .unwrap();
        assert_eq!(handed.status, "handed_off");
        assert_eq!(handed.version, 2);
        assert_eq!(
            handed.crm_lead_id.as_deref(),
            Some("lead-handoff-reviewer-crm")
        );

        let lead: (String, String, String, String) = sqlx::query_as(
            "SELECT branch_id,title,owner_id,source FROM crm_leads WHERE id='lead-handoff-reviewer-crm'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(lead.0, "branch");
        assert_eq!(lead.1, "Marketing lead · Native candidate");
        assert_eq!(lead.2, "reviewer");
        assert!(lead.3.starts_with("Marketing form form-company"));

        let identities: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM crm_accounts WHERE id='account-handoff-reviewer-crm') \
             + (SELECT count(*) FROM crm_contacts WHERE id='contact-handoff-reviewer-crm') \
             + (SELECT count(*) FROM crm_case_events WHERE lead_id='lead-handoff-reviewer-crm' AND action='create')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(identities, 3);

        let candidate: (String, Option<String>) = sqlx::query_as(
            "SELECT status,crm_lead_id FROM marketing_lead_candidates WHERE id='marketing-candidate-candidate-handoff'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            candidate,
            ("handed_off".into(), Some("lead-handoff-reviewer-crm".into()))
        );

        // Replay: same key returns the stored receipt, no second lead.
        let replay = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), {
                let reviewer = reviewer.clone();
                move |c| {
                    let reviewer = reviewer.clone();
                    Box::pin(async move {
                        let mut repository = PgMarketingLead;
                        let mut crm = CrmLeadHandoffPort {
                            actor: crm_actor(true),
                            department_id: None,
                        };
                        handoff_candidate(
                            &reviewer,
                            "marketing-candidate-candidate-handoff",
                            &handoff_action(),
                            "handoff-reviewer",
                            &mut repository,
                            &mut crm,
                            c,
                            NOW,
                        )
                        .await
                    })
                }
            })
            .await
            .unwrap();
        assert_eq!(replay.crm_lead_id, handed.crm_lead_id);
        let leads: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM crm_leads WHERE id='lead-handoff-reviewer-crm'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(leads, 1);
    })
    .await;
}

#[tokio::test]
async fn handoff_crm_rejection_rolls_candidate_back_to_pending() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let candidate_id = create_pending(&pool, "candidate-denied").await;
        let reviewer = lead_actor("reviewer", "assignment-reviewer");
        let denied = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), {
                let reviewer = reviewer.clone();
                let candidate_id = candidate_id.clone();
                move |c| {
                    let reviewer = reviewer.clone();
                    let candidate_id = candidate_id.clone();
                    Box::pin(async move {
                        let mut repository = PgMarketingLead;
                        let mut crm = CrmLeadHandoffPort {
                            actor: crm_actor(false),
                            department_id: None,
                        };
                        handoff_candidate(
                            &reviewer,
                            &candidate_id,
                            &handoff_action(),
                            "handoff-denied",
                            &mut repository,
                            &mut crm,
                            c,
                            NOW,
                        )
                        .await
                    })
                }
            })
            .await
            .map_err(business)
            .unwrap_err();
        assert_eq!(denied.code, "CRM_LEAD_SALES_REQUIRED");
        let candidate: (String, Option<String>) =
            sqlx::query_as("SELECT status,crm_lead_id FROM marketing_lead_candidates WHERE id=$1")
                .bind(&candidate_id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(candidate, ("pending".into(), None));
        let leads: i64 =
            sqlx::query_scalar("SELECT count(*) FROM crm_leads WHERE id='lead-handoff-denied-crm'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(leads, 0);
    })
    .await;
}
