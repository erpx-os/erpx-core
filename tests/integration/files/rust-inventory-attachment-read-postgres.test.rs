//! Leased-PostgreSQL custody legs L1-L8 for the inventory attachment read
//! wrapper (`with_inventory_attachment_content_read`), transcribed from
//! `inventory-transit.test.ts:615-619` and `inventory-lot-serial.test.ts:295-306`.
//! The wrapper is driven directly through its public surface inside a fresh
//! owned unit per read; test-side ports bind the existing owner primitives
//! (queued-command lock, purchase tail, denial witness image, deferred
//! flush, Files private source/audits) on the caller's connection. The
//! reader-current port re-executes the retained `RD_ATTACHMENT_CURRENT_*`
//! scope SQL; the sealed selected-authority binding is the separate
//! composition-mounting lane. Bytes are counted at the verified store,
//! mirroring the TS `arrayBuffer()` consumption point: a missing object
//! fails before consumption, exactly like a null `FileStore.get`.
#![allow(dead_code)]

use erpx_commercial_server::public::purchase_command_boundary::lock_company_purchase_advisory_sources;
use erpx_files_server::public::attachment_content::{
    AttachmentContentAuthority, AttachmentContentRead, ContentFacts, ContentVariant,
    PgContentPorts, ReadContent, read_attachment_content,
};
use erpx_files_server::public::canonical_original::OriginalByteStore;
use erpx_finance_server::public::finance_deferred_effects::flush_finance_deferred_effects;
use erpx_identity_access_server::public::private_file_denial::{
    PrivateFileDenialActor, SQL_PRIVATE_FILE_DENIAL_IMAGE, witness_hash, witness_image_required,
};
use erpx_identity_access_server::public::queued_command_lock::lock_queued_command_authority;
use erpx_inventory_server::public::attachment_read::{
    AttachmentCommerceImage, AttachmentDeniedReadAudit, AttachmentReadActor,
    AttachmentReadAuthority, AttachmentReadOutcome, AttachmentReadRoute, AttachmentReadSource,
    AttachmentScopeArg, InventoryAttachmentReadPorts, attachment_current_kind,
    attachment_current_scope_args, attachment_file_read_changed,
    with_inventory_attachment_content_read,
};
use erpx_inventory_server::public::native_command::read_statement as inventory_read_statement;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PgWorkFuture,
    TransactionOptions, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, PgConnection, Row};
use std::collections::HashMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

#[path = "../../support/rust-postgres.rs"]
mod fixture;

type Err = PgTransactionError<BusinessError>;

const COMPANY: &str = "company";
const BRANCH: &str = "branch-1";
const USER: &str = "inv-user-1";
const ASSIGNMENT: &str = "inv-assign-1";
const SESSION: &str = "inv-session-1";
const NOW: i64 = 1_800_000_000_000;
const FAR: i64 = 9_007_199_254_740_991;

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut n = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            n += 1;
            out.push('$');
            out.push_str(&n.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn checksum(body: &[u8]) -> String {
    hex::encode(Sha256::digest(body))
}

#[derive(Clone, Default)]
struct Store {
    map: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    consumed: Arc<AtomicUsize>,
}

impl Store {
    fn put(&self, key: &str, body: &[u8]) {
        self.map.lock().unwrap().insert(key.to_owned(), body.to_vec());
    }
    fn delete(&self, key: &str) {
        self.map.lock().unwrap().remove(key);
    }
    fn consumed(&self) -> usize {
        self.consumed.load(Ordering::SeqCst)
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILE_UNAVAILABLE",
        "The private file is temporarily unavailable.",
    )
}

impl OriginalByteStore for Store {
    async fn read_verified(
        &self,
        key: &str,
        size: usize,
        checksum: &str,
        limit: usize,
    ) -> Result<Vec<u8>, BusinessError> {
        let bytes = self.map.lock().unwrap().get(key).cloned();
        let Some(bytes) = bytes else {
            return Err(unavailable());
        };
        self.consumed.fetch_add(1, Ordering::SeqCst);
        if bytes.len() != size || bytes.len() > limit || checksum_of(&bytes) != checksum {
            return Err(unavailable());
        }
        Ok(bytes)
    }
}

fn checksum_of(body: &[u8]) -> String {
    checksum(body)
}

/// Test-side Files policy shared by the inner reader authority and the
/// wrapper authorize callback: current assignment, set-branch scope, and
/// the enforced purchased-package gate (active or draining retained
/// evidence reads).
#[derive(Clone)]
struct Policy {
    branch: Option<String>,
    package: &'static str,
}

impl Policy {
    async fn authorize_set(&self, c: &mut PgConnection, set_id: &str) -> Result<(), Err> {
        let row = sqlx::query(
            "SELECT revoked_at,version FROM assignments WHERE id=$1 AND company_id=$2 AND user_id=$3",
        )
        .bind(ASSIGNMENT)
        .bind(COMPANY)
        .bind(USER)
        .fetch_optional(&mut *c)
        .await?;
        let current = row.is_some_and(|row| {
            row.get::<Option<i64>, _>("revoked_at").is_none()
                && row.get::<i64, _>("version") == 3
        });
        if !current {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_TARGET_NOT_FOUND",
                "The file owner is unavailable.",
            )
            .into());
        }
        let set_branch: Option<String> =
            sqlx::query_scalar("SELECT branch_id FROM attachment_sets WHERE id=$1")
                .bind(set_id)
                .fetch_optional(&mut *c)
                .await?
                .flatten();
        if let Some(set_branch) = set_branch.as_deref()
            && self.branch.as_deref() != Some(set_branch)
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ATTACHMENT_SCOPE_FORBIDDEN",
                "The current assignment cannot read this file's record.",
            )
            .into());
        }
        let granted: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM company_package_grants WHERE company_id=$1 AND package_id=$2 \
             AND state IN ('active','draining') AND starts_at<=$3 \
             AND (ends_at IS NULL OR ends_at>$3)",
        )
        .bind(COMPANY)
        .bind(self.package)
        .bind(NOW)
        .fetch_one(&mut *c)
        .await?;
        if granted == 0 {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
                "This document requires purchased access or retained history.",
            )
            .into());
        }
        Ok(())
    }
}

impl AttachmentContentAuthority for Policy {
    fn authorize<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a ContentFacts,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { self.authorize_set(c, &facts.set_id).await })
    }
}

async fn lock(c: &mut PgConnection, sql: &str) -> Result<(), Err> {
    sqlx::query(AssertSqlSafe(numbered(sql)))
        .execute(&mut *c)
        .await?;
    Ok(())
}

async fn scalar2(
    c: &mut PgConnection,
    sql: &str,
    first: &str,
    second: &str,
) -> Result<Option<String>, Err> {
    Ok(sqlx::query_scalar(AssertSqlSafe(numbered(sql)))
        .bind(first)
        .bind(second)
        .fetch_optional(&mut *c)
        .await?
        .flatten())
}

struct Ports;

fn owned(link: Option<&str>, joined: Option<&str>) -> bool {
    match (link, joined) {
        (None, None) => true,
        (Some(l), Some(a)) => l == a,
        _ => false,
    }
}

const PRIVATE_SOURCE_SQL: &str = r#"
SELECT s.id set_id,s.target_type,s.target_id,s.purpose_key,s.component_kind,s.component_ref,
       l.attachment_id source_id,a.id source_row_id,
       jsonb_build_object('link',to_jsonb(l),'set',to_jsonb(s),'source',to_jsonb(a),
          'intent',to_jsonb(u),'scans',(SELECT jsonb_agg(to_jsonb(scan) ORDER BY scan.id)
              FROM attachment_scan_attempts scan WHERE scan.attachment_id=a.id))::text witness
FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id
LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id
LEFT JOIN upload_intents u ON u.id=coalesce(l.upload_intent_id,a.upload_id)
     AND u.company_id=s.company_id
WHERE l.id=$1 AND s.company_id=$2
"#;

const DENIED_SQL: &str = "
SELECT event.id,event.reason,to_jsonb(event)::text witness
         FROM attachment_access_events event
         JOIN attachment_links link ON link.id=event.link_id AND link.attachment_id=event.attachment_id
         JOIN attachment_sets native_set ON native_set.id=link.set_id AND native_set.company_id=event.company_id
         WHERE event.company_id=$1 AND event.actor_id=$2 AND event.link_id=$3
           AND event.outcome='denied' AND event.variant IN ('original','preview')
         ORDER BY event.id";

impl InventoryAttachmentReadPorts for Ports {
    fn lock_package_settlement_sources<'a>(
        &'a self,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            lock(
                c,
                "LOCK TABLE company_package_grants IN SHARE ROW EXCLUSIVE MODE",
            )
            .await
        })
    }

    fn lock_dependent_read_sources<'a>(
        &'a self,
        c: &'a mut PgConnection,
        _actor: &'a AttachmentReadActor,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            for kind in [
                "commerce_lock_inventory_attachment_sources",
                "commerce_lock_quality_sources",
            ] {
                let sql = erpx_commerce_server::public::native_commerce_lock_sql::lock_plan(kind)
                    .expect("registered commerce lock kind");
                lock(c, sql).await?;
            }
            lock(
                c,
                "LOCK TABLE inventory_quality_holds,inventory_quality_disposition_events,\
                 inventory_counts,inventory_count_lines,inventory_count_lot_lines IN SHARE MODE",
            )
            .await?;
            let finance = erpx_finance_server::public::native_finance_lock_sql::lock_statement(
                "finance_lock_inventory_attachment_sre",
            )
            .expect("registered finance lock kind");
            lock(c, finance.sql).await?;
            let files = erpx_files_server::public::native_files_lock_sql::lock_plan(
                "files_lock_private_read_sources",
            )
            .expect("registered files lock kind");
            lock(c, files).await?;
            lock(c, "LOCK TABLE iam_permissions IN SHARE MODE").await
        })
    }

    fn lock_queued_command_authority<'a>(
        &'a self,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { lock_queued_command_authority(c).await })
    }

    fn lock_scheduled_feature_sources<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }

    fn lock_company_purchase_reads_tail<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let company = CompanyId::new(company_id)?;
            lock_company_purchase_advisory_sources(c, &company).await
        })
    }

    fn read_source<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        link_id: &'a str,
    ) -> PgWorkFuture<'a, Option<AttachmentReadSource>, BusinessError> {
        Box::pin(async move {
            let row = sqlx::query(AssertSqlSafe(PRIVATE_SOURCE_SQL))
                .bind(link_id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await?;
            let Some(row) = row else { return Ok(None) };
            let source_id: Option<String> = row.get("source_id");
            let joined_id: Option<String> = row.get("source_row_id");
            if !owned(source_id.as_deref(), joined_id.as_deref()) {
                return Ok(None);
            }
            Ok(Some(AttachmentReadSource {
                set_id: row.try_get("set_id")?,
                target_type: row.try_get("target_type")?,
                target_id: row.try_get("target_id")?,
                purpose_key: row.try_get("purpose_key")?,
                component_kind: row.try_get("component_kind")?,
                component_ref: row.try_get("component_ref")?,
                witness: row.try_get("witness")?,
            }))
        })
    }

    fn denied_read_audits<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentReadActor,
        link_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<AttachmentDeniedReadAudit>, BusinessError> {
        Box::pin(async move {
            let rows = sqlx::query(AssertSqlSafe(DENIED_SQL))
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(link_id)
                .fetch_all(&mut *c)
                .await?;
            Ok(rows
                .into_iter()
                .map(|row| AttachmentDeniedReadAudit {
                    id: row.get("id"),
                    reason: row
                        .get::<Option<String>, _>("reason")
                        .unwrap_or_default(),
                    witness: row.get("witness"),
                })
                .collect())
        })
    }

    fn require_reader_current<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentReadActor,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let kind = attachment_current_kind(actor);
            let statement = inventory_read_statement(kind)
                .ok_or_else(|| Err::from(attachment_file_read_changed()))?;
            let mut query = sqlx::query(AssertSqlSafe(numbered(statement.sql)))
                .bind(&actor.company_id)
                .bind(actor.branch_id.as_deref())
                .bind(actor.department_id.as_deref());
            for arg in attachment_current_scope_args(actor) {
                query = match arg {
                    AttachmentScopeArg::Text(value) => query.bind(value),
                    AttachmentScopeArg::Int(value) => query.bind(value),
                    AttachmentScopeArg::BigInt(value) => query.bind(value),
                };
            }
            if query.fetch_optional(&mut *c).await?.is_some() {
                Ok(())
            } else {
                Err(attachment_file_read_changed().into())
            }
        })
    }

    fn denial_authority_witness<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentReadActor,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            let denial = PrivateFileDenialActor {
                company_id: actor.company_id.clone(),
                user_id: actor.user_id.clone(),
                assignment_id: actor.assignment_id.clone(),
                role: actor.role.clone(),
                session_id: actor.authority.as_ref().map(|a| a.session_id.clone()),
            };
            let image: String =
                sqlx::query_scalar(AssertSqlSafe(SQL_PRIVATE_FILE_DENIAL_IMAGE))
                    .bind(&denial.company_id)
                    .bind(&denial.user_id)
                    .bind(&denial.assignment_id)
                    .bind(&denial.role)
                    .bind(&denial.session_id)
                    .fetch_one(&mut *c)
                    .await
                    .map_err(|_| Err::from(witness_image_required()))?;
            if image.is_empty() {
                return Err(witness_image_required().into());
            }
            Ok(Some(witness_hash(&denial, &image)))
        })
    }

    fn commerce_source_image<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentReadActor,
        warehouse_ids: &'a [String],
        product_ids: &'a [String],
        receipt_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, AttachmentCommerceImage, BusinessError> {
        Box::pin(async move {
            let company = actor.company_id.as_str();
            let warehouses_json = serde_json::to_string(warehouse_ids).unwrap();
            let products_json = serde_json::to_string(product_ids).unwrap();
            let warehouses_sql =
                erpx_commerce_server::public::native_commerce_read_sql::read_statement(
                    "commerce_rd_inventory_attachment_warehouses",
                )
                .expect("registered commerce warehouse image")
                .sql;
            let warehouses = scalar2(c, warehouses_sql, company, &warehouses_json).await?;
            let products_sql =
                erpx_commerce_server::public::native_commerce_read_sql::read_statement(
                    "commerce_rd_inventory_attachment_products",
                )
                .expect("registered commerce product image")
                .sql;
            let products = scalar2(c, products_sql, company, &products_json).await?;
            let stock_sql =
                erpx_commerce_server::public::native_commerce_read_sql::read_statement(
                    "commerce_rd_inventory_attachment_stock",
                )
                .expect("registered commerce stock image")
                .sql;
            let stock = sqlx::query_scalar::<_, Option<String>>(AssertSqlSafe(numbered(stock_sql)))
                .bind(company)
                .bind(&warehouses_json)
                .bind(&products_json)
                .fetch_optional(&mut *c)
                .await?
                .flatten();
            let (receipt_image, journal_id) = match receipt_id {
                Some(receipt) => {
                    let receipt_sql =
                        erpx_commerce_server::public::native_commerce_read_sql::read_statement(
                            "commerce_rd_inventory_attachment_receipt",
                        )
                        .expect("registered commerce receipt image")
                        .sql;
                    let row = sqlx::query(AssertSqlSafe(numbered(receipt_sql)))
                        .bind(company)
                        .bind(receipt)
                        .fetch_optional(&mut *c)
                        .await?;
                    match row {
                        Some(row) => (
                            row.get::<Option<String>, _>("image"),
                            row.get::<Option<String>, _>("journal_id"),
                        ),
                        None => (None, None),
                    }
                }
                None => (None, None),
            };
            Ok(AttachmentCommerceImage {
                image: serde_json::json!([warehouses, products, stock, receipt_image])
                    .to_string(),
                journal_id,
            })
        })
    }

    fn finance_source_image<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        journal_ids: &'a [String],
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            let sql = erpx_finance_server::public::native_finance_read::read_statement(
                "finance_rd_inventory_attachment_image",
            )
            .expect("registered finance inventory image")
            .sql;
            let journals = serde_json::to_string(journal_ids).unwrap();
            scalar2(c, sql, company_id, &journals).await
        })
    }

    fn flush_finance_deferred_effects<'a>(
        &'a self,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { flush_finance_deferred_effects(c).await })
    }
}

fn actor(branch: Option<&str>) -> AttachmentReadActor {
    AttachmentReadActor {
        company_id: COMPANY.into(),
        branch_id: branch.map(str::to_owned),
        department_id: None,
        user_id: USER.into(),
        assignment_id: ASSIGNMENT.into(),
        role: "inv_operator".into(),
        authority: Some(AttachmentReadAuthority {
            session_id: SESSION.into(),
            revision: 7,
            assignment_version: 3,
        }),
        queued_assignment_version: None,
        role_revision: Some(1),
        identity_version: None,
        emergency_until: None,
        hr_appointment_version: None,
    }
}


async fn read_inner<'a>(
    c: &'a mut PgConnection,
    policy: Policy,
    store: Store,
    company: String,
    user: String,
    link: String,
) -> Result<AttachmentContentRead, Err> {
    let ports = PgContentPorts::new(policy);
    read_attachment_content(
        c,
        &ports,
        &store,
        ReadContent {
            company_id: &company,
            user_id: &user,
            link_id: &link,
            variant: ContentVariant::Original,
            now: NOW,
        },
    )
    .await
}

async fn authorize_inner<'a>(
    c: &'a mut PgConnection,
    policy: Policy,
    _source: &'a AttachmentReadSource,
) -> Result<(), Err> {
    let set_id = _source.set_id.clone();
    policy.authorize_set(c, &set_id).await
}

type ReadReply = Result<Result<Vec<u8>, BusinessError>, Err>;

async fn run(
    pool: &DatabasePool,
    actor: &AttachmentReadActor,
    policy: &Policy,
    store: &Store,
    link: &str,
    selected: &AttachmentReadRoute,
    fresh: bool,
) -> ReadReply {
    let actor = actor.clone();
    let policy = policy.clone();
    let store = store.clone();
    let link = link.to_owned();
    let selected = selected.clone();
    PgUnitOfWork::new(pool.clone())
        .run_once::<Result<Vec<u8>, BusinessError>, BusinessError, _>(TransactionOptions::default(), move |c| {
            let actor = actor.clone();
            let policy = policy.clone();
            let store = store.clone();
            let link = link.clone();
            let selected = selected.clone();
            Box::pin(async move {
                let read: Box<
                    dyn for<'a> FnOnce(
                        &'a mut PgConnection,
                    ) -> PgWorkFuture<'a, AttachmentContentRead, BusinessError>
                    + Send,
                > = Box::new({
                    let read_policy = policy.clone();
                    let read_store = store.clone();
                    let read_company = actor.company_id.clone();
                    let read_user = actor.user_id.clone();
                    let read_link = link.clone();
                    move |c| {
                        Box::pin(read_inner(
                            c,
                            read_policy.clone(),
                            read_store.clone(),
                            read_company.clone(),
                            read_user.clone(),
                            read_link.clone(),
                        ))
                    }
                });
                let authorize: Box<
                    dyn for<'a> FnOnce(
                        &'a mut PgConnection,
                        &'a AttachmentReadSource,
                    ) -> PgWorkFuture<'a, (), BusinessError>
                    + Send,
                > = Box::new({
                    let authorize_policy = policy.clone();
                    move |c, source| {
                        Box::pin(authorize_inner(c, authorize_policy.clone(), source))
                    }
                });
                match with_inventory_attachment_content_read(
                    c, &Ports, fresh, &actor, &link, &selected, read, authorize,
                )
                .await
                {
                    Ok(AttachmentReadOutcome::Read(reply)) => Ok(Ok(reply.body)),
                    Ok(AttachmentReadOutcome::Denied(error)) => Ok(Err(error)),
                    Err(error) => Err(error),
                }
            })
        })
        .await
}

async fn migrate(pool: &DatabasePool) {
    let migrations = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
        MigrationTrack::HoldingWrite,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

async fn seed_common(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active');\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('branch-1','branch','north','North','company','company','branch-1','active');\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','inv_operator','Inventory operator',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','inv_operator',1,'[\"inventory.read\",\"inventory.prepare\",\"inventory.write\",\"module.inventory.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('inv-assign-1','inv-user-1','inv_operator','[\"inventory\"]','company',0,9007199254740991,3,'holding');\
         INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES('inv-session-1','inv-user-1','company','inv-assign-1',3,7,9007199254740991,0);\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart','company','Primary','THB','inv-user-1',0,0);\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,created_at,updated_at) VALUES('inventory-account','company','chart','105','Inventory','asset','THB',0,0);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES('wh-source','company','branch-1','W-SRC','Traceable warehouse','active',1),('wh-target','company','branch-1','W-TGT','Transit destination','active',1);\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) VALUES('prod-1','company','SKU-INV-1','Private counted stock','pcs',1000,0,'active',1),('prod-lot','company','SKU-INV-LOT','Zero balance retained lot product','pcs',1000,0,'active',1)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn grant(pool: &DatabasePool, package: &str, state: &str, version: i64, tag: &str) {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
         VALUES('company',$1,1,$2,0,NULL,$3,'Synthetic inventory custody purchase','test:inventory-custody',$4) \
         ON CONFLICT (company_id,package_id) DO UPDATE SET state=EXCLUDED.state,version=EXCLUDED.version,reason=EXCLUDED.reason,evidence=EXCLUDED.evidence,updated_at=EXCLUDED.updated_at",
    )
    .bind(package)
    .bind(state)
    .bind(version)
    .bind(NOW)
    .execute(&mut *tx)
    .await
    .unwrap();
    let after = serde_json::json!({
        "companyId": COMPANY, "packageId": package, "packageVersion": 1, "state": state,
        "startsAt": 0, "endsAt": None::<i64>, "version": version,
        "reason": "Synthetic inventory custody purchase", "evidence": "test:inventory-custody",
    })
    .to_string();
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         VALUES($1,'company',$2,'inv-user-1','synthetic-request',NULL,$3::jsonb,$4)",
    )
    .bind(format!("evt-{tag}"))
    .bind(package)
    .bind(after)
    .bind(NOW)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

struct FileSpec {
    prefix: &'static str,
    target_type: &'static str,
    target_id: &'static str,
    purpose: &'static str,
    kind: &'static str,
    component_ref: Option<&'static str>,
    version: i64,
}

async fn seed_file(
    pool: &DatabasePool,
    store: &Store,
    spec: &FileSpec,
    body: &[u8],
) -> (String, String, String, AttachmentReadRoute) {
    let created = NOW - 10_000;
    let object = format!("origin/{}", spec.prefix);
    store.put(&object, body);
    let upload = format!("upload-{}", spec.prefix);
    let attachment = format!("source-{}", spec.prefix);
    let set = format!("set-{}", spec.prefix);
    let link = format!("link-{}", spec.prefix);
    sqlx::query("INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,revision,status,created_by,expires_at,created_at,updated_at,company_id) VALUES($1,'asset',$2,$3,'evidence.pdf','application/pdf',$4,$4,$5,$6,1,'uploaded',$7,$8,$9,$9,$10)")
        .bind(&upload)
        .bind(spec.target_id)
        .bind(spec.purpose)
        .bind(body.len() as i64)
        .bind(checksum(body))
        .bind(format!("staging/{}", spec.prefix))
        .bind(USER)
        .bind(created + 3_600_000)
        .bind(created)
        .bind(COMPANY)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at,preview_object_key,preview_media_type,preview_checksum_sha256,preview_bytes,legal_hold) VALUES($1,$2,'asset',$3,$4,$5,1,'evidence.pdf','application/pdf',$6,$7,$8,$9,$10,'application/pdf','available',$9,$9,$11,'image/webp',$7,$12,1)")
        .bind(&attachment)
        .bind(&upload)
        .bind(spec.target_id)
        .bind(spec.purpose)
        .bind(&object)
        .bind(body.len() as i64)
        .bind(checksum(body))
        .bind(USER)
        .bind(created)
        .bind(COMPANY)
        .bind(format!("preview/{}", spec.prefix))
        .bind((body.len() * 2) as i64)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,bound_at,bound_command_id,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,1,'restricted','{}',1,10,'bound',$10,$11,$12,$13,$13)")
        .bind(&set)
        .bind(COMPANY)
        .bind(BRANCH)
        .bind(spec.target_type)
        .bind(spec.target_id)
        .bind(spec.kind)
        .bind(spec.component_ref)
        .bind(spec.purpose)
        .bind(spec.version)
        .bind(created + 5)
        .bind(format!("bind-{}", spec.prefix))
        .bind(USER)
        .bind(created)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO attachment_links(id,set_id,attachment_id,state,binding_type,binding_id,bound_at,created_by,created_at,expires_at) VALUES($1,$2,$3,'bound','record',$4,$5,$6,$7,$8)")
        .bind(&link)
        .bind(&set)
        .bind(&attachment)
        .bind(format!("record-{}", spec.prefix))
        .bind(created + 5)
        .bind(USER)
        .bind(created)
        .bind(created + 3_600_000)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,scanner_engine,scanner_signature,scanner_definition_at,completed_at,created_at) VALUES($1,$2,1,'clean','clamd','Signature',$3,$3,$4)")
        .bind(format!("scan-{}", spec.prefix))
        .bind(&attachment)
        .bind(created + 1)
        .bind(created)
        .execute(pool.raw())
        .await
        .unwrap();
    let route = AttachmentReadRoute {
        set_id: set.clone(),
        target_type: spec.target_type.into(),
        target_id: spec.target_id.into(),
        purpose_key: spec.purpose.into(),
        component_kind: spec.kind.into(),
        component_ref: spec.component_ref.map(str::to_owned),
    };
    (set, link, attachment, route)
}

async fn drift(pool: &DatabasePool, name: &str, link: &str, effect: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE FUNCTION {name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN {effect};RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER {name} AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.link_id='{link}' AND NEW.outcome='allowed') EXECUTE FUNCTION {name}()"
    )))
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn undrift(pool: &DatabasePool, name: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "DROP TRIGGER {name} ON attachment_access_events;DROP FUNCTION {name}()"
    )))
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn audits(pool: &DatabasePool, link: &str, outcome: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM attachment_access_events WHERE link_id=$1 AND outcome=$2",
    )
    .bind(link)
    .bind(outcome)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn scalar_text(pool: &DatabasePool, sql: &'static str, bind: &str) -> Option<String> {
    sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

fn expect_business(reply: &ReadReply, code: &str) {
    match reply {
        Err(PgTransactionError::Business(error)) => assert_eq!(error.code, code, "{reply:?}"),
        _ => panic!("expected Err Business {code}, got {reply:?}"),
    }
}

fn expect_denied(reply: &ReadReply, code: &str) -> BusinessError {
    match reply {
        Ok(Err(error)) => {
            assert_eq!(error.code, code, "{reply:?}");
            error.clone()
        }
        _ => panic!("expected committed denial {code}, got {reply:?}"),
    }
}

fn expect_bytes(reply: &ReadReply, body: &[u8]) {
    match reply {
        Ok(Ok(bytes)) => assert_eq!(bytes.as_slice(), body),
        _ => panic!("expected bytes, got {reply:?}"),
    }
}

#[tokio::test]
async fn transit_custody_read_postgres() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        seed_common(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,submitted_at,posted_at,created_at,updated_at,delivery_mode,arrival_due_date) VALUES('transfer-1','company','wh-source','wh-target','branch-1','branch-1',1,1,'TR-1','2026-09-02','Replenishment with separate transport custody','posted',3,3000,'inv-user-1','inv-user-1','inv-user-1',0,0,0,0,'transit','2026-09-04');\
             INSERT INTO inventory_transfer_lines(id,transfer_id,product_id,product_version,description,unit,quantity_milli,value_minor,source_quantity_milli,source_value_minor,source_version,ordinal) VALUES('transfer-line-1','transfer-1','prod-1',1,'Synthetic line','pcs',3000,3000,3000,3000,1,1);\
             INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at) VALUES('transit-1','transfer-1','company','wh-source','wh-target','branch-1','branch-1','in_transit','2026-09-04','THB','chart','inventory-account','inv-user-1','inv-user-1',1,0,0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let store = Store::default();
        let transit_body: Vec<u8> = b"Original inventory_transit carrier private evidence".to_vec();
        let stock_body: Vec<u8> = b"Original stock_transfer carrier private evidence".to_vec();
        let inv_body: Vec<u8> = b"Original inventory_transfer carrier private evidence".to_vec();
        let (_, transit_link, transit_attachment, transit_route) = seed_file(
            &pool,
            &store,
            &FileSpec {
                prefix: "transit",
                target_type: "inventory_transit",
                target_id: "transit-1",
                purpose: "dispatch_evidence",
                kind: "action",
                component_ref: Some("dispatch"),
                version: 1,
            },
            &transit_body,
        )
        .await;
        let (_, stock_link, _, stock_route) = seed_file(
            &pool,
            &store,
            &FileSpec {
                prefix: "stock-transfer",
                target_type: "stock_transfer",
                target_id: "transfer-1",
                purpose: "dispatch_evidence",
                kind: "action",
                component_ref: Some("dispatch"),
                version: 3,
            },
            &stock_body,
        )
        .await;
        let (_, inv_link, _, inv_route) = seed_file(
            &pool,
            &store,
            &FileSpec {
                prefix: "inv-transfer",
                target_type: "inventory_transfer",
                target_id: "transfer-1",
                purpose: "dispatch_evidence",
                kind: "action",
                component_ref: Some("dispatch"),
                version: 3,
            },
            &inv_body,
        )
        .await;
        grant(&pool, "supply", "active", 1, "supply-active").await;
        grant(&pool, "supply", "draining", 2, "supply-draining").await;
        let happy = actor(Some(BRANCH));
        let policy = Policy {
            branch: Some(BRANCH.into()),
            package: "supply",
        };

        let reply = run(&pool, &happy, &policy, &store, &transit_link, &transit_route, true).await;
        expect_bytes(&reply, &transit_body);
        assert_eq!(store.consumed(), 1);

        let nested = run(&pool, &happy, &policy, &store, &transit_link, &transit_route, false).await;
        expect_business(&nested, "INVENTORY_FILE_READ_TRANSACTION_REQUIRED");
        assert_eq!(store.consumed(), 1);

        for (name, effect, code) in [
            (
                "inv_transit_fault_transfer",
                "UPDATE inventory_transfers SET reason=reason||' unexpected source edit' WHERE id='transfer-1'",
                "INVENTORY_FILE_READ_CHANGED",
            ),
            (
                "inv_transit_fault_transit",
                "UPDATE inventory_transit SET due_date='2026-12-31' WHERE id='transit-1'",
                "INVENTORY_FILE_READ_CHANGED",
            ),
            (
                "inv_transit_fault_warehouse",
                "UPDATE commerce_warehouses SET name=name||' unexpected source edit' WHERE id='wh-target'",
                "INVENTORY_FILE_READ_CHANGED",
            ),
            (
                "inv_transit_fault_iam",
                "UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='inv-assign-1'",
                "ATTACHMENT_FILE_READ_CHANGED",
            ),
        ] {
            drift(&pool, name, &transit_link, effect).await;
            let reply = run(&pool, &happy, &policy, &store, &transit_link, &transit_route, true).await;
            undrift(&pool, name).await;
            expect_business(&reply, code);
            assert_eq!(
                scalar_text(&pool, "SELECT reason FROM inventory_transfers WHERE id=$1", "transfer-1").await.as_deref(),
                Some("Replenishment with separate transport custody"),
                "{name}"
            );
            assert_eq!(
                scalar_text(&pool, "SELECT due_date::text FROM inventory_transit WHERE id=$1", "transit-1").await.as_deref(),
                Some("2026-09-04"),
                "{name}"
            );
            assert_eq!(
                scalar_text(&pool, "SELECT name FROM commerce_warehouses WHERE id=$1", "wh-target").await.as_deref(),
                Some("Transit destination"),
                "{name}"
            );
            let assignment: (Option<i64>, i64) = sqlx::query_as(
                "SELECT revoked_at,version FROM assignments WHERE id=$1",
            )
            .bind(ASSIGNMENT)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(assignment, (None, 3), "{name}");
        }
        assert_eq!(store.consumed(), 5);
        assert_eq!(audits(&pool, &transit_link, "allowed").await, 1);

        let reply = run(&pool, &happy, &policy, &store, &transit_link, &transit_route, true).await;
        expect_bytes(&reply, &transit_body);
        assert_eq!(store.consumed(), 6);

        let unrelated = actor(Some("unrelated-receiving-branch"));
        let unrelated_policy = Policy {
            branch: Some("unrelated-receiving-branch".into()),
            package: "supply",
        };
        let denied = run(&pool, &unrelated, &unrelated_policy, &store, &transit_link, &transit_route, true).await;
        let error = expect_denied(&denied, "ATTACHMENT_SCOPE_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(store.consumed(), 6);
        assert_eq!(audits(&pool, &transit_link, "denied").await, 1);
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT reason FROM attachment_access_events WHERE link_id=$1 AND outcome='denied'",
                &transit_link,
            )
            .await
            .as_deref(),
            Some("ATTACHMENT_SCOPE_FORBIDDEN")
        );

        let reply = run(&pool, &happy, &policy, &store, &stock_link, &stock_route, true).await;
        expect_bytes(&reply, &stock_body);
        let reply = run(&pool, &happy, &policy, &store, &inv_link, &inv_route, true).await;
        expect_bytes(&reply, &inv_body);
        assert_eq!(store.consumed(), 8);
        assert_eq!(audits(&pool, &stock_link, "allowed").await, 1);
        assert_eq!(audits(&pool, &inv_link, "allowed").await, 1);

        let held: (i64, Option<i64>) =
            sqlx::query_as("SELECT legal_hold,revoked_at FROM attachments WHERE id=$1")
                .bind(&transit_attachment)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(held, (1, None));
        let packages: Vec<String> = sqlx::query_scalar(
            "SELECT package_id FROM company_package_grants WHERE company_id=$1 ORDER BY package_id",
        )
        .bind(COMPANY)
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(packages, ["supply"]);
    })
    .await;
}

#[tokio::test]
async fn count_custody_read_postgres() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        seed_common(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,version,created_by,prepared_by,created_at,updated_at) VALUES('count-1','company','branch-1','wh-source','C-1','2026-09-03','Original private physical count source','submitted',1,'inv-user-1','inv-user-1',0,0),('count-2','company','branch-1','wh-source','C-2','2026-09-03','Original private physical count source','submitted',1,'inv-user-1','inv-user-1',0,0);\
             INSERT INTO inventory_count_lines(id,count_id,product_id,product_version,description,unit,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,ordinal) VALUES('count-line-1','count-1','prod-1',1,'Synthetic line','pcs',1000,1000,1,1000,1000,1),('count-line-2','count-2','prod-1',1,'Synthetic line','pcs',1000,1000,1,1000,1000,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let store = Store::default();
        let count_body: Vec<u8> = b"Retained stock_count exact private bytes".to_vec();
        let inv_body: Vec<u8> = b"Retained inventory_stock_count exact private bytes".to_vec();
        let (_, count_link, count_attachment, count_route) = seed_file(
            &pool,
            &store,
            &FileSpec {
                prefix: "count",
                target_type: "stock_count",
                target_id: "count-1",
                purpose: "count_evidence",
                kind: "action",
                component_ref: Some("count"),
                version: 1,
            },
            &count_body,
        )
        .await;
        let (_, inv_link, _, inv_route) = seed_file(
            &pool,
            &store,
            &FileSpec {
                prefix: "inv-count",
                target_type: "inventory_stock_count",
                target_id: "count-2",
                purpose: "count_evidence",
                kind: "action",
                component_ref: Some("count"),
                version: 1,
            },
            &inv_body,
        )
        .await;
        let happy = actor(Some(BRANCH));
        let policy = Policy {
            branch: Some(BRANCH.into()),
            package: "supply",
        };

        let denied = run(&pool, &happy, &policy, &store, &count_link, &count_route, true).await;
        expect_denied(&denied, "PACKAGE_REQUIRED");
        assert_eq!(store.consumed(), 0);

        grant(&pool, "supply", "active", 1, "count-supply-active").await;
        grant(&pool, "supply", "draining", 2, "count-supply-draining").await;

        let reply = run(&pool, &happy, &policy, &store, &count_link, &count_route, true).await;
        expect_bytes(&reply, &count_body);
        assert_eq!(store.consumed(), 1);

        let nested = run(&pool, &happy, &policy, &store, &count_link, &count_route, false).await;
        expect_business(&nested, "INVENTORY_FILE_READ_TRANSACTION_REQUIRED");
        assert_eq!(store.consumed(), 1);

        let before: (String, i64) =
            sqlx::query_as("SELECT reason,version FROM inventory_counts WHERE id=$1")
                .bind("count-1")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        for (name, effect, code) in [
            (
                "inv_count_fault_count",
                "UPDATE inventory_counts SET reason=reason||' unexpected source edit' WHERE id='count-1'",
                "INVENTORY_FILE_READ_CHANGED",
            ),
            (
                "inv_count_fault_warehouse",
                "UPDATE commerce_warehouses SET name=name||' unexpected source edit' WHERE id='wh-source'",
                "INVENTORY_FILE_READ_CHANGED",
            ),
            (
                "inv_count_fault_product",
                "UPDATE commerce_products SET name=name||' unexpected source edit' WHERE id='prod-1'",
                "INVENTORY_FILE_READ_CHANGED",
            ),
            (
                "inv_count_fault_iam",
                "UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='inv-assign-1'",
                "ATTACHMENT_FILE_READ_CHANGED",
            ),
        ] {
            drift(&pool, name, &count_link, effect).await;
            let reply = run(&pool, &happy, &policy, &store, &count_link, &count_route, true).await;
            undrift(&pool, name).await;
            expect_business(&reply, code);
            let after: (String, i64) =
                sqlx::query_as("SELECT reason,version FROM inventory_counts WHERE id=$1")
                    .bind("count-1")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap();
            assert_eq!(after, before, "{name}");
        }
        assert_eq!(store.consumed(), 5);
        assert_eq!(audits(&pool, &count_link, "allowed").await, 1);

        let reply = run(&pool, &happy, &policy, &store, &count_link, &count_route, true).await;
        expect_bytes(&reply, &count_body);
        assert_eq!(store.consumed(), 6);

        store.delete("origin/count");
        let denied_before = audits(&pool, &count_link, "denied").await;
        let denied = run(&pool, &happy, &policy, &store, &count_link, &count_route, true).await;
        let error = expect_denied(&denied, "FILE_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.consumed(), 6);
        assert_eq!(audits(&pool, &count_link, "denied").await, denied_before + 1);
        let unavailable_denials: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM attachment_access_events WHERE link_id=$1 AND outcome='denied' AND reason='FILE_UNAVAILABLE'",
        )
        .bind(&count_link)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(unavailable_denials, 1);

        let reply = run(&pool, &happy, &policy, &store, &inv_link, &inv_route, true).await;
        expect_bytes(&reply, &inv_body);
        assert_eq!(store.consumed(), 7);

        let held: i64 = sqlx::query_scalar("SELECT legal_hold FROM attachments WHERE id=$1")
            .bind(&count_attachment)
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(held, 1);
        let packages: Vec<String> = sqlx::query_scalar(
            "SELECT package_id FROM company_package_grants WHERE company_id=$1 ORDER BY package_id",
        )
        .bind(COMPANY)
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(packages, ["supply"]);
    })
    .await;
}

#[tokio::test]
async fn lot_custody_read_postgres() {
    fixture::with_database(3, |pool| async move {
        migrate(&pool).await;
        seed_common(&pool).await;
        sqlx::query(
            "INSERT INTO inventory_lots(id,company_id,product_id,tracking_mode,lot_code,created_by,created_at) VALUES('lot-1','company','prod-lot','lot','LOT-1','inv-user-1',0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let store = Store::default();
        let body: Vec<u8> = b"Original retained neutral lot certificate".to_vec();
        let (_, link, attachment, route) = seed_file(
            &pool,
            &store,
            &FileSpec {
                prefix: "lot",
                target_type: "inventory_lot",
                target_id: "lot-1",
                purpose: "coa",
                kind: "record",
                component_ref: None,
                version: 1,
            },
            &body,
        )
        .await;
        let happy = actor(Some(BRANCH));
        let policy = Policy {
            branch: Some(BRANCH.into()),
            package: "sales",
        };

        let denied = run(&pool, &happy, &policy, &store, &link, &route, true).await;
        expect_denied(&denied, "PACKAGE_REQUIRED");
        assert_eq!(store.consumed(), 0);

        grant(&pool, "sales", "active", 1, "sales-active").await;
        let reply = run(&pool, &happy, &policy, &store, &link, &route, true).await;
        expect_bytes(&reply, &body);
        assert_eq!(store.consumed(), 1);

        grant(&pool, "sales", "draining", 2, "sales-draining").await;
        let reply = run(&pool, &happy, &policy, &store, &link, &route, true).await;
        expect_bytes(&reply, &body);
        assert_eq!(store.consumed(), 2);

        drift(
            &pool,
            "inv_lot_fault_expiry",
            &link,
            "UPDATE inventory_lots SET expiry_date='2036-01-01' WHERE id='lot-1'",
        )
        .await;
        let reply = run(&pool, &happy, &policy, &store, &link, &route, true).await;
        undrift(&pool, "inv_lot_fault_expiry").await;
        expect_business(&reply, "INVENTORY_FILE_READ_CHANGED");
        assert_eq!(store.consumed(), 3);
        let expiry: Option<String> =
            sqlx::query_scalar("SELECT expiry_date::text FROM inventory_lots WHERE id=$1")
                .bind("lot-1")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(expiry, None);
        let balances: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM inventory_lot_balances WHERE lot_id=$1",
        )
        .bind("lot-1")
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(balances, 0);
        let moves: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM inventory_lot_moves WHERE lot_id=$1",
        )
        .bind("lot-1")
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(moves, 0);

        sqlx::query("UPDATE assignments SET revoked_at=1,version=version+1 WHERE id=$1")
            .bind(ASSIGNMENT)
            .execute(pool.raw())
            .await
            .unwrap();
        let denied = run(&pool, &happy, &policy, &store, &link, &route, true).await;
        let error = expect_denied(&denied, "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(store.consumed(), 3);
        let not_found_denials: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM attachment_access_events WHERE link_id=$1 AND outcome='denied' AND reason='ATTACHMENT_TARGET_NOT_FOUND'",
        )
        .bind(&link)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(not_found_denials, 1);
        let held: (i64, Option<i64>) =
            sqlx::query_as("SELECT legal_hold,revoked_at FROM attachments WHERE id=$1")
                .bind(&attachment)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(held, (1, None));
        let packages: Vec<String> = sqlx::query_scalar(
            "SELECT package_id FROM company_package_grants WHERE company_id=$1 ORDER BY package_id",
        )
        .bind(COMPANY)
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(packages, ["sales"]);
    })
    .await;
}
