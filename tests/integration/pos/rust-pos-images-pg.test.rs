use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgUnitOfWork, TransactionOptions, load_migrations,
    migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, HoldingId, RecordId, UserId,
};
use erpx_pos_server::public::commands::PosActor;
use erpx_pos_server::public::images::{
    ImageSourceFacts, PgPosImageStore, PosImageStorePort, ProductImageRow,
};
#[path = "../../support/rust-postgres.rs"]
mod fixture;

const NOW: i64 = 1_800_000_000_000;
const COMPANY: &str = "company-1";
const PRODUCT: &str = "product-1";
const BRANCH: &str = "branch-1";

fn actor(company: &str) -> PosActor {
    PosActor {
        user_id: UserId::new("user-1").unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: Some(RecordId::new(BRANCH).unwrap()),
        department_id: None,
        assignment_id: AssignmentId::new("assign-1").unwrap(),
        permissions: Vec::new(),
        modules: Vec::new(),
        expires_at: NOW,
    }
}

fn image_row(image_id: &str, suffix: &str, thumb_checksum: Option<&str>) -> ProductImageRow {
    ProductImageRow {
        image_id: image_id.to_owned(),
        product_id: PRODUCT.to_owned(),
        object_key: Some(format!("products/{PRODUCT}/image-{suffix}.png")),
        thumbnail_key: format!("products/{PRODUCT}/image-{suffix}.thumb.webp"),
        sha256: format!("sha-{suffix}"),
        width: 640,
        height: 480,
        mime: "image/png".to_owned(),
        source: "upload".to_owned(),
        metadata_json: "{}".to_owned(),
        created_by: "user-1".to_owned(),
        created_at: NOW,
        attachment_source_id: format!("source-{suffix}"),
        attachment_link_id: format!("link-{suffix}"),
        attachment_set_id: format!("set-{suffix}"),
        thumbnail_checksum_sha256: thumb_checksum.map(str::to_owned),
    }
}

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

fn unit(pool: &DatabasePool) -> PgUnitOfWork {
    PgUnitOfWork::new(pool.clone())
}

async fn seed_catalog(pool: &DatabasePool) {
    sqlx::query(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES ($1,'company','company','Company',NULL,$1,NULL,'active',1),($2,'branch','branch','Branch',$1,$1,$2,'active',1)",
    )
    .bind(COMPANY)
    .bind(BRANCH)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES($1,$2,$3,'MAIN','Main warehouse')",
    )
    .bind("warehouse-1")
    .bind(COMPANY)
    .bind(BRANCH)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO commerce_products(id,company_id,sku,name,price_minor) VALUES($1,$2,'SKU-1','Widget',1295)",
    )
    .bind(PRODUCT)
    .bind(COMPANY)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query("INSERT INTO pos_catalog(product_id,company_id,version) VALUES($1,$2,7)")
        .bind(PRODUCT)
        .bind(COMPANY)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode) VALUES($1,$2,$3,'warehouse-1','Register 1','retail')",
    )
    .bind("register-1")
    .bind(COMPANY)
    .bind(BRANCH)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query("INSERT INTO pos_register_catalog(register_id,product_id) VALUES('register-1',$1)")
        .bind(PRODUCT)
        .execute(pool.raw())
        .await
        .unwrap();
}

async fn seed_chain(pool: &DatabasePool, suffix: &str, source_state: &str, bound: bool) {
    let source = format!("source-{suffix}");
    let set = format!("set-{suffix}");
    let link = format!("link-{suffix}");
    let object_key = format!("products/{PRODUCT}/image-{suffix}.png");
    sqlx::query(
        "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,status,created_by,expires_at,created_at,updated_at,company_id) VALUES($1,'product',$2,'product_image',$3,'image/png',2048,2048,$4,$5,$6,'ready','user-1',$7,$8,$8,$9)",
    )
    .bind(format!("upload-{suffix}"))
    .bind(PRODUCT)
    .bind(format!("image-{suffix}.png"))
    .bind(format!("sha-{suffix}"))
    .bind(format!("staging/{suffix}"))
    .bind(&object_key)
    .bind(NOW + 10000)
    .bind(NOW)
    .bind(COMPANY)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO attachments(id,upload_id,company_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,source_state) VALUES($1,$2,$3,'product',$4,'product_image',$5,1,$6,'image/png',2048,$7,'user-1',$8,$9)",
    )
    .bind(&source)
    .bind(format!("upload-{suffix}"))
    .bind(COMPANY)
    .bind(PRODUCT)
    .bind(&object_key)
    .bind(format!("image-{suffix}.png"))
    .bind(format!("sha-{suffix}"))
    .bind(NOW)
    .bind(source_state)
    .execute(pool.raw())
    .await
    .unwrap();
    let (state, bound_at, bound_command): (&str, Option<i64>, Option<&str>) = if bound {
        ("bound", Some(NOW), Some("cmd-1"))
    } else {
        ("draft", None, None)
    };
    sqlx::query(
        "INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at,bound_at,bound_command_id) VALUES($1,$2,'product',$3,'record','product_image',1,1,'internal','{}',$4,'user-1',$5,$5,$6,$7)",
    )
    .bind(&set)
    .bind(COMPANY)
    .bind(PRODUCT)
    .bind(state)
    .bind(NOW)
    .bind(bound_at)
    .bind(bound_command)
    .execute(pool.raw())
    .await
    .unwrap();
    let (binding_type, binding_id): (Option<&str>, Option<&str>) = if bound {
        (Some("pos_catalog_image"), Some(PRODUCT))
    } else {
        (None, None)
    };
    sqlx::query(
        "INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id) VALUES($1,$2,$3,$4,'user-1',$5,$6,$7,$8,$9)",
    )
    .bind(&link)
    .bind(&set)
    .bind(&source)
    .bind(state)
    .bind(NOW)
    .bind(NOW + 3_600_000)
    .bind(bound_at)
    .bind(binding_type)
    .bind(binding_id)
    .execute(pool.raw())
    .await
    .unwrap();
}

fn code_of(result: Result<(), BusinessError>) -> Option<&'static str> {
    result.err().map(|error| error.code)
}

#[tokio::test]
async fn catalog_reads_are_company_and_branch_scoped_and_image_write_is_insert_only() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        seed_catalog(&pool).await;
        seed_chain(&pool, "1", "available", true).await;
        let reads = unit(&pool)
            .run::<(
                Option<i64>,
                Option<i64>,
                bool,
                bool,
                Option<String>,
                Option<&'static str>,
            ), BusinessError, _>(TransactionOptions::default(), move |c| {
                Box::pin(async move {
                    let company = CompanyId::new(COMPANY).unwrap();
                    let foreign = CompanyId::new("company-2").unwrap();
                    let mut store = PgPosImageStore::new(c);
                    let version = store.catalog_version(&company, PRODUCT).await?;
                    let foreign_version = store.catalog_version(&foreign, PRODUCT).await?;
                    let in_branch = store.catalog_in_branch(&company, BRANCH, PRODUCT).await?;
                    let out_branch = store
                        .catalog_in_branch(&company, "branch-2", PRODUCT)
                        .await?;
                    let prior = store
                        .prior_image_source_id(&company, PRODUCT, "image-1")
                        .await?;
                    let empty_code = code_of(store.catalog_version(&company, "").await.map(|_| ()));
                    Ok((
                        version,
                        foreign_version,
                        in_branch,
                        out_branch,
                        prior,
                        empty_code,
                    ))
                })
            })
            .await
            .unwrap();
        assert_eq!(reads.0, Some(7));
        assert_eq!(reads.1, None);
        assert!(reads.2);
        assert!(!reads.3);
        assert_eq!(reads.4, None);
        assert_eq!(reads.5, Some("POS_IMAGE_INPUT"));
        let writes = unit(&pool)
            .run::<(
                Option<String>,
                Option<String>,
                Option<String>,
                Option<&'static str>,
                Option<&'static str>,
                Option<&'static str>,
                Option<&'static str>,
                Option<&'static str>,
            ), BusinessError, _>(TransactionOptions::default(), move |c| {
                Box::pin(async move {
                    let company = CompanyId::new(COMPANY).unwrap();
                    let foreign = CompanyId::new("company-2").unwrap();
                    let current = actor(COMPANY);
                    let mut store = PgPosImageStore::new(c);
                    let good = image_row("image-1", "1", Some("thumb-sha-1"));
                    store.write_product_image(&current, &good).await?;
                    let prior = store
                        .prior_image_source_id(&company, PRODUCT, "image-1")
                        .await?;
                    let foreign_prior = store
                        .prior_image_source_id(&foreign, PRODUCT, "image-1")
                        .await?;
                    let wrong_product_prior = store
                        .prior_image_source_id(&company, "product-2", "image-1")
                        .await?;
                    let mut replay = image_row("image-1", "1", Some("thumb-sha-other"));
                    replay.object_key = Some("products/product-1/image-1-replay.png".to_owned());
                    replay.thumbnail_key =
                        "products/product-1/image-1-replay.thumb.webp".to_owned();
                    let replay_code = code_of(store.write_product_image(&current, &replay).await);
                    let mut zero_width = image_row("image-2", "1", None);
                    zero_width.width = 0;
                    let zero_width_code =
                        code_of(store.write_product_image(&current, &zero_width).await);
                    let empty_id = image_row("", "1", None);
                    let empty_id_code =
                        code_of(store.write_product_image(&current, &empty_id).await);
                    let mut long_product = image_row("image-3", "1", None);
                    long_product.product_id = "x".repeat(201);
                    let long_product_code =
                        code_of(store.write_product_image(&current, &long_product).await);
                    let long_id_code = code_of(
                        store
                            .prior_image_source_id(&company, PRODUCT, &"y".repeat(201))
                            .await
                            .map(|_| ()),
                    );
                    Ok((
                        prior,
                        foreign_prior,
                        wrong_product_prior,
                        replay_code,
                        zero_width_code,
                        empty_id_code,
                        long_product_code,
                        long_id_code,
                    ))
                })
            })
            .await
            .unwrap();
        assert_eq!(writes.0.as_deref(), Some("source-1"));
        assert_eq!(writes.1, None);
        assert_eq!(writes.2, None);
        assert_eq!(writes.3, None);
        assert_eq!(writes.4, Some("POS_IMAGE_INPUT"));
        assert_eq!(writes.5, Some("POS_IMAGE_INPUT"));
        assert_eq!(writes.6, Some("POS_IMAGE_INPUT"));
        assert_eq!(writes.7, Some("POS_IMAGE_INPUT"));
        let stored: (String, String, i64) = sqlx::query_as(
            "SELECT object_key,thumbnail_key,created_at FROM pos_product_images WHERE id='image-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            stored,
            (
                "products/product-1/image-1.png".to_owned(),
                "products/product-1/image-1.thumb.webp".to_owned(),
                NOW
            )
        );
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pos_product_images")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(count, 1);
    })
    .await;
}

#[tokio::test]
async fn bound_image_source_reads_back_exact_facts_and_unbound_or_unscanned_images_fail_closed() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        seed_catalog(&pool).await;
        seed_chain(&pool, "1", "available", true).await;
        seed_chain(&pool, "2", "available", false).await;
        seed_chain(&pool, "3", "quarantined", true).await;
        let outcome = unit(&pool)
            .run::<(
                ImageSourceFacts,
                Option<&'static str>,
                Option<&'static str>,
                Option<&'static str>,
                Option<&'static str>,
            ), BusinessError, _>(TransactionOptions::default(), move |c| {
                Box::pin(async move {
                    let current = actor(COMPANY);
                    let foreign = actor("company-2");
                    let mut store = PgPosImageStore::new(c);
                    store
                        .write_product_image(
                            &current,
                            &image_row("image-1", "1", Some("thumb-sha-1")),
                        )
                        .await?;
                    store
                        .write_product_image(&current, &image_row("image-2", "2", None))
                        .await?;
                    store
                        .write_product_image(&current, &image_row("image-3", "3", None))
                        .await?;
                    let facts = store.require_image_source(&current, "image-1").await?;
                    let draft_code = code_of(
                        store
                            .require_image_source(&current, "image-2")
                            .await
                            .map(|_| ()),
                    );
                    let unscanned_code = code_of(
                        store
                            .require_image_source(&current, "image-3")
                            .await
                            .map(|_| ()),
                    );
                    let missing_code = code_of(
                        store
                            .require_image_source(&current, "image-404")
                            .await
                            .map(|_| ()),
                    );
                    let foreign_code = code_of(
                        store
                            .require_image_source(&foreign, "image-1")
                            .await
                            .map(|_| ()),
                    );
                    Ok((
                        facts,
                        draft_code,
                        unscanned_code,
                        missing_code,
                        foreign_code,
                    ))
                })
            })
            .await
            .unwrap();
        let facts = outcome.0;
        assert_eq!(facts.product_id, PRODUCT);
        assert_eq!(facts.object_key, "products/product-1/image-1.png");
        assert_eq!(facts.thumbnail_key, "products/product-1/image-1.thumb.webp");
        assert_eq!(facts.mime_type, "image/png");
        assert_eq!(facts.sha256, "sha-1");
        assert_eq!(facts.thumbnail_checksum_sha256, "thumb-sha-1");
        assert_eq!(facts.attachment_source_id, "source-1");
        assert_eq!(facts.attachment_link_id, "link-1");
        assert_eq!(facts.attachment_set_id, "set-1");
        assert_eq!(outcome.1, Some("POS_IMAGE_UNAVAILABLE"));
        assert_eq!(outcome.2, Some("POS_IMAGE_UNAVAILABLE"));
        assert_eq!(outcome.3, Some("POS_IMAGE_UNAVAILABLE"));
        assert_eq!(outcome.4, Some("POS_IMAGE_UNAVAILABLE"));
    })
    .await;
}
