//! Native CRM identity-family owner effects over real migrated PostgreSQL.
//! These prove owner row writes, serializable-unit guards, CAS on the guest
//! link and persisted readback. PMS source, package authority, Workflow ledger
//! and browser journeys remain composition/A1 responsibilities.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_crm_server::public::accounts::{
    PgCrmIdentityFamily, change_guest_sharing, create_contact, link_guest, validate_contact_create,
    validate_guest_link, validate_guest_sharing,
};
use erpx_crm_server::public::leads_native::{
    LeadActor, LeadCreateInput, PgCrmLeadCommands, validate_lead_create,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;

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
        "INSERT INTO crm_accounts(id,company_id,kind,name,created_by,version,created_at,updated_at) VALUES ('family-account','company','business','Family account','owner',1,1,1);\
         INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES ('family-property','company','branch','Hotel','2026-12-01','open','{}',1,'owner',1);\
         INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES ('family-guest','family-property','guest','{}',1,1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn identity_family_persists_contact_guest_link_and_cas_sharing_in_one_unit() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;

        let contact = serde_json::json!({
            "action": "create-contact", "accountId": "family-account",
            "name": "  Front Desk  ", "detail": "  Reception contact  "
        });
        let guest = serde_json::json!({
            "action": "link-guest", "contactId": "contact-family-key", "guestId": "family-guest",
            "propertyId": "family-property", "evidence": "  Verified identity  ",
            "sharingEvidence": "  Guest consent  "
        });
        let sharing = serde_json::json!({
            "action": "guest-sharing", "linkId": "guest-link-family-key",
            "expectedVersion": 1, "state": "revoked", "evidence": "  Guest withdrew consent  "
        });

        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();

        // A non-serializable unit fails before any write.
        let mut plain = pool.raw().begin().await.unwrap();
        let mut plain_repo = PgCrmIdentityFamily::new(&mut plain);
        let denied = create_contact(
            "owner",
            "company",
            "plain-key",
            &serde_json::from_value(contact.clone()).unwrap(),
            &mut plain_repo,
            1,
        )
        .await
        .unwrap_err();
        assert!(matches!(denied, PgTransactionError::Persistence(_)));
        plain.rollback().await.unwrap();

        {
            let mut repo = PgCrmIdentityFamily::new(&mut tx);
            create_contact(
                "owner",
                "company",
                "family-key",
                &serde_json::from_value(contact).unwrap(),
                &mut repo,
                1,
            )
            .await
            .unwrap();
        }
        let (name, detail): (String, String) = sqlx::query_as(
            "SELECT name,detail FROM public.crm_contacts WHERE id='contact-family-key' AND company_id='company'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!((name.as_str(), detail.as_str()), ("Front Desk", "Reception contact"));

        {
            let mut repo = PgCrmIdentityFamily::new(&mut tx);
            link_guest(
                "owner",
                "company",
                "family-key",
                &serde_json::from_value(guest).unwrap(),
                &mut repo,
                1,
            )
            .await
            .unwrap();
        }
        let link: (String, String, String, i32) = sqlx::query_as(
            "SELECT sharing_state,sharing_evidence,sharing_by,version FROM public.crm_guest_links WHERE id='guest-link-family-key' AND company_id='company'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(link, ("granted".into(), "Guest consent".into(), "owner".into(), 1));
        let event: (String, i32, String) = sqlx::query_as(
            "SELECT state,version,evidence FROM public.crm_guest_sharing_events WHERE id='sharing-family-key'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(event, ("granted".into(), 1, "Guest consent".into()));

        {
            let mut repo = PgCrmIdentityFamily::new(&mut tx);
            change_guest_sharing(
                "owner",
                "company",
                "family-sharing-key",
                &serde_json::from_value(sharing.clone()).unwrap(),
                &mut repo,
                2,
            )
            .await
            .unwrap();
        }
        let (state, version): (String, i32) = sqlx::query_as(
            "SELECT sharing_state,version FROM public.crm_guest_links WHERE id='guest-link-family-key'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!((state.as_str(), version), ("revoked", 2));

        // A stale expected version is a conflict and writes no second event.
        let stale = {
            let mut repo = PgCrmIdentityFamily::new(&mut tx);
            change_guest_sharing(
                "owner",
                "company",
                "family-sharing-stale-key",
                &serde_json::from_value(sharing).unwrap(),
                &mut repo,
                3,
            )
            .await
            .unwrap_err()
        };
        let business = match stale {
            PgTransactionError::Business(error) => error,
            other => panic!("expected owner business conflict, got {other:?}"),
        };
        assert_eq!(business.code, "CONFLICT");
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM public.crm_guest_sharing_events WHERE link_id='guest-link-family-key'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(events, 2);

        tx.rollback().await.unwrap();
        let persisted: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM public.crm_contacts WHERE id='contact-family-key') \
             + (SELECT count(*) FROM public.crm_guest_links WHERE id='guest-link-family-key') \
             + (SELECT count(*) FROM public.crm_guest_sharing_events WHERE link_id='guest-link-family-key')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(persisted, 0);

        // Commit the same owner effects in a second unit and read them back.
        let mut committed = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *committed)
            .await
            .unwrap();
        {
            let mut repo = PgCrmIdentityFamily::new(&mut committed);
            create_contact(
                "owner",
                "company",
                "commit-key",
                &serde_json::from_value(serde_json::json!({
                    "action":"create-contact","accountId":"family-account",
                    "name":"Committed contact","detail":"Committed detail"
                }))
                .unwrap(),
                &mut repo,
                1,
            )
            .await
            .unwrap();
        }
        committed.commit().await.unwrap();
        let stored: (String, String) = sqlx::query_as(
            "SELECT name,detail FROM public.crm_contacts WHERE id='contact-commit-key' AND company_id='company'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(stored, ("Committed contact".into(), "Committed detail".into()));
    })
    .await;
}

fn lead_actor() -> LeadActor {
    LeadActor {
        user_id: "owner".into(),
        company_id: "company".into(),
        can_read: true,
        can_sales: true,
        can_manage: false,
        can_pms: true,
        can_support: false,
        same_person_ids: vec![],
    }
}

fn lead_plan(extra: serde_json::Value) -> erpx_crm_server::public::leads_native::LeadCreatePlan {
    let mut value = serde_json::json!({
        "branchId": "branch", "title": "Office installation",
        "contactName": "Synthetic contact", "contactDetail": "contact@example.test",
        "source": "referral", "brief": "Install office", "dueDate": "2026-11-20"
    });
    value
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let input: LeadCreateInput = serde_json::from_value(value).unwrap();
    validate_lead_create(&lead_actor(), &input).unwrap()
}

fn business_code(error: PgTransactionError<BusinessError>) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        other => panic!("expected owner business error, got {other:?}"),
    }
}

#[tokio::test]
async fn intake_prepares_fail_closed_and_lead_create_retains_image() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
             ('company','company','company','Company',NULL,'company',NULL,'active',1),\
             ('other-company','company','other-company','Other Company',NULL,'other-company',NULL,'active',1),\
             ('branch','branch','branch','Branch','company','company',NULL,'active',1);\
             INSERT INTO marketing_campaigns(id,company_id,code,name,created_by,created_at) VALUES ('family-campaign','company','launch','Launch','owner',1);\
             INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES ('family-reservation','family-property','reservation','{\"guestId\":\"family-guest\",\"state\":\"confirmed\"}',1,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();

        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();

        // --- identity prepares: scope success and scoped-source denial ---
        let contact_plan = validate_contact_create(&serde_json::from_value(serde_json::json!({
            "action": "create-contact", "accountId": "family-account",
            "name": "Front Desk", "detail": "Reception contact"
        }))
        .unwrap())
        .unwrap();
        {
            let mut repo = PgCrmIdentityFamily::new(&mut tx);
            repo.prepare_contact("company", "owner", Some("branch"), None, &contact_plan)
                .await
                .unwrap();
            // Another actor in a selected branch cannot see the account:
            // it was created by `owner` and no lead carries it in scope.
            let denied = repo
                .prepare_contact("company", "stranger", Some("branch"), None, &contact_plan)
                .await
                .unwrap_err();
            assert_eq!(business_code(denied), "CRM_SOURCE_NOT_FOUND");
            let missing = repo
                .prepare_contact("company", "owner", None, None, &validate_contact_create(&serde_json::from_value(serde_json::json!({
                    "action": "create-contact", "accountId": "missing-account",
                    "name": "Front Desk", "detail": "Reception contact"
                }))
                .unwrap())
                .unwrap())
                .await
                .unwrap_err();
            assert_eq!(business_code(missing), "CRM_SOURCE_NOT_FOUND");
            let switched = repo
                .prepare_contact("other-company", "owner", Some("branch"), None, &contact_plan)
                .await
                .unwrap_err();
            assert_eq!(business_code(switched), "CRM_SOURCE_NOT_FOUND");
        }
        {
            let mut repo = PgCrmIdentityFamily::new(&mut tx);
            create_contact(
                "owner",
                "company",
                "intake-contact-key",
                &serde_json::from_value(serde_json::json!({
                    "action": "create-contact", "accountId": "family-account",
                    "name": "Front Desk", "detail": "Reception contact"
                }))
                .unwrap(),
                &mut repo,
                1,
            )
            .await
            .unwrap();
        }
        let guest_plan = validate_guest_link(&serde_json::from_value(serde_json::json!({
            "action": "link-guest", "contactId": "contact-intake-contact-key",
            "guestId": "family-guest", "propertyId": "family-property",
            "evidence": "Verified identity"
        }))
        .unwrap())
        .unwrap();
        {
            let mut repo = PgCrmIdentityFamily::new(&mut tx);
            repo.prepare_guest_link("company", "owner", Some("branch"), None, &guest_plan)
                .await
                .unwrap();
            let mut missing = guest_plan.clone();
            missing.contact_id = "missing-contact".into();
            let denied = repo
                .prepare_guest_link("company", "owner", None, None, &missing)
                .await
                .unwrap_err();
            assert_eq!(business_code(denied), "CRM_SOURCE_NOT_FOUND");
            let switched = repo
                .prepare_guest_link("other-company", "owner", Some("branch"), None, &guest_plan)
                .await
                .unwrap_err();
            assert_eq!(business_code(switched), "CRM_SOURCE_NOT_FOUND");
            link_guest(
                "owner",
                "company",
                "intake-guest-key",
                &serde_json::from_value(serde_json::json!({
                    "action": "link-guest", "contactId": "contact-intake-contact-key",
                    "guestId": "family-guest", "propertyId": "family-property",
                    "evidence": "Verified identity", "sharingEvidence": "Guest consent"
                }))
                .unwrap(),
                &mut repo,
                1,
            )
            .await
            .unwrap();
        }
        let sharing_plan = validate_guest_sharing(&serde_json::from_value(serde_json::json!({
            "action": "guest-sharing", "linkId": "guest-link-intake-guest-key",
            "expectedVersion": 1, "state": "revoked", "evidence": "Guest withdrew consent"
        }))
        .unwrap())
        .unwrap();
        {
            let mut repo = PgCrmIdentityFamily::new(&mut tx);
            // Property branch is `branch`; a different selected branch fails.
            repo.prepare_guest_sharing("company", "owner", Some("branch"), None, &sharing_plan)
                .await
                .unwrap();
            let denied = repo
                .prepare_guest_sharing("company", "owner", Some("other-branch"), None, &sharing_plan)
                .await
                .unwrap_err();
            assert_eq!(business_code(denied), "CRM_SOURCE_NOT_FOUND");
            let switched = repo
                .prepare_guest_sharing("other-company", "owner", Some("branch"), None, &sharing_plan)
                .await
                .unwrap_err();
            assert_eq!(business_code(switched), "CRM_SOURCE_NOT_FOUND");
        }

        // --- lead-create prepares: selected scope and reference probes ---
        {
            let mut commands = PgCrmLeadCommands::new(&mut tx);
            commands
                .prepare_lead_create("company", Some("branch"), None, &lead_plan(serde_json::json!({"campaignId": "family-campaign"})))
                .await
                .unwrap();
            commands
                .prepare_lead_create(
                    "company",
                    Some("branch"),
                    None,
                    &lead_plan(serde_json::json!({"sourceKind": "pms", "sourceId": "family-reservation"})),
                )
                .await
                .unwrap();

            let wrong_branch = commands
                .prepare_lead_create("company", Some("other-branch"), None, &lead_plan(serde_json::json!({})))
                .await
                .unwrap_err();
            assert_eq!(business_code(wrong_branch), "CRM_SOURCE_NOT_FOUND");

            let campaign = commands
                .prepare_lead_create("company", None, None, &lead_plan(serde_json::json!({"campaignId": "missing-campaign"})))
                .await
                .unwrap_err();
            assert_eq!(business_code(campaign), "CRM_CAMPAIGN_NOT_FOUND");

            let form = commands
                .prepare_lead_create(
                    "company",
                    None,
                    None,
                    &lead_plan(serde_json::json!({"sourceKind": "form", "sourceId": "missing-candidate"})),
                )
                .await
                .unwrap_err();
            assert_eq!(business_code(form), "MARKETING_CANDIDATE_NOT_FOUND");

            let pms = commands
                .prepare_lead_create(
                    "company",
                    None,
                    None,
                    &lead_plan(serde_json::json!({"sourceKind": "pms", "sourceId": "missing-reservation"})),
                )
                .await
                .unwrap_err();
            assert_eq!(business_code(pms), "CRM_RESERVATION_NOT_FOUND");
        }

        // --- retained lead create: success, then tamper detection ---
        let plan = lead_plan(serde_json::json!({}));
        let input: LeadCreateInput = serde_json::from_value(serde_json::json!({
            "branchId": "branch", "title": "Office installation",
            "contactName": "Synthetic contact", "contactDetail": "contact@example.test",
            "source": "referral", "brief": "Install office", "dueDate": "2026-11-20"
        }))
        .unwrap();
        let retained = {
            let mut commands = PgCrmLeadCommands::new(&mut tx);
            commands
                .apply_lead_create_retained(
                    "company",
                    "lead-intake-key",
                    "intake-key",
                    "owner",
                    &plan,
                    &input,
                    "account-intake-key",
                    "contact-intake-key",
                    None,
                    5,
                )
                .await
                .unwrap()
        };
        assert_eq!(retained.facts().lead_id, "lead-intake-key");
        assert_eq!(retained.facts().account_id, "account-intake-key");
        retained.require_current(&mut tx).await.unwrap();
        sqlx::query("UPDATE public.crm_leads SET title='Tampered' WHERE id='lead-intake-key'")
            .execute(&mut *tx)
            .await
            .unwrap();
        let tampered = retained.require_current(&mut tx).await.unwrap_err();
        assert_eq!(business_code(tampered), "CRM_LEAD_CREATE_CHANGED");

        tx.rollback().await.unwrap();
        let persisted: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM public.crm_leads WHERE id='lead-intake-key') \
             + (SELECT count(*) FROM public.crm_contacts WHERE id='contact-intake-contact-key') \
             + (SELECT count(*) FROM public.crm_guest_links WHERE id='guest-link-intake-guest-key')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(persisted, 0);
    })
    .await;
}
