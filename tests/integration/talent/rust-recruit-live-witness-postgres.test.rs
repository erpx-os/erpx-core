#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, CompanyId, HoldingId, RecordId, UserId,
};
use erpx_talent_server::public::candidate::{
    CandidateRequest, PgTalentCandidates, TalentActor, create_candidate,
};
use erpx_talent_server::public::offer::{OfferRequest, PgTalentOffers, create_offer};
use erpx_talent_server::public::talent_application::{
    ApplicationAction, ApplicationChange, ApplicationRequest, PgTalentApplications, ProposalAction,
    ProposalChange, ProposalRequest, Recommendation, change_application, change_proposal,
    create_application, create_proposal,
};
use serde_json::Value;
use sqlx::Row;

const NOW: i64 = 1_800_000_000_000;
const TODAY: &str = "2026-11-11";

fn actor(
    user: &str,
    assignment: &str,
    role: &str,
    branch: Option<&str>,
    permissions: &[&str],
) -> TalentActor {
    TalentActor {
        user_id: UserId::new(user).unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: None,
        assignment_id: AssignmentId::new(assignment).unwrap(),
        role: Some(role.into()),
        authority_revision: Some(1),
        assignment_version: Some(1),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        expires_at: NOW + 600_000,
    }
}

fn recruiter() -> TalentActor {
    actor(
        "recruiter",
        "assignment-recruiter",
        "people_manager",
        Some("branch"),
        &["records.read", "records.write", "records.review"],
    )
}

fn reviewer() -> TalentActor {
    actor(
        "reviewer",
        "assignment-reviewer",
        "people_manager",
        Some("branch"),
        &["records.read", "records.write", "records.review"],
    )
}

fn expired_recruiter() -> TalentActor {
    let mut value = recruiter();
    value.expires_at = NOW - 1;
    value
}

fn key(value: &str) -> CommandKey {
    CommandKey::new(value).unwrap()
}

fn business<T>(error: PgTransactionError<BusinessError>) -> T {
    match error {
        PgTransactionError::Business(error) => panic!("unexpected business failure: {error:?}"),
        other => panic!("unexpected persistence failure: {other:?}"),
    }
}

fn as_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected a business failure, got {other:?}"),
    }
}

async fn setup(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) VALUES \
         ('company','recruiter','local:recruiter','active','local',1),\
         ('company','reviewer','local:reviewer','active','local',1);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,scope_kind,scope_node_id,source) VALUES \
         ('assignment-recruiter','recruiter','people_manager','[]','company','branch',0,9000000000000,NULL,'branch','branch','manual'),\
         ('assignment-reviewer','reviewer','people_manager','[]','company','branch',0,9000000000000,NULL,'branch','branch','manual');\
         INSERT INTO talent_requisitions(id,company_id,branch_id,department_id,job_title,openings,target_start_date,description,status,created_by,reviewed_by,version,created_at,updated_at) VALUES \
         ('talent-req-1','company','branch',NULL,'Service specialist',1,'2026-11-01','Serve customer cases.','open','creator','reviewer',2,1,1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) \
         VALUES('recrlive-fx-thb-1','company','THB','2026-11-01',36.5,'fixture',1000,'recrlive witness rate')",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn candidate_request(email: &str) -> CandidateRequest {
    CandidateRequest {
        legal_name: "  Anong Candidate  ".into(),
        email: email.into(),
        phone: Some("0812345678".into()),
        consent_evidence: " Signed recruitment consent form ".into(),
        retention_until: "2027-01-01".into(),
    }
}

async fn candidate_create(
    pool: &DatabasePool,
    actor: TalentActor,
    key_value: &str,
    email: &str,
) -> Result<Value, BusinessError> {
    let key_value = key_value.to_owned();
    let email = email.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let key_value = key_value.clone();
            let email = email.clone();
            let actor = actor.clone();
            Box::pin(async move {
                let mut repository = PgTalentCandidates::new(connection);
                create_candidate(
                    &mut repository,
                    &actor,
                    &key(&key_value),
                    &candidate_request(&email),
                    TODAY,
                    NOW,
                )
                .await
            })
        })
        .await
        .map_err(as_business)
}

async fn application_create(
    pool: &DatabasePool,
    key_value: &str,
    candidate: &str,
) -> Result<Value, BusinessError> {
    let key_value = key_value.to_owned();
    let candidate = candidate.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let key_value = key_value.clone();
            let candidate = candidate.clone();
            Box::pin(async move {
                let mut repository = PgTalentApplications::new(connection);
                create_application(
                    &mut repository,
                    &recruiter(),
                    &key(&key_value),
                    &ApplicationRequest {
                        requisition_id: "talent-req-1".into(),
                        requisition_version: 2,
                        candidate_id: candidate,
                        owner_id: "recruiter".into(),
                    },
                    TODAY,
                    NOW,
                )
                .await
            })
        })
        .await
        .map_err(as_business)
}

async fn counts(pool: &DatabasePool) -> (i64, i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM talent_candidates),\
         (SELECT count(*) FROM talent_applications),\
         (SELECT count(*) FROM talent_offers),\
         (SELECT count(*) FROM command_receipts),\
         (SELECT count(*) FROM money_transaction_snapshots)",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn recruit_live_witness_replay_offer_rates_and_denial() {
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        assert_eq!(counts(&pool).await, (0, 0, 0, 0, 0));

        let created = candidate_create(
            &pool,
            recruiter(),
            "recrlive-candidate-0001",
            " Anong@Example.TEST ",
        )
        .await
        .unwrap();
        let candidate_id = created["id"].as_str().unwrap().to_owned();
        assert_eq!(created["status"], "active");
        assert_eq!(counts(&pool).await, (1, 0, 0, 1, 0));
        let replayed = candidate_create(
            &pool,
            recruiter(),
            "recrlive-candidate-0001",
            " Anong@Example.TEST ",
        )
        .await
        .unwrap();
        assert_eq!(replayed, created);
        assert_eq!(counts(&pool).await, (1, 0, 0, 1, 0));
        println!("RECLIVE_CANDIDATE_REPLAY_OK id={candidate_id}");

        let tampered = candidate_create(
            &pool,
            recruiter(),
            "recrlive-candidate-0001",
            "other@example.test",
        )
        .await
        .unwrap_err();
        assert_eq!(tampered.code, "TALENT_CANDIDATE_IDEMPOTENCY_CONFLICT");
        assert_eq!(counts(&pool).await, (1, 0, 0, 1, 0));
        println!("RECLIVE_CANDIDATE_TAMPER_DENIED_OK");

        let row = sqlx::query(
            "SELECT legal_name,email,phone,consent_evidence,retention_until,status,version \
             FROM talent_candidates WHERE id=$1",
        )
        .bind(&candidate_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.get::<String, _>("legal_name"), "Anong Candidate");
        assert_eq!(row.get::<String, _>("email"), "anong@example.test");
        assert_eq!(row.get::<String, _>("status"), "active");
        assert_eq!(row.get::<i64, _>("version"), 1);
        println!("RECLIVE_CANDIDATE_REREAD_OK");

        let application = application_create(&pool, "recrlive-application-0001", &candidate_id)
            .await
            .unwrap();
        let application_id = application["id"].as_str().unwrap().to_owned();
        assert_eq!(counts(&pool).await, (1, 1, 0, 2, 0));
        let application_replay =
            application_create(&pool, "recrlive-application-0001", &candidate_id)
                .await
                .unwrap();
        assert_eq!(application_replay, application);
        assert_eq!(counts(&pool).await, (1, 1, 0, 2, 0));
        println!("RECLIVE_APPLICATION_REPLAY_OK id={application_id}");

        PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), {
                let application = application_id.clone();
                move |connection| {
                    let application = application.clone();
                    Box::pin(async move {
                        let mut repository = PgTalentApplications::new(connection);
                        let interview = change_application(
                            &mut repository,
                            &recruiter(),
                            &key("recrlive-application-interview-0001"),
                            &application,
                            &ApplicationChange {
                                action: ApplicationAction::Interview,
                                expected_version: 1,
                                reason: "Schedule the interview".into(),
                                owner_id: None,
                                interview_starts_at: Some(NOW + 3_600_000),
                                interview_ends_at: Some(NOW + 7_200_000),
                            },
                            TODAY,
                            NOW,
                        )
                        .await?;
                        assert_eq!(interview["status"], "interview");
                        let proposal = create_proposal(
                            &mut repository,
                            &recruiter(),
                            &key("recrlive-proposal-create-0001"),
                            &ProposalRequest {
                                application_id: application.clone(),
                                application_version: 2,
                                recommendation: Recommendation::Hire,
                                score_bps: 8_750,
                                evidence: "Strong interview evidence and verified references."
                                    .into(),
                            },
                            TODAY,
                            NOW,
                        )
                        .await?;
                        let proposal_id = proposal["id"].as_str().unwrap().to_owned();
                        let accepted = change_proposal(
                            &mut repository,
                            &reviewer(),
                            &key("recrlive-proposal-accept-0001"),
                            &proposal_id,
                            &ProposalChange {
                                action: ProposalAction::AcceptProposal,
                                expected_version: 1,
                                reason: "Independent proposal review".into(),
                            },
                            TODAY,
                            NOW,
                        )
                        .await?;
                        assert_eq!(accepted["status"], "accepted");
                        let selected = change_application(
                            &mut repository,
                            &recruiter(),
                            &key("recrlive-application-select-0001"),
                            &application,
                            &ApplicationChange {
                                action: ApplicationAction::Select,
                                expected_version: 2,
                                reason: "Selection approved by the panel".into(),
                                owner_id: None,
                                interview_starts_at: None,
                                interview_ends_at: None,
                            },
                            TODAY,
                            NOW,
                        )
                        .await?;
                        assert_eq!(selected["status"], "selected");
                        Ok(())
                    })
                }
            })
            .await
            .unwrap_or_else(business);
        assert_eq!(counts(&pool).await, (1, 1, 0, 6, 0));
        println!("RECLIVE_APPLICATION_SELECTED_OK");

        let offer_request = OfferRequest {
            application_id: application_id.clone(),
            application_version: 3,
            currency: "thb".into(),
            base_amount: "45000.50".into(),
            start_date: "2026-12-01".into(),
            expires_on: "2026-12-15".into(),
            terms: "Twelve-month contract with standard benefits.".into(),
        };
        let offer = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), {
                let offer_request = offer_request.clone();
                move |connection| {
                    let offer_request = offer_request.clone();
                    Box::pin(async move {
                        let mut repository = PgTalentOffers::new(connection);
                        create_offer(
                            &mut repository,
                            &recruiter(),
                            &key("recrlive-offer-0001"),
                            &offer_request,
                            TODAY,
                            NOW,
                        )
                        .await
                    })
                }
            })
            .await
            .unwrap_or_else(business);
        let offer_id = offer["id"].as_str().unwrap().to_owned();
        assert_eq!(offer["status"], "draft");
        assert_eq!(counts(&pool).await, (1, 1, 1, 7, 1));
        println!("RECLIVE_OFFER_CREATED_OK id={offer_id}");

        let offer_row = sqlx::query(
            "SELECT currency,base_amount_minor,status,version FROM talent_offers WHERE id=$1",
        )
        .bind(&offer_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(offer_row.get::<String, _>("currency"), "THB");
        assert_eq!(offer_row.get::<i64, _>("base_amount_minor"), 4_500_050);
        assert_eq!(offer_row.get::<String, _>("status"), "draft");
        assert_eq!(offer_row.get::<i64, _>("version"), 1);

        let snapshot = sqlx::query(
            "SELECT currency,currency_scale,amount_units::text amount_units,\
             usd_units::text usd_units,fx_rate_id,used_latest_fallback,\
             transaction_date::text transaction_date \
             FROM money_transaction_snapshots \
             WHERE company_id='company' AND source_type='talent_offer' \
             AND source_id=$1 AND amount_kind='monthly_compensation'",
        )
        .bind(&offer_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(snapshot.get::<String, _>("currency"), "THB");
        assert_eq!(snapshot.get::<i16, _>("currency_scale"), 2);
        assert_eq!(snapshot.get::<String, _>("amount_units"), "4500050");
        assert_eq!(snapshot.get::<String, _>("usd_units"), "123289");
        assert_eq!(
            snapshot.get::<Option<String>, _>("fx_rate_id"),
            Some("recrlive-fx-thb-1".into())
        );
        assert!(!snapshot.get::<bool, _>("used_latest_fallback"));
        assert_eq!(snapshot.get::<String, _>("transaction_date"), "2026-12-01");
        println!("RECLIVE_OFFER_SNAPSHOT_REREAD_OK");

        let offer_replay = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), {
                let offer_request = offer_request.clone();
                move |connection| {
                    let offer_request = offer_request.clone();
                    Box::pin(async move {
                        let mut repository = PgTalentOffers::new(connection);
                        create_offer(
                            &mut repository,
                            &recruiter(),
                            &key("recrlive-offer-0001"),
                            &offer_request,
                            TODAY,
                            NOW,
                        )
                        .await
                    })
                }
            })
            .await
            .unwrap_or_else(business);
        assert_eq!(offer_replay, offer);
        assert_eq!(counts(&pool).await, (1, 1, 1, 7, 1));
        println!("RECLIVE_OFFER_REPLAY_OK");

        let before = counts(&pool).await;
        let denied = candidate_create(
            &pool,
            expired_recruiter(),
            "recrlive-denied-0001",
            "denied@example.test",
        )
        .await
        .unwrap_err();
        assert_eq!(denied.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(counts(&pool).await, before);
        println!("RECLIVE_EXPIRED_DENIED_OK code={}", denied.code);
    })
    .await;
}
