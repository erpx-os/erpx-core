//! PostgreSQL execution for `PgPosImageStore` (the POS-owned database facts
//! behind `PosImageStorePort`): catalog version/branch reads, prior-image
//! probe, product-image insert and the bound image-source read. Runs on an
//! isolated migrated database when `ERPX_TEST_ADMIN_URL` is present and
//! skips cleanly without it, like `tests/support/rust-postgres.rs` callers.
use erpx_platform_runtime_server::public::postgres::{
    load_migrations, migrate_database, MigrationTrack,
};
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use erpx_pos_server::public::commands::PosActor;
use erpx_pos_server::public::images::{
    save_pos_product_image, PgPosImageStore, PosImageStorePort, ProductImageRow,
};
use sqlx::{postgres::PgConnectOptions, AssertSqlSafe, Connection, PgConnection};
use std::str::FromStr;

const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

async fn seed(connection: &mut PgConnection) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES('company','company','company','Company',NULL,'company',NULL,'active',1),('branch','branch','branch','Branch',NULL,'company',NULL,'active',1);\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor) VALUES('product','company','SKU-1','Product',100);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('warehouse','company','branch','WH','Warehouse');\
         INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode) VALUES('register','company','branch','warehouse','Retail','retail');\
         INSERT INTO pos_catalog(product_id,company_id) VALUES('product','company');\
         INSERT INTO pos_register_catalog(register_id,product_id) VALUES('register','product');\
         INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) VALUES('upload-1','product','product','product_image','p.png','image/png',10,'stage-1','ready','user-1',9999999999,1,1),('upload-2','product','product','product_image','q.png','image/png',10,'stage-2','ready','user-1',9999999999,1,1);\
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,source_state) VALUES('source-1','upload-1','product','product','product_image','obj-1',1,'p.png','image/png',10,'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa','user-1',1,'company','available');\
         INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at,bound_at,bound_command_id) VALUES('set-1','company','product','product','record','image-1','product_image',1,1,'internal','{}','bound','user-1',1,1,1,'command-1');\
         INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id) VALUES('link-1','set-1','source-1','bound','user-1',1,9999999999,1,'record_document','product');\
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,source_state) VALUES('source-2','upload-2','product','product','product_image','obj-2',1,'q.png','image/png',10,'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb','user-1',1,'company','available');\
         INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at) VALUES('set-2','company','product','product','record','image-2','product_image',1,1,'internal','{}','draft','user-1',1,1);\
         INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) VALUES('link-2','set-2','source-2','draft','user-1',1,9999999999);\
         INSERT INTO pos_product_images(id,company_id,product_id,object_key,thumbnail_key,sha256,width,height,mime_type,source,metadata_json,created_by,created_at,attachment_source_id,attachment_link_id,attachment_set_id,thumbnail_checksum_sha256) VALUES('image-2','company','product','obj-2','thumb-2','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',10,10,'image/png','upload','{}','user-1',1,'source-2','link-2','set-2','dddd');",
    )
    .execute(connection)
    .await
    .expect("seed must apply on migrated schema");
}

#[test]
fn pg_image_store_executes_on_postgres() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping pg_image_store: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    sqlx::test_block_on(async move {
        let admin_url = std::env::var("ERPX_TEST_ADMIN_URL").unwrap();
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert_eq!(admin_options.get_port(), 5432);
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let mut admin = PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        use std::sync::atomic::{AtomicU64, Ordering};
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
        let name = format!("erpx_dev_rust_pos_images_{token}");
        let lease = format!("erpx-rust-test:{token}");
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
        let owned = admin_options.clone().database(&name);
        let mut connection = PgConnection::connect_with(&owned).await.unwrap();
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(
            &erpx_platform_runtime_server::public::postgres::connect_pool(
                &erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_options(
                    owned,
                )
                .unwrap(),
                erpx_platform_runtime_server::public::postgres::PoolLimits {
                    max_connections: 2,
                    acquire_timeout: std::time::Duration::from_secs(5),
                },
            )
            .await
            .unwrap(),
            MigrationTrack::HoldingWrite,
            &files,
        )
        .await
        .unwrap();
        seed(&mut connection).await;

        let company = CompanyId::new("company").unwrap();
        let mut actor = PosActor::system(HoldingId::new("h001").unwrap(), company.clone());
        actor.permissions.push("pos.configure".into());
        let mut tx = connection.begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let mut store = PgPosImageStore::new(&mut tx);

        assert_eq!(
            store.catalog_version(&company, "product").await.unwrap(),
            Some(1)
        );
        assert_eq!(
            store.catalog_version(&company, "missing").await.unwrap(),
            None
        );
        let foreign = CompanyId::new("foreign").unwrap();
        assert_eq!(
            store.catalog_version(&foreign, "product").await.unwrap(),
            None
        );
        assert!(store
            .catalog_in_branch(&company, "branch", "product")
            .await
            .unwrap());
        assert!(!store
            .catalog_in_branch(&company, "other", "product")
            .await
            .unwrap());
        assert_eq!(
            store
                .prior_image_source_id(&company, "product", "image-1")
                .await
                .unwrap(),
            None
        );

        let row = ProductImageRow {
            image_id: "image-1".into(),
            product_id: "product".into(),
            object_key: Some("obj-1".into()),
            thumbnail_key: "thumb-1".into(),
            sha256: SHA.into(),
            width: 10,
            height: 10,
            mime: "image/png".into(),
            source: "upload".into(),
            metadata_json: "{}".into(),
            created_by: "user-1".into(),
            created_at: 1,
            attachment_source_id: "source-1".into(),
            attachment_link_id: "link-1".into(),
            attachment_set_id: "set-1".into(),
            thumbnail_checksum_sha256: Some("cccc".into()),
        };
        store.write_product_image(&actor, &row).await.unwrap();
        // ON CONFLICT(id) DO NOTHING: a replay insert leaves the row intact.
        store.write_product_image(&actor, &row).await.unwrap();
        assert_eq!(
            store
                .prior_image_source_id(&company, "product", "image-1")
                .await
                .unwrap(),
            Some("source-1".into())
        );

        let source = store.require_image_source(&actor, "image-1").await.unwrap();
        assert_eq!(source.product_id, "product");
        assert_eq!(source.object_key, "obj-1");
        assert_eq!(source.thumbnail_key, "thumb-1");
        assert_eq!(source.mime_type, "image/png");
        assert_eq!(source.attachment_source_id, "source-1");
        assert_eq!(source.attachment_link_id, "link-1");
        assert_eq!(source.attachment_set_id, "set-1");

        let missing = store
            .require_image_source(&actor, "nope")
            .await
            .unwrap_err();
        assert_eq!(missing.code, "POS_IMAGE_UNAVAILABLE");
        assert_eq!(
            missing.kind,
            erpx_platform_shared_server::public::FailureKind::NotFound
        );

        // Draft set/link: bound-state fence with the TS message.
        let draft = store
            .require_image_source(&actor, "image-2")
            .await
            .unwrap_err();
        assert_eq!(draft.code, "POS_IMAGE_UNAVAILABLE");
        assert!(
            draft.message.contains("no current bound File Source"),
            "{draft:?}"
        );

        // The application save path still fails closed on the unbound
        // files methods inherited from the trait defaults.
        let saved = save_pos_product_image(
            &mut store,
            &actor,
            erpx_platform_shared_server::public::TimestampMillis::new(1_800_000_000_000),
            "product",
            b"\x89PNG\r\n\x1a\n1234",
            "image/png",
            "upload",
            "command-key-0001",
            Some(1),
            "{}",
        )
        .await
        .unwrap_err();
        assert_eq!(saved.code, "POS_IMAGE_STORE_UNAVAILABLE");

        drop(store);
        tx.rollback().await.unwrap();
        connection.close().await.unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();
        admin.close().await.unwrap();
    });
}
