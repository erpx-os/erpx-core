//! Leased-PostgreSQL parity for the mounted GenericRecord bind arm
//! (`bind_ready_shared_generic_in_unit` -> `StaffAttachmentDispatcherPorts`
//! facts -> `AuthorizeGenericBindVersions` -> real family CAS ports in
//! `generic_bind_family_versions.rs`), per R7T9W17 scenarios 1-7 for the
//! two mounted targets (`ecommerce_listing`, `marketing_asset`).
//!
//! Harness mirrors the private-session Brand/PMS bind cases: leased
//! `erpx_dev_rust_*` databases via `tests/support/rust-postgres.rs`
//! (through the account fixture), sealed selected-work execution, then
//! static seeds. No stub authorize/version port is used anywhere.
#[allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod finance_facts;

use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue, lock_commercial_authority_sources,
};
use erpx_identity_access_server::public::effective_authority::{
    HoldingWorkSourcePreparation, WorkAuthorizationRequest,
};
use erpx_platform_composition::generic_attachment_bind::{
    BindReadyShared, PmsAttachmentPurchases, SharedGenericBindOutcome,
    bind_ready_shared_generic_in_unit,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, IdentifierSource, RecordId};
use finance_facts::account;
use sqlx::PgConnection;

#[derive(Clone, Copy)]
struct Src;
impl HoldingWorkSourcePreparation for Src {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c).await?;
            erpx_platform_composition::field_attachment_link_routing::lock_bind_set_routing_sources(
                c,
            )
            .await
        })
    }
}

struct Ids;
impl IdentifierSource for Ids {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).unwrap()
    }
}

fn ensure_attachments_v2() {
    // One re-exec per parent process: parallel test threads must not
    // each spawn a full-suite child (PostgreSQL connection slots).
    static GATE: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    let gate = GATE.get_or_init(|| std::sync::Mutex::new(()));
    let _guard = gate.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if std::env::var("ERPX_ATTACHMENTS_V2").as_deref() == Ok("true") {
        return;
    }
    let status = std::process::Command::new(std::env::current_exe().expect("test binary path"))
        .env("ERPX_ATTACHMENTS_V2", "true")
        .args(std::env::args().skip(1))
        .status()
        .expect("re-exec test binary");
    std::process::exit(status.code().unwrap_or(1));
}

/// One selected-unit bind through the real chain, purchases disabled.
/// Business denials from either layer are normalized to `BusinessError`;
/// a `Retained` routing outcome is returned as `Ok` for the caller to
/// assert on, never converted into an error.
async fn bind(
    prepared: &finance_facts::Prepared,
    permission: &str,
    destination: &str,
    set_id: &str,
    key: &str,
    expected: i64,
) -> Result<SharedGenericBindOutcome, BusinessError> {
    // The composition GenericRecord mount reads the real process env;
    // the v2 posture is the production caller config. The workspace
    // forbids `unsafe_code` and `set_var` is unsafe in edition 2024,
    // so re-exec this binary once with the env set (staff-task alert
    // suite child-process precedent); the runner needs no extra env.
    ensure_attachments_v2();
    let input = prepared.maker_selection.clone();
    let clock = prepared.system.scenario.clock.clone();
    let (set_id, key) = (set_id.to_owned(), key.to_owned());
    let result = prepared
        .authorizer
        .execute_with_selected_ingress_deferred(
            "acme.example.test",
            prepared.maker.clone(),
            move || Ok(input),
            (
                WorkAuthorizationRequest {
                    permission: permission.into(),
                    module: None,
                    destination: destination.to_owned(),
                    api: true,
                },
                Src,
            ),
            |_| Ok::<_, BusinessError>(()),
            move |c, actor, ()| {
                let clock = clock.clone();
                let set_id = set_id.clone();
                let key = key.clone();
                Box::pin(async move {
                    let catalogue = current_package_catalogue().unwrap();
                    bind_ready_shared_generic_in_unit(BindReadyShared {
                        connection: c,
                        current: actor,
                        clock: clock.as_ref(),
                        identifiers: &mut Ids,
                        purchases: PmsAttachmentPurchases {
                            catalogue: &catalogue,
                            mode: PackageEnforcementMode::Disabled,
                        },
                        set_id: &set_id,
                        key: &key,
                        expected,
                    })
                    .await
                })
            },
        )
        .await;
    match result {
        Ok(Ok(outcome)) => Ok(outcome),
        Ok(Err(business)) => Err(business),
        Err(PgTransactionError::Business(business)) => Err(business),
        Err(error) => panic!("bind authorizer failure: {error:?}"),
    }
}

async fn role(pool: &DatabasePool, id: &str, permissions_json: &str) {
    sqlx::query(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) \
         VALUES ('*',$1,$1,false,1,'active')",
    )
    .bind(id)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES ('*',$1,1,$2::jsonb,'[]','[\"holding\"]','fixture',0)",
    )
    .bind(id)
    .bind(permissions_json)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn assign(pool: &DatabasePool, role_id: &str, modules_json: &str) {
    sqlx::query(
        "UPDATE assignments SET role=$1, modules_json=$2::jsonb WHERE id='finance-fixture-a'",
    )
    .bind(role_id)
    .bind(modules_json)
    .execute(pool.raw())
    .await
    .unwrap();
}

/// Ecommerce owners plus (optionally) one draft record set with one
/// available file. `listing_version` is the live owner row version;
/// `set_expected` is what the set was created against.
async fn seed_ecommerce(
    pool: &DatabasePool,
    tag: &str,
    listing_version: i64,
    set_expected: i64,
    component: &str,
    purpose: &str,
    with_file: bool,
) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status) \
         VALUES ('branch-{tag}','branch','branch-{tag}','Branch {tag}','company','company','active'); \
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) \
         VALUES ('product-{tag}','company','SKU-{tag}','Widget {tag}','each',100,0,'active',1); \
         INSERT INTO ecommerce_channels(id,company_id,name,channel_type,configuration_json,status,created_by,reviewed_by,version,created_at,updated_at) \
         VALUES ('channel-{tag}','company','Web {tag}','web','{{}}','active','fixture-a',NULL,1,1000,1000); \
         INSERT INTO ecommerce_listings(id,channel_id,product_id,title,currency,price_minor,status,created_by,reviewed_by,version,created_at,updated_at) \
         VALUES ('listing-{tag}','channel-{tag}','product-{tag}','Listing {tag}','THB',100,'published','fixture-a',NULL,{listing_version},1000,1000); \
         INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) \
         VALUES ('set-{tag}','company','branch-{tag}','ecommerce_listing','listing-{tag}','{component}','{purpose}',{set_expected},1,'internal','[]',1,10,'draft','fixture-a',1000,1000);"
    )))
    .execute(pool.raw())
    .await
    .unwrap();
    if with_file {
        seed_file(
            pool,
            tag,
            "ecommerce_listing",
            &format!("listing-{tag}"),
            purpose,
            "image/png",
            'a',
        )
        .await;
    }
}

/// Marketing owners plus (optionally) one draft record set with one
/// available file. The asset is a `content` asset (creative purpose).
async fn seed_marketing(
    pool: &DatabasePool,
    tag: &str,
    asset_version: i64,
    set_expected: i64,
    with_file: bool,
) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO marketing_assets(id,company_id,kind,name,configuration_json,preview_json,status,created_by,reviewed_by,version,created_at,updated_at) \
         VALUES ('asset-{tag}','company','content','Creative {tag}','{{}}','{{}}','draft','fixture-a',NULL,{asset_version},1000,1000); \
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status) \
         VALUES ('branch-{tag}','branch','branch-{tag}','Branch {tag}','company','company','active'); \
         INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) \
         VALUES ('set-{tag}','company','branch-{tag}','marketing_asset','asset-{tag}','record','creative',{set_expected},1,'internal','[]',1,10,'draft','fixture-a',1000,1000);"
    )))
    .execute(pool.raw())
    .await
    .unwrap();
    if with_file {
        seed_file(
            pool,
            tag,
            "marketing_asset",
            &format!("asset-{tag}"),
            "creative",
            "application/pdf",
            'b',
        )
        .await;
    }
}

async fn seed_file(
    pool: &DatabasePool,
    tag: &str,
    owner_type: &str,
    owner_id: &str,
    purpose: &str,
    media_type: &str,
    checksum: char,
) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) \
         VALUES ('upload-{tag}','{owner_type}','{owner_id}','{purpose}','evidence-{tag}','{media_type}',10,'staging-{tag}','ready','fixture-a',10000,1000,1000); \
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) \
         VALUES ('source-{tag}','upload-{tag}','{owner_type}','{owner_id}','{purpose}','original-{tag}',1,'evidence-{tag}','{media_type}',10,repeat('{checksum}',64),'fixture-a',1000,'company','{media_type}','available',1100,1100); \
         INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) \
         VALUES ('link-{tag}','set-{tag}','source-{tag}','draft','fixture-a',1000,10000);"
    )))
    .execute(pool.raw())
    .await
    .unwrap();
}

/// Bare scoped set for routing-level cases (no owner row or file needed:
/// routing decides before any facts read).
async fn seed_bare_set(
    pool: &DatabasePool,
    id: &str,
    target_type: &str,
    target_id: &str,
    component: &str,
    purpose: &str,
    compatibility: bool,
) {
    sqlx::query(
        "INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) \
         VALUES ($1,'company',$2,$3,$4,$5,1,1,'internal','[]',0,10,'draft','fixture-a',1000,1000)",
    )
    .bind(id)
    .bind(target_type)
    .bind(target_id)
    .bind(component)
    .bind(purpose)
    .execute(pool.raw())
    .await
    .unwrap();
    if compatibility {
        sqlx::query(
            "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) \
             VALUES ($1,'company',$2,'fixture-a','set.created','{\"compatibilityAdapter\":true}',1000)",
        )
        .bind(format!("event-{id}"))
        .bind(id)
        .execute(pool.raw())
        .await
        .unwrap();
    }
}

async fn owner_row(pool: &DatabasePool, sql: &'static str, id: &str) -> (i64, i64) {
    sqlx::query_as::<_, (i64, i64)>(sql)
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

/// W17 scenario 1 + 3 (ecommerce): happy record bind steps the listing
/// exactly once under one receipt; exact replay returns the same result
/// without a second step.
#[tokio::test]
async fn ecommerce_record_bind_steps_owner_and_replays_once() {
    ensure_attachments_v2();
    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let pool = &prepared.system.holdings[0];
        let now = prepared.system.scenario.clock.now().get();
        role(pool, "eg_allow", r#"["commerce.sales","commerce.read"]"#).await;
        assign(pool, "eg_allow", r#"["ecommerce"]"#).await;
        seed_ecommerce(pool, "eg1", 5, 5, "record", "listing_media", true).await;

        let first = bind(&prepared, "commerce.sales", "ecommerce/listings", "set-eg1", "eg-bind-1", 5).await.unwrap();
        let SharedGenericBindOutcome::Applied(first) = first else {
            panic!("expected native ecommerce bind");
        };
        assert_eq!(first.set_id, "set-eg1");
        assert_eq!(first.version, 6);
        assert_eq!(first.manifest.len(), 1);
        assert_eq!(first.manifest[0].source_id, "source-eg1");
        assert_eq!(first.manifest[0].checksum_sha256, "a".repeat(64));
        assert_eq!(first.manifest[0].media_type, "image/png");
        assert_eq!(
            owner_row(pool, "SELECT version,updated_at FROM ecommerce_listings WHERE id=$1", "listing-eg1").await,
            (6, now)
        );
        let bound: (String, String) = sqlx::query_as(
            "SELECT state,bound_command_id FROM attachment_sets WHERE id='set-eg1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(bound, ("bound".to_owned(), "eg-bind-1".to_owned()));
        let link: (String, String, String) = sqlx::query_as(
            "SELECT state,binding_type,binding_id FROM attachment_links WHERE id='link-eg1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(link, ("bound".to_owned(), "record_document".to_owned(), "listing-eg1".to_owned()));
        let writes: (String, i64, i64) = sqlx::query_as(
            "SELECT (SELECT operation FROM command_receipts WHERE command_id='eg-bind-1'), \
                    (SELECT count(*) FROM attachment_events WHERE set_id='set-eg1' AND action='set.bound'), \
                    (SELECT count(*) FROM command_receipts WHERE command_id='eg-bind-1')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(writes, ("attachment.record.bind".to_owned(), 1, 1));

        let second = bind(&prepared, "commerce.sales", "ecommerce/listings", "set-eg1", "eg-bind-1", 5).await.unwrap();
        let SharedGenericBindOutcome::Applied(second) = second else {
            panic!("expected replayed ecommerce bind");
        };
        assert_eq!(first, second);
        assert_eq!(
            owner_row(pool, "SELECT version,updated_at FROM ecommerce_listings WHERE id=$1", "listing-eg1").await,
            (6, now)
        );
        let replay_writes: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM attachment_events WHERE set_id='set-eg1' AND action='set.bound'), \
                    (SELECT count(*) FROM command_receipts WHERE command_id='eg-bind-1')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(replay_writes, (1, 1));
    })
    .await;
}

/// W17 scenario 1 + 3 (marketing): happy record bind steps the asset
/// exactly once under one receipt; exact replay returns the same result.
#[tokio::test]
async fn marketing_record_bind_steps_owner_and_replays_once() {
    ensure_attachments_v2();
    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let pool = &prepared.system.holdings[0];
        let now = prepared.system.scenario.clock.now().get();
        role(pool, "mk_allow", r#"["records.write","records.read"]"#).await;
        assign(pool, "mk_allow", r#"["marketing"]"#).await;
        seed_marketing(pool, "mk1", 9, 9, true).await;

        let first = bind(&prepared, "records.write", "marketing/assets", "set-mk1", "mk-bind-1", 9).await.unwrap();
        let SharedGenericBindOutcome::Applied(first) = first else {
            panic!("expected native marketing bind");
        };
        assert_eq!(first.set_id, "set-mk1");
        assert_eq!(first.version, 10);
        assert_eq!(first.manifest.len(), 1);
        assert_eq!(first.manifest[0].source_id, "source-mk1");
        assert_eq!(first.manifest[0].checksum_sha256, "b".repeat(64));
        assert_eq!(first.manifest[0].media_type, "application/pdf");
        assert_eq!(
            owner_row(pool, "SELECT version,updated_at FROM marketing_assets WHERE id=$1", "asset-mk1").await,
            (10, now)
        );
        let writes: (String, i64, i64) = sqlx::query_as(
            "SELECT (SELECT operation FROM command_receipts WHERE command_id='mk-bind-1'), \
                    (SELECT count(*) FROM attachment_events WHERE set_id='set-mk1' AND action='set.bound'), \
                    (SELECT count(*) FROM command_receipts WHERE command_id='mk-bind-1')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(writes, ("attachment.record.bind".to_owned(), 1, 1));

        let second = bind(&prepared, "records.write", "marketing/assets", "set-mk1", "mk-bind-1", 9).await.unwrap();
        let SharedGenericBindOutcome::Applied(second) = second else {
            panic!("expected replayed marketing bind");
        };
        assert_eq!(first, second);
        assert_eq!(
            owner_row(pool, "SELECT version,updated_at FROM marketing_assets WHERE id=$1", "asset-mk1").await,
            (10, now)
        );
    })
    .await;
}

/// W17 scenario 2: the set was created against the then-current owner
/// version, but the owner row has since moved. The stale expected
/// version refuses with `ATTACHMENT_TARGET_CHANGED` and neither owner
/// row nor set is touched.
#[tokio::test]
async fn generic_record_stale_expected_refuses_target_changed() {
    ensure_attachments_v2();
    use erpx_platform_shared_server::public::FailureKind;

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let pool = &prepared.system.holdings[0];
        role(pool, "eg_allow", r#"["commerce.sales","commerce.read"]"#).await;
        assign(pool, "eg_allow", r#"["ecommerce"]"#).await;
        // Listing already at 6; set and caller still expect 5.
        seed_ecommerce(pool, "eg2", 6, 5, "record", "listing_media", true).await;
        let error = bind(
            &prepared,
            "commerce.sales",
            "ecommerce/listings",
            "set-eg2",
            "eg-bind-2",
            5,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_TARGET_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            owner_row(
                pool,
                "SELECT version,updated_at FROM ecommerce_listings WHERE id=$1",
                "listing-eg2"
            )
            .await,
            (6, 1000)
        );
        let state: String =
            sqlx::query_scalar("SELECT state FROM attachment_sets WHERE id='set-eg2'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(state, "draft");

        role(pool, "mk_allow", r#"["records.write","records.read"]"#).await;
        assign(pool, "mk_allow", r#"["marketing"]"#).await;
        // Asset already at 10; set and caller still expect 9.
        seed_marketing(pool, "mk2", 10, 9, true).await;
        let error = bind(
            &prepared,
            "records.write",
            "marketing/assets",
            "set-mk2",
            "mk-bind-2",
            9,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_TARGET_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            owner_row(
                pool,
                "SELECT version,updated_at FROM marketing_assets WHERE id=$1",
                "asset-mk2"
            )
            .await,
            (10, 1000)
        );
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id IN ('eg-bind-2','mk-bind-2')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 0);
    })
    .await;
}

/// W17 scenario 4: an actor without the target bind permission refuses
/// natively (`ATTACHMENT_FORBIDDEN`) and never falls back to `Retained`.
#[tokio::test]
async fn generic_record_denial_refuses_natively_never_retained() {
    ensure_attachments_v2();
    use erpx_platform_shared_server::public::FailureKind;

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let pool = &prepared.system.holdings[0];
        // Read-only commerce role: ingress passes on commerce.read, the
        // dispatcher bind precheck requires commerce.sales.
        role(pool, "eg_deny", r#"["commerce.read"]"#).await;
        assign(pool, "eg_deny", r#"["ecommerce"]"#).await;
        seed_ecommerce(pool, "eg3", 5, 5, "record", "listing_media", true).await;
        let error = bind(
            &prepared,
            "commerce.read",
            "ecommerce/listings",
            "set-eg3",
            "eg-bind-3",
            5,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(
            owner_row(
                pool,
                "SELECT version,updated_at FROM ecommerce_listings WHERE id=$1",
                "listing-eg3"
            )
            .await,
            (5, 1000)
        );

        // Read-only records role: ingress passes on records.read, the
        // dispatcher bind precheck requires records.write.
        role(pool, "mk_deny", r#"["records.read"]"#).await;
        assign(pool, "mk_deny", r#"["marketing"]"#).await;
        seed_marketing(pool, "mk3", 9, 9, true).await;
        let error = bind(
            &prepared,
            "records.read",
            "marketing/assets",
            "set-mk3",
            "mk-bind-3",
            9,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(
            owner_row(
                pool,
                "SELECT version,updated_at FROM marketing_assets WHERE id=$1",
                "asset-mk3"
            )
            .await,
            (9, 1000)
        );
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id IN ('eg-bind-3','mk-bind-3')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 0);
    })
    .await;
}

/// W17 scenario 5: the routing witness is rechecked after the snapshot;
/// a compatibility-adapter marker landing afterwards refuses with
/// `FILES_BIND_SET_ROUTE_CHANGED` (the fence `bind_ready` rechecks).
#[tokio::test]
async fn bind_route_witness_rechecks_after_snapshot() {
    ensure_attachments_v2();
    use erpx_platform_composition::field_attachment_link_routing::{
        BindSetRoute, NativeGenericBindOwner, inspect_bind_set_routing,
        lock_bind_set_routing_sources,
    };
    use erpx_platform_shared_server::public::CompanyId;

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let pool = &prepared.system.holdings[0];
        seed_bare_set(pool, "set-eg5", "ecommerce_listing", "listing-eg5", "record", "listing_media", false).await;

        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        lock_bind_set_routing_sources(&mut tx).await.unwrap();
        let company = CompanyId::new("company").unwrap();
        let route = inspect_bind_set_routing(&mut tx, &company, "set-eg5").await.unwrap();
        assert_eq!(route.route(), BindSetRoute::Generic);
        assert_eq!(route.scoped_target(), Some(("ecommerce_listing", "listing-eg5")));
        assert!(!route.uses_compatibility_adapter());
        assert_eq!(route.native_generic_owner(), Some(NativeGenericBindOwner::GenericRecord));
        route.require_current(&mut tx).await.unwrap();

        sqlx::query(
            "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) \
             VALUES ('event-eg5-late','company','set-eg5','fixture-a','set.created','{\"compatibilityAdapter\":true}',2000)",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        let changed = route.require_current(&mut tx).await.unwrap_err();
        assert!(
            matches!(changed, PgTransactionError::Business(ref error) if error.code == "FILES_BIND_SET_ROUTE_CHANGED"),
            "expected route-changed refusal, got {changed:?}"
        );
        let updated = inspect_bind_set_routing(&mut tx, &company, "set-eg5").await.unwrap();
        assert!(updated.uses_compatibility_adapter());
        assert_eq!(updated.native_generic_owner(), None);
        tx.rollback().await.unwrap();
    })
    .await;
}

/// W17 scenario 6: gate negatives stay `Retained` at the ready-bind
/// entry — mounted targets with `action`/`publication` components or a
/// compatibility-adapter set, and unmounted families (`social_post`,
/// `hr_person`) even as record binds.
#[tokio::test]
async fn generic_record_gate_negatives_stay_retained() {
    ensure_attachments_v2();
    use erpx_platform_composition::field_attachment_link_routing::BindSetRoute;

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let pool = &prepared.system.holdings[0];
        role(pool, "eg_allow", r#"["commerce.sales","commerce.read"]"#).await;
        assign(pool, "eg_allow", r#"["ecommerce"]"#).await;
        seed_bare_set(
            pool,
            "set-neg-action",
            "ecommerce_listing",
            "listing-neg",
            "action",
            "listing_media",
            false,
        )
        .await;
        seed_bare_set(
            pool,
            "set-neg-pub",
            "ecommerce_listing",
            "listing-neg",
            "publication",
            "listing_media",
            false,
        )
        .await;
        seed_bare_set(
            pool,
            "set-neg-compat",
            "ecommerce_listing",
            "listing-neg",
            "record",
            "listing_media",
            true,
        )
        .await;
        seed_bare_set(
            pool,
            "set-neg-social",
            "social_post",
            "social-1",
            "record",
            "manual",
            false,
        )
        .await;
        seed_bare_set(
            pool,
            "set-neg-hr",
            "hr_person",
            "hr-1",
            "record",
            "manual",
            false,
        )
        .await;

        for (set_id, key, compatibility) in [
            ("set-neg-action", "neg-bind-action", false),
            ("set-neg-pub", "neg-bind-pub", false),
            ("set-neg-compat", "neg-bind-compat", true),
            ("set-neg-social", "neg-bind-social", false),
            ("set-neg-hr", "neg-bind-hr", false),
        ] {
            let outcome = bind(
                &prepared,
                "commerce.sales",
                "ecommerce/listings",
                set_id,
                key,
                1,
            )
            .await
            .unwrap();
            let SharedGenericBindOutcome::Retained {
                route,
                compatibility_adapter,
            } = outcome
            else {
                panic!("expected Retained for {set_id}");
            };
            assert_eq!(route, BindSetRoute::Generic, "{set_id}");
            assert_eq!(compatibility_adapter, compatibility, "{set_id}");
        }
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id LIKE 'neg-bind-%'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 0);
    })
    .await;
}

/// W17 scenario 7 (direct family port): a zero-row CAS maps to
/// `ATTACHMENT_TARGET_CHANGED`; the correct expected version steps
/// exactly once with `updated_at` set to the step time.
#[tokio::test]
async fn remaining_family_step_zero_row_maps_target_changed() {
    ensure_attachments_v2();
    use erpx_files_server::public::remaining_operational_policy::RemainingOperationalVersionPort;
    use erpx_platform_composition::generic_bind_family_versions::StaffRemainingVersions;

    account::with_system(|system| async move {
        let pool = system.holdings[0].clone();
        let now = system.scenario.clock.now().get();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
             VALUES ('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        seed_ecommerce(&pool, "zr1", 5, 5, "record", "listing_media", false).await;
        seed_marketing(&pool, "zr2", 9, 9, false).await;
        let versions = StaffRemainingVersions;

        let mut tx = pool.raw().begin().await.unwrap();
        let refused = versions
            .version_step(&mut tx, "ecommerce_listing", "listing-zr1", 4, now)
            .await;
        assert!(
            matches!(refused, Err(PgTransactionError::Business(ref error)) if error.code == "ATTACHMENT_TARGET_CHANGED"),
            "expected zero-row target-changed, got {refused:?}"
        );
        tx.rollback().await.unwrap();
        assert_eq!(
            owner_row(&pool, "SELECT version,updated_at FROM ecommerce_listings WHERE id=$1", "listing-zr1").await,
            (5, 1000)
        );

        let mut tx = pool.raw().begin().await.unwrap();
        versions
            .version_step(&mut tx, "ecommerce_listing", "listing-zr1", 5, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            owner_row(&pool, "SELECT version,updated_at FROM ecommerce_listings WHERE id=$1", "listing-zr1").await,
            (6, now)
        );

        let mut tx = pool.raw().begin().await.unwrap();
        let refused = versions
            .version_step(&mut tx, "marketing_asset", "asset-zr2", 8, now)
            .await;
        assert!(
            matches!(refused, Err(PgTransactionError::Business(ref error)) if error.code == "ATTACHMENT_TARGET_CHANGED"),
            "expected zero-row target-changed, got {refused:?}"
        );
        tx.rollback().await.unwrap();

        let mut tx = pool.raw().begin().await.unwrap();
        versions
            .version_step(&mut tx, "marketing_asset", "asset-zr2", 9, now)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            owner_row(&pool, "SELECT version,updated_at FROM marketing_assets WHERE id=$1", "asset-zr2").await,
            (10, now)
        );
    })
    .await;
}
