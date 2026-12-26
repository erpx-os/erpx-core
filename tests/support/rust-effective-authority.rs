use erpx_identity_access_server::public::effective_authority::{
    HoldingWorkAuthorizer, WorkAuthorizationRequest,
};
use erpx_identity_access_server::public::work_context::{
    ExpectedWorkSelection, HoldingWorkspaceRequest,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, HoldingOrigin, SecretDigest,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, Clock, CompanyId, HoldingId, TimestampMillis,
};
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};
pub fn holding_registry()
-> Arc<erpx_identity_access_server::public::account_holding_bindings::ConfiguredHoldingRegistry> {
    use erpx_identity_access_server::public::account_holding_bindings::{
        ConfiguredAccountHolding, ConfiguredHoldingRegistry,
    };
    Arc::new(
        ConfiguredHoldingRegistry::new(
            &policy(),
            vec![ConfiguredAccountHolding {
                holding_id: HoldingId::new("h001").unwrap(),
                slug: "acme".into(),
                write_binding: "HOLDING_H001_DB".into(),
                read_binding: "HOLDING_H001_READ_DB".into(),
                files_binding: "HOLDING_H001_FILES".into(),
            }],
        )
        .unwrap(),
    )
}
pub fn policy() -> AccountPolicy {
    AccountPolicy {
        account_origin: "https://account.example.test".into(),
        account_host: "account.example.test".into(),
        environment: "development".into(),
        require_email_verification: true,
        holdings: vec![HoldingOrigin {
            origin: "https://acme.example.test".into(),
            host: "acme.example.test".into(),
            audience: "holding:development:h001:acme.example.test".into(),
        }],
        products: vec![],
    }
}
pub const NOW: i64 = 1800000000000;
pub struct MutableClock(pub AtomicI64);
impl Clock for MutableClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0.load(Ordering::SeqCst))
    }
}
pub fn proof() -> DeviceProof {
    DeviceProof {
        active: Some(
            SecretDigest::new(
                "6d52e312a2f6d8cbaa8ab6209f32a7db4929e0e5ca57d2ba8ca91bf586283319".to_owned(),
            )
            .unwrap(),
        ),
        ..Default::default()
    }
}
pub fn input() -> HoldingWorkspaceRequest {
    HoldingWorkspaceRequest {
        company_id: CompanyId::new("company").unwrap(),
        branch_slug: None,
        department_slug: None,
        expected: Some(ExpectedWorkSelection {
            revision: 7,
            assignment_id: AssignmentId::new("grant").unwrap(),
            assignment_version: 3,
        }),
        mutation: true,
    }
}
pub fn access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: "finance.write".into(),
        module: Some("finance".into()),
        destination: "finance/journals".into(),
        api: true,
    }
}
/// The migration root is repository-level, but this helper is `#[path]`-included
/// into test crates whose owning packages sit at different depths, so
/// `CARGO_MANIFEST_DIR` is not a fixed number of levels below the root: it is two
/// levels for `platform/composition` and three for `modules/<owner>/server`. Walk
/// up instead and require exactly one ancestor to own the track directories, so a
/// wrong-depth join cannot silently resolve to a nonexistent migration root and
/// surface as MIGRATION_ROOT_UNAVAILABLE deep inside a suite.
fn migration_root() -> std::path::PathBuf {
    let mut found = Vec::new();
    let mut dir = Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf());
    while let Some(current) = dir {
        if current.join("migrations/postgres/control").is_dir() {
            found.push(current.join("migrations/postgres"));
        }
        dir = current.parent().map(std::path::Path::to_path_buf);
    }
    assert_eq!(
        found.len(),
        1,
        "expected exactly one ancestor of {} owning migrations/postgres, found {}",
        env!("CARGO_MANIFEST_DIR"),
        found.len()
    );
    found.remove(0)
}

pub async fn setup(
    control: &DatabasePool,
    holding: &DatabasePool,
) -> (Arc<HoldingWorkAuthorizer>, Arc<MutableClock>) {
    setup_with_permissions(
        control,
        holding,
        &["finance.read", "finance.write", "module.finance.read"],
    )
    .await
}

pub async fn setup_with_permissions(
    control: &DatabasePool,
    holding: &DatabasePool,
    permissions: &[&str],
) -> (Arc<HoldingWorkAuthorizer>, Arc<MutableClock>) {
    let root = migration_root();
    for (pool, track) in [
        (control, MigrationTrack::Control),
        (holding, MigrationTrack::HoldingWrite),
    ] {
        let migrations = load_migrations(&root, track).await.unwrap();
        migrate_database(pool, track, &migrations).await.unwrap();
    }
    sqlx::query("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES('user','Synthetic','user@example.test',1,$1,$1)").bind(NOW).execute(control.raw()).await.unwrap();
    for (id, digest) in [
        (
            "parent",
            "081c0ab7caa9ae727bdc66a867e4208c9cd88e95ebe515285f1c80d6b53fe773",
        ),
        (
            "session",
            "6d52e312a2f6d8cbaa8ab6209f32a7db4929e0e5ca57d2ba8ca91bf586283319",
        ),
    ] {
        sqlx::query("INSERT INTO session(id,\"userId\",token,\"expiresAt\",\"createdAt\",\"updatedAt\") VALUES($1,'user',$2,to_timestamp(($3::bigint+7200000)::double precision/1000)::text,to_timestamp($3::double precision/1000)::text,to_timestamp($3::double precision/1000)::text)").bind(id).bind(digest).bind(NOW).execute(control.raw()).await.unwrap();
    }
    sqlx::query("INSERT INTO sso_session_bindings(session_id,audience,environment,parent_session_id,authenticated_at,absolute_expires_at) VALUES('parent','account','development',NULL,$1,$2),('session','holding:development:h001:acme.example.test','development','parent',$1,$2)").bind(NOW).bind(NOW+7200000).execute(control.raw()).await.unwrap();
    sqlx::query("INSERT INTO account_device_browsers(id,active_session_id,revision,updated_at) VALUES('browser','parent',1,$1)").bind(NOW).execute(control.raw()).await.unwrap();
    sqlx::query("INSERT INTO account_device_accounts(session_id,browser_id,handle) VALUES('parent','browser','saved-parent')").execute(control.raw()).await.unwrap();
    sqlx::raw_sql("CREATE TABLE native_owner_effects(id text PRIMARY KEY); INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company','company','acme','Acme',NULL,'company',NULL,'active'),('branch','branch','north','North','company','company','branch','active'); INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_native_authority','Native authority',false,1,'active')").execute(holding.raw()).await.unwrap();
    sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_native_authority',1,$1,'[]','[\"holding\",\"branch\",\"department\"]','fixture',0)")
        .bind(sqlx::types::Json(permissions))
        .execute(holding.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('grant','user','custom_native_authority','[\"finance\"]','company',$1,$2,3,'holding')").bind(NOW-1000).bind(NOW+3600000).execute(holding.raw()).await.unwrap();
    sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES('session','user','company','grant',3,7,$1,$2)").bind(NOW+3600000).bind(NOW).execute(holding.raw()).await.unwrap();
    let clock = Arc::new(MutableClock(AtomicI64::new(NOW)));
    let policy = policy();
    sqlx::query("INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES('h001','acme','Synthetic','HOLDING_H001_DB','HOLDING_H001_READ_DB','HOLDING_H001_FILES','active')").execute(control.raw()).await.unwrap();
    (
        Arc::new(
            HoldingWorkAuthorizer::new(
                control.clone(),
                holding.clone(),
                HoldingId::new("h001").unwrap(),
                policy,
                clock.clone(),
                holding_registry(),
            )
            .unwrap(),
        ),
        clock,
    )
}
