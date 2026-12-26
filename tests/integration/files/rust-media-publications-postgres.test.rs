//! Seeded PostgreSQL proof for the native media-publication publish probe
//! (`DispatcherPublicationManagePort` over `StaffAttachmentDispatcherPorts`
//! with `PublicationActorEnrichment`) and the `PgPublicationStore` create
//! transaction (SR_022–SR_025), following design N198.
//!
//! Harness copies `rust-attachment-read-postgres.test.rs`: leased
//! `erpx_dev_rust_*` databases via `tests/support/rust-postgres.rs`, full
//! HoldingWrite migration, then static seeds. Only disposable local test
//! databases are used; no staging database is touched.
use erpx_files_server::public::attachment_dispatcher::authorize_attachment_target;
use erpx_files_server::public::native_media_publications::{
    CreatePublicationInput, CreateRequest, PgPublicationStore, PublicationActor,
    PublicationEnvironment, PublicationFileStore, PublicationFuture, PublicationManagePort,
    PublicationObject, PublicationStore, create_publication, stable_id,
};
use erpx_files_server::public::quality_hold_policy::QualityHoldOperation;
use erpx_platform_composition::attachment_dispatcher_ports::{
    PublicationActorEnrichment, StaffAttachmentDispatcherPorts,
};
use erpx_platform_composition::media_publication_manage::{
    DispatcherPublicationManagePort, PublicationDispatchActorPort, permission_ids,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{FailureKind, HoldingId};
use std::sync::{Arc, Mutex};

#[path = "../../support/rust-postgres.rs"]
mod fixture;

const NOW: i64 = 1_800_000_000_000;
/// sha256(b"fake-jpeg-bytes") lowercase hex; pinned so the create path's
/// derivative checksum is asserted against an independent value.
const FAKE_JPEG_SHA256: &str = "fed533bb1fe1ea061640939cc1a8254568d3e272402fc6ad081bf20bed8e9fe9";

async fn migrate(pool: &DatabasePool) {
    // Composition manifest sits at platform/composition (depth 2), unlike
    // the files-crate attachment-read precedent at modules/files/server
    // (depth 3), so the migration root is ../../ from here.
    let migrations = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres"),
        MigrationTrack::HoldingWrite,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

fn env(pairs: &[(&str, &str)]) -> PublicationEnvironment {
    let pairs: Vec<(String, String)> = pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    Arc::new(move |name: &str| {
        pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
    })
}

fn live() -> PublicationEnvironment {
    env(&[("ERPX_ATTACHMENTS_V2", "true")])
}

fn rollback_env() -> PublicationEnvironment {
    env(&[("ERPX_ATTACHMENTS_READ_ONLY", "true")])
}

fn publisher() -> PublicationActor {
    PublicationActor {
        company_id: "company".into(),
        user_id: "publisher".into(),
        holding_id: "holding-1".into(),
        assignment_id: "publisher-assignment".into(),
        branch_slug: None,
        department_slug: None,
        modules: vec!["marketing".into(), "ecommerce".into()],
    }
}

fn pos_only() -> PublicationActor {
    PublicationActor {
        user_id: "pos-user".into(),
        assignment_id: "pos-assignment".into(),
        ..publisher()
    }
}

fn denied() -> PublicationActor {
    PublicationActor {
        user_id: "denied-user".into(),
        assignment_id: "denied-assignment".into(),
        ..publisher()
    }
}

fn manage(
    pool: DatabasePool,
    environment: PublicationEnvironment,
) -> DispatcherPublicationManagePort<PublicationActorEnrichment, StaffAttachmentDispatcherPorts> {
    DispatcherPublicationManagePort::new(
        pool,
        "holding-1".into(),
        PublicationActorEnrichment::new(HoldingId::new("holding-1".to_owned()).unwrap()),
        StaffAttachmentDispatcherPorts::new(),
        permission_ids().clone(),
        environment,
    )
}

/// Identity, organization and family-owner seeds (N198 §Seed). Every family
/// row carries the exact `version` the dispatcher scope must return.
async fn seed_identity_and_families(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES \
         ('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active'), \
         ('branch','branch','north','North','company','company','branch','active'), \
         ('department','department','service','Service','branch','company','branch','active'); \
         \
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','media_publisher','Synthetic publisher',false,1,'active'), \
         ('*','media_pos_only','Synthetic POS only',false,1,'active'), \
         ('*','media_denied','Synthetic denied',false,1,'active'); \
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','media_publisher',1,'[\"manage_erpx.access\",\"organization.manage\",\"commerce.purchase\",\"commerce.sales\",\"records.write\",\"pms.configure\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0), \
         ('*','media_pos_only',1,'[\"pos.configure\"]','[]','[\"holding\"]','fixture',0), \
         ('*','media_denied',1,'[]','[]','[\"holding\"]','fixture',0); \
         \
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy) VALUES \
         ('company','publisher','local:publisher','publisher-person','active','local'), \
         ('company','pos-user','local:pos-user','pos-person','active','local'), \
         ('company','denied-user','local:denied-user','denied-person','active','local'); \
         INSERT INTO hr_people(id,user_id,company_id,legal_name,email,country_code,status,version,created_by,created_at,updated_at) VALUES \
         ('publisher-person','publisher','company','Publisher','publisher@example.test','TH','active',1,'fixture',0,0); \
         \
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind,scope_node_id) VALUES \
         ('publisher-assignment','publisher','media_publisher','[\"marketing\",\"ecommerce\"]','company',0,9007199254740991,3,'holding',NULL), \
         ('pos-assignment','pos-user','media_pos_only','[]','company',0,9007199254740991,1,'holding',NULL), \
         ('denied-assignment','denied-user','media_denied','[]','company',0,9007199254740991,1,'holding',NULL); \
         \
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) VALUES \
         ('product-1','company','SKU-1','Widget','each',100,0,'active',5); \
         INSERT INTO marketing_campaigns(id,company_id,code,name,created_by,created_at,version) VALUES \
         ('campaign-1','company','CAMP-1','Launch','publisher',1000,7); \
         INSERT INTO marketing_assets(id,company_id,kind,name,configuration_json,preview_json,status,created_by,reviewed_by,version,created_at,updated_at) VALUES \
         ('asset-1','company','content','Spring creative','{}','{}','draft','publisher',NULL,9,1000,1000), \
         ('asset-form-1','company','form','Intake form','{}','{}','draft','publisher',NULL,2,1000,1000); \
         INSERT INTO ecommerce_channels(id,company_id,name,channel_type,configuration_json,status,created_by,reviewed_by,version,created_at,updated_at) VALUES \
         ('channel-1','company','Web shop','web','{}','active','publisher',NULL,1,1000,1000); \
         INSERT INTO ecommerce_listings(id,channel_id,product_id,title,currency,price_minor,status,created_by,reviewed_by,version,created_at,updated_at) VALUES \
         ('listing-1','channel-1','product-1','Widget listing','THB',100,'published','publisher',NULL,11,1000,1000); \
         INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES \
         ('property-1','company','branch','Grand Hotel','2026-10-05','open','{}',3,'publisher',100); \
         INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES \
         ('room-1','property-1','room_type','{}',4,100), \
         ('guest-1','property-1','guest','{}',2,100);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

/// Publishable source chain `holding_brand/primary/publication` plus two
/// list fixtures and one foreign-company control (N198 §Seed media chain).
/// `repeat('a',64)` / `repeat('b',64)` are the bound checksum values.
async fn seed_media_chain(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,revision,status,created_by,expires_at,created_at,updated_at,company_id) VALUES \
         ('upload-media-1','holding_brand','holding-1','primary','mark.webp','image/webp',24,24,repeat('a',64),'staging/media-1',1,'uploaded','publisher',11000,1000,1000,'company'); \
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at,preview_object_key,preview_media_type,preview_checksum_sha256,preview_bytes) VALUES \
         ('source-media-1','upload-media-1','holding_brand','holding-1','primary','origin/media-1',1,'mark.webp','image/webp',24,repeat('a',64),'publisher',1000,'company','image/webp','available',1000,1000,'preview/media-1','image/webp',repeat('a',64),24); \
         INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,bound_at,bound_command_id,created_by,created_at,updated_at) VALUES \
         ('set-media-1','company','branch','holding_brand','holding-1','publication','primary',1,1,'public','{}',1,10,'bound',1005,'bind-media-1','publisher',1000,1000); \
         INSERT INTO attachment_links(id,set_id,attachment_id,state,binding_type,binding_id,bound_at,created_by,created_at,expires_at) VALUES \
         ('link-media-1','set-media-1','source-media-1','bound','publication','holding-1',1005,'publisher',1000,11000); \
         INSERT INTO attachment_publications(id,company_id,source_link_id,target_type,target_id,derivative_object_key,derivative_media_type,derivative_checksum_sha256,derivative_bytes,alt_text,ordinal,revision,state,created_by,created_at,approved_by,approved_at) VALUES \
         ('pub-draft-1','company','link-media-1','holding_brand','holding-1','holding-1/published/pub-draft-1/r1','image/webp',repeat('b',64),8,'Draft mark',0,1,'draft','publisher',1000,NULL,NULL), \
         ('pub-approved-1','company','link-media-1','holding_brand','holding-1','holding-1/published/pub-approved-1/r2','image/webp',repeat('b',64),8,'Approved mark',0,2,'approved','publisher',1000,'approver',2000); \
         INSERT INTO attachment_publications(id,company_id,source_link_id,target_type,target_id,derivative_object_key,derivative_media_type,derivative_checksum_sha256,derivative_bytes,alt_text,ordinal,revision,state,created_by,created_at) VALUES \
         ('pub-foreign-1','other','link-media-1','holding_brand','holding-1','holding-1/published/pub-foreign-1/r1','image/webp',repeat('b',64),8,'Foreign mark',0,1,'draft','publisher',1000);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_all(pool: &DatabasePool) {
    seed_identity_and_families(pool).await;
    seed_media_chain(pool).await;
}

#[derive(Default)]
struct FakeFiles {
    puts: Arc<Mutex<Vec<String>>>,
}

impl PublicationFileStore for FakeFiles {
    fn get(&self, key: &str) -> PublicationFuture<'_, Option<PublicationObject>> {
        let key = key.to_owned();
        Box::pin(async move {
            Ok((key == "preview/media-1").then(|| PublicationObject {
                bytes: b"fake-jpeg-bytes".to_vec(),
                media_type: "image/jpeg".into(),
                // N501 (c460a8654d) added the quoted manifest ETag field;
                // mirror the real store: quoted sha256 of the bytes.
                etag: format!("\"{}\"", FAKE_JPEG_SHA256),
            }))
        })
    }

    fn put_once(
        &self,
        key: &str,
        _bytes: &[u8],
        _media_type: &str,
        _checksum: &str,
    ) -> PublicationFuture<'_, ()> {
        self.puts.lock().unwrap().push(key.to_owned());
        Box::pin(async { Ok(()) })
    }
}

/// T1 (L1): enrichment resolves the seeded identity; a missing or expired
/// assignment refuses as 404 `ATTACHMENT_TARGET_NOT_FOUND`, never as an
/// empty grant. Enrichment locks identity tables, so it runs in a tx.
#[tokio::test]
async fn enrichment_resolves_seeded_identity_and_refuses_missing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_all(&pool).await;

        let mut tx = pool.raw().begin().await.unwrap();
        let enrichment =
            PublicationActorEnrichment::new(HoldingId::new("holding-1".to_owned()).unwrap());
        let actor = enrichment
            .dispatch_actor(&mut tx, &publisher(), NOW)
            .await
            .unwrap();
        assert_eq!(actor.role, "media_publisher");
        assert_eq!(actor.person_user_ids, ["publisher"]);
        assert_eq!(actor.scope_kind, "holding");
        assert_eq!(actor.assignment_scope, "holding");
        assert_eq!(actor.branch_id, None);
        assert_eq!(actor.department_id, None);
        assert_eq!(actor.email, "");
        assert_eq!(actor.modules, ["marketing", "ecommerce"]);
        let mut permissions = actor.permissions.clone();
        permissions.sort();
        assert_eq!(
            permissions,
            [
                "commerce.purchase",
                "commerce.sales",
                "manage_erpx.access",
                "organization.manage",
                "pms.configure",
                "records.write",
            ]
        );
        tx.rollback().await.unwrap();

        for (ghost, now) in [
            (
                PublicationActor {
                    assignment_id: "ghost".into(),
                    ..publisher()
                },
                NOW,
            ),
            (publisher(), 9_007_199_254_740_992),
        ] {
            let mut tx = pool.raw().begin().await.unwrap();
            let enrichment =
                PublicationActorEnrichment::new(HoldingId::new("holding-1".to_owned()).unwrap());
            let err = enrichment
                .dispatch_actor(&mut tx, &ghost, now)
                .await
                .unwrap_err();
            assert!(
                matches!(err, PgTransactionError::Business(ref e)
                    if e.code == "ATTACHMENT_TARGET_NOT_FOUND"
                        && e.kind == FailureKind::NotFound),
                "{err:?}"
            );
            tx.rollback().await.unwrap();
        }

        let mut tx = pool.raw().begin().await.unwrap();
        let foreign = PublicationActor {
            holding_id: "holding-2".into(),
            ..publisher()
        };
        let err = enrichment
            .dispatch_actor(&mut tx, &foreign, NOW)
            .await
            .unwrap_err();
        assert!(
            matches!(err, PgTransactionError::Business(ref e)
                if e.code == "MEDIA_PUBLICATION_ACTOR_ENRICHMENT_UNAVAILABLE"
                    && e.kind == FailureKind::Unavailable),
            "{err:?}"
        );
        tx.rollback().await.unwrap();
    })
    .await;
}

/// The nine publish targets from N198's matrix, with purpose and seed id.
const PUBLISH_MATRIX: [(&str, &str, &str); 9] = [
    ("holding_brand", "primary", "holding-1"),
    ("branch_brand", "primary", "branch"),
    ("company_storefront_brand", "logo", "company"),
    ("product", "product_image", "product-1"),
    ("marketing_campaign", "creative", "campaign-1"),
    ("marketing_asset", "creative", "asset-1"),
    ("ecommerce_listing", "listing_media", "listing-1"),
    ("pms_property", "booking_media", "property-1"),
    ("pms_room_type", "booking_media", "room-1"),
];

/// T2 (L2): the publish probe allows all nine targets for the seeded
/// publisher. Any `PORTAL_ATTACHMENT_FACTS_UNAVAILABLE` here is the
/// failure this suite exists to prove absent.
#[tokio::test]
async fn manage_probe_allows_all_nine_publish_targets() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_all(&pool).await;
        let port = manage(pool, live());
        for (target_type, _purpose, target_id) in PUBLISH_MATRIX {
            assert!(
                port.can_manage(&publisher(), target_type, target_id, NOW)
                    .await
                    .unwrap(),
                "{target_type}"
            );
        }
    })
    .await;
}

/// T3 (L2 direct): dispatcher scopes carry the exact seeded owner versions,
/// plus missing-owner and wrong-kind controls.
#[tokio::test]
async fn dispatcher_scopes_carry_exact_owner_versions() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_all(&pool).await;
        let mut tx = pool.raw().begin().await.unwrap();
        let enrichment =
            PublicationActorEnrichment::new(HoldingId::new("holding-1".to_owned()).unwrap());
        let actor = enrichment
            .dispatch_actor(&mut tx, &publisher(), NOW)
            .await
            .unwrap();
        let ports = StaffAttachmentDispatcherPorts::new();
        let catalogue: Vec<&str> = permission_ids().iter().map(String::as_str).collect();
        let publisher = publisher();
        // (target, id, branch_id, version)
        let expected: [(&str, &str, Option<&str>, i64); 9] = [
            ("holding_brand", "holding-1", None, 1),
            ("branch_brand", "branch", Some("branch"), 1),
            ("company_storefront_brand", "company", None, 1),
            ("product", "product-1", None, 5),
            ("marketing_campaign", "campaign-1", None, 7),
            ("marketing_asset", "asset-1", None, 9),
            ("ecommerce_listing", "listing-1", None, 11),
            ("pms_property", "property-1", Some("branch"), 3),
            ("pms_room_type", "room-1", Some("branch"), 4),
        ];
        for (index, (target_type, target_id, branch_id, version)) in expected.iter().enumerate() {
            let purpose = PUBLISH_MATRIX[index].1;
            let scope = authorize_attachment_target(
                &mut tx,
                &ports,
                &actor,
                target_type,
                purpose,
                target_id,
                QualityHoldOperation::Publish,
                NOW,
                &catalogue,
                &publisher.modules,
            )
            .await
            .unwrap();
            assert_eq!(scope.company_id, "company", "{target_type}");
            assert_eq!(scope.branch_id.as_deref(), *branch_id, "{target_type}");
            assert_eq!(scope.department_id, None, "{target_type}");
            assert_eq!(scope.version, *version, "{target_type}");
            assert!(scope.editable, "{target_type}");
        }

        let missing = authorize_attachment_target(
            &mut tx,
            &ports,
            &actor,
            "product",
            "product_image",
            "missing",
            QualityHoldOperation::Publish,
            NOW,
            &catalogue,
            &publisher.modules,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(missing, PgTransactionError::Business(ref e)
                if e.code == "ATTACHMENT_TARGET_NOT_FOUND" && e.kind == FailureKind::NotFound),
            "{missing:?}"
        );

        let wrong_kind = authorize_attachment_target(
            &mut tx,
            &ports,
            &actor,
            "pms_room_type",
            "booking_media",
            "guest-1",
            QualityHoldOperation::Publish,
            NOW,
            &catalogue,
            &publisher.modules,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(wrong_kind, PgTransactionError::Business(ref e)
                if e.code == "ATTACHMENT_TARGET_NOT_FOUND"
                    && e.kind == FailureKind::NotFound
                    && e.message == "The selected hotel record does not match this file owner type."),
            "{wrong_kind:?}"
        );

        let form_asset = authorize_attachment_target(
            &mut tx,
            &ports,
            &actor,
            "marketing_asset",
            "creative",
            "asset-form-1",
            QualityHoldOperation::Publish,
            NOW,
            &catalogue,
            &publisher.modules,
        )
        .await
        .unwrap_err();
        assert!(
            matches!(form_asset, PgTransactionError::Business(ref e)
                if e.code == "ATTACHMENT_PURPOSE_OWNER" && e.kind == FailureKind::InvalidInput),
            "{form_asset:?}"
        );
        tx.rollback().await.unwrap();
    })
    .await;
}

/// T4 (L2): probe denials map to `false`; unsupported targets and missing
/// assignments propagate as errors, per the `map_result` contract.
#[tokio::test]
async fn manage_probe_denials_map_to_false_and_errors_propagate() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_all(&pool).await;
        let port = manage(pool.clone(), live());

        // Denied actor (no permissions): brand Forbidden downgrades to false.
        assert!(
            !port
                .can_manage(&denied(), "holding_brand", "holding-1", NOW)
                .await
                .unwrap()
        );

        // Foreign holding short-circuits before any probe, even with a bogus
        // assignment id that enrichment would refuse.
        let foreign = PublicationActor {
            holding_id: "holding-2".into(),
            assignment_id: "ghost".into(),
            ..publisher()
        };
        assert!(
            !port
                .can_manage(&foreign, "holding_brand", "holding-1", NOW)
                .await
                .unwrap()
        );

        // Read-only posture refuses every probe.
        let read_only_port = manage(pool.clone(), rollback_env());
        assert!(
            !read_only_port
                .can_manage(&publisher(), "holding_brand", "holding-1", NOW)
                .await
                .unwrap()
        );

        // Unregistered target refuses before any database call.
        let unsupported = port
            .can_manage(&publisher(), "leave_request", "leave-1", NOW)
            .await
            .unwrap_err();
        assert_eq!(unsupported.kind, FailureKind::InvalidInput);
        assert_eq!(unsupported.code, "PUBLICATION_TARGET_UNSUPPORTED");

        // Publisher with an unknown assignment propagates the 404.
        let ghost = PublicationActor {
            assignment_id: "ghost".into(),
            ..publisher()
        };
        let missing = port
            .can_manage(&ghost, "holding_brand", "holding-1", NOW)
            .await
            .unwrap_err();
        assert_eq!(missing.kind, FailureKind::NotFound);
        assert_eq!(missing.code, "ATTACHMENT_TARGET_NOT_FOUND");
    })
    .await;
}

/// T5 (L2, updated at HEAD 8987973049): the POS product port is real
/// since 82b7450baf (`StaffPosProductFacts`, N273), so the old stub pin
/// (`PORTAL_ATTACHMENT_FACTS_UNAVAILABLE`) is stale. A POS-only actor
/// (has `pos.configure`, lacks `commerce.purchase`) enters the POS
/// fallback branch (`pos_product_image_applies`); its registered read
/// joins `pos_catalog`, which these seeds deliberately do not populate,
/// so the branch denies `404 ATTACHMENT_TARGET_NOT_FOUND`. That
/// NotFound propagates through the probe (only Forbidden downgrades
/// to `false`). Seeding a `pos_catalog` row flips this to `Ok(true)`.
#[tokio::test]
async fn pos_only_actor_pins_pos_scope_denial() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_all(&pool).await;
        let port = manage(pool, live());

        let error = port
            .can_manage(&pos_only(), "product", "product-1", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");

        assert!(
            port.can_manage(&publisher(), "product", "product-1", NOW)
                .await
                .unwrap()
        );
    })
    .await;
}

/// T6 (L3): store list scope — approved-only without manage, all states with
/// manage, foreign company invisible to `company` lists; list items never
/// serialize `company_id` or `derivative_object_key`.
#[tokio::test]
async fn publication_store_lists_scope_and_projection() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_all(&pool).await;
        let store = PgPublicationStore::new(pool);

        let approved = store
            .list("company", "holding_brand", "holding-1", false)
            .await
            .unwrap();
        assert_eq!(approved.order_version, 1);
        assert_eq!(
            approved
                .items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["pub-approved-1"]
        );
        let text = serde_json::to_string(&approved).unwrap();
        assert!(!text.contains("company_id"), "{text}");
        assert!(!text.contains("derivative_object_key"), "{text}");

        let all = store
            .list("company", "holding_brand", "holding-1", true)
            .await
            .unwrap();
        assert_eq!(
            all.items
                .iter()
                .map(|item| item.id.as_str())
                .collect::<Vec<_>>(),
            ["pub-draft-1", "pub-approved-1"]
        );

        // The foreign-company row hangs off a link whose set belongs to
        // `company`, so the list EXISTS guard (set.company = pub.company)
        // hides it even when listing company `other` directly.
        let foreign = store
            .list("other", "holding_brand", "holding-1", true)
            .await
            .unwrap();
        assert!(foreign.items.is_empty());
    })
    .await;
}

/// T7 (L3): create writes SR_022–SR_025 at revision max+1, replays
/// idempotently without a second object write, and refuses key reuse with a
/// different payload.
#[tokio::test]
async fn publication_create_writes_sr022_025_and_replays_idempotently() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_all(&pool).await;
        let store = PgPublicationStore::new(pool.clone());
        let files = Arc::new(FakeFiles::default());
        let files_dyn: Arc<dyn PublicationFileStore> = files.clone();
        let request = CreateRequest {
            company: "company".into(),
            user: "publisher".into(),
            holding_id: "holding-1".into(),
            input: CreatePublicationInput {
                source_link_id: "link-media-1".into(),
                target_type: "holding_brand".into(),
                target_id: "holding-1".into(),
                alt_text: "Acme mark".into(),
                ordinal: 0,
            },
            key: "key-00000001".into(),
            now: NOW,
        };

        let row = create_publication(&store, files_dyn.clone(), request.clone())
            .await
            .unwrap();
        let id = stable_id("company", "publisher", "key-00000001");
        assert_eq!(row.id, id);
        assert_eq!(row.revision, 3);
        assert_eq!(row.state, "draft");
        assert_eq!(
            row.derivative_object_key,
            format!("holding-1/published/{id}/r3")
        );
        assert_eq!(row.derivative_checksum_sha256, FAKE_JPEG_SHA256);
        assert_eq!(row.derivative_media_type, "image/jpeg");
        assert_eq!(row.derivative_bytes, b"fake-jpeg-bytes".len() as i64);

        let orders: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM attachment_publication_orders \
             WHERE company_id='company' AND target_type='holding_brand' \
             AND target_id='holding-1' AND version=1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(orders, 1);
        let ledger: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM attachment_storage_ledger \
             WHERE company_id='company' AND variant='publication' AND state='stored' \
             AND object_key=$1",
        )
        .bind(&row.derivative_object_key)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(ledger, 1);
        let details: String = sqlx::query_scalar(
            "SELECT details_json FROM attachment_events \
             WHERE company_id='company' AND action='publication.created' AND link_id='link-media-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(details.contains(&id), "{details}");
        assert!(details.contains("\"revision\":3"), "{details}");

        // Replay: identical row, no second object write, no duplicate writes.
        let replay = create_publication(&store, files_dyn.clone(), request.clone())
            .await
            .unwrap();
        assert_eq!(replay.id, row.id);
        assert_eq!(replay.revision, 3);
        assert_eq!(files.puts.lock().unwrap().len(), 1);
        let ledger_after: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM attachment_storage_ledger WHERE object_key=$1",
        )
        .bind(&row.derivative_object_key)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(ledger_after, 1);
        let events_after: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM attachment_events WHERE action='publication.created'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(events_after, 1);

        // Same key, different payload: idempotency conflict.
        let mut conflicted = request;
        conflicted.input.alt_text = "Other mark".into();
        let error = create_publication(&store, files_dyn, conflicted)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
    })
    .await;
}
