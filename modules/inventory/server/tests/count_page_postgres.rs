//! Real-Postgres proof for the native stock-counts page read
//! (`read_count_page_pg`, W192): the page SQL, cursor seek binds and
//! `createListPageReader` shaping were unit/HTTP-fake only and never
//! ran against live Postgres.
//!
//! Each case runs on a leased `erpx_dev_rust_*` Holding database
//! migrated with the HoldingWrite track and seeded with a chart /
//! settings / warehouse chain plus 35 draft counts in branch-1 (page
//! size is 30), one posted count and one branch-2 count, so forward
//! and backward cursors, branch scoping and the `q`/`status`
//! filters are all exercised against the retained page statement.
//! The enforced case also seeds a current `warehouse_manager`
//! assignment (the real `require_count_current` gate runs) and an
//! active `supply` package grant (the enforced predicate's
//! non-initial branch).
//!
//! Self-skip: when `ERPX_TEST_ADMIN_URL` is absent each test
//! returns immediately without touching the leased-database
//! fixture (which panics without the admin URL).

#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_inventory_server::public::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess,
};
use erpx_inventory_server::public::native_count_reads::{
    CountPage, CountPageQuery, PAGE_SIZE, decode_page_cursor, encode_page_cursor, page_scope_hash,
    read_count_page_pg,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgWorkFuture, load_migrations,
    migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::PgConnection;
use std::collections::BTreeMap;

const FAR_FUTURE: i64 = 9_007_199_254_740_991;
const NOW: i64 = 1_700_000_000_000;
const SEEDED_COUNTS: i64 = 35;

fn admin_url_absent() -> bool {
    std::env::var("ERPX_TEST_ADMIN_URL").map_or(true, |value| value.trim().is_empty())
}

/// True when the leased-database fixture cannot run; tests print
/// and return cleanly in that case.
fn skip_without_admin_url() -> bool {
    if admin_url_absent() {
        eprintln!("skipping count_page_postgres: ERPX_TEST_ADMIN_URL absent");
        return true;
    }
    false
}

/// Purchase facts double: grants history on every requested
/// capability, or denies all of them when `granted` is false.
struct PurchaseFacts {
    granted: bool,
}

impl InventoryPurchaseAccessPort for PurchaseFacts {
    fn purchased_accesses<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        capabilities: &'a [&'a str],
        _mode: InventoryEnforcementMode,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccess>, BusinessError> {
        let granted = self.granted;
        Box::pin(async move {
            if !granted {
                return Ok(BTreeMap::new());
            }
            Ok(capabilities
                .iter()
                .map(|capability| {
                    (
                        (*capability).to_owned(),
                        InventoryPurchasedAccess {
                            new_work: true,
                            settle_existing: true,
                            history: true,
                        },
                    )
                })
                .collect())
        })
    }
}

fn actor() -> InventoryFlowActor {
    InventoryFlowActor {
        user_id: "warehouse-user".into(),
        assignment_id: "assignment-count-reader".into(),
        role: "warehouse_manager".into(),
        company_id: "company-1".into(),
        branch_id: Some("branch-1".into()),
        department_id: None,
        has_inventory_read: true,
    }
}

fn ids(page: &CountPage) -> Vec<String> {
    page.items
        .iter()
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .collect()
}

/// Expected draft ids in retained DESC `(page_key, id)` order.
fn expected_ids(range: std::ops::RangeInclusive<i64>) -> Vec<String> {
    range
        .rev()
        .map(|index| format!("count-{index:02}"))
        .collect()
}

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
    let mut c = pool.raw().begin().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id)VALUES('company-1','company','company-1','Company','company-1');\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id)VALUES\
           ('branch-1','branch','branch-1','Branch','company-1','company-1','branch-1'),\
           ('branch-2','branch','branch-2','Second branch','company-1','company-1','branch-2');\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at)VALUES('chart-1','company-1','Primary','THB','maker',0,0);\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,created_at,updated_at,status)VALUES\
           ('acct-inventory','company-1','chart-1','100','Inventory','asset','THB',0,0,'active');\
         INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id)VALUES('company-1','chart-1','THB','acct-inventory','acct-inventory','acct-inventory','acct-inventory','acct-inventory','acct-inventory','acct-inventory','acct-inventory','acct-inventory');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status)VALUES\
           ('warehouse-1','company-1','branch-1','W1','Main warehouse','active'),\
           ('warehouse-2','company-1','branch-2','W2','Second warehouse','active');",
    )
    .execute(&mut *c)
    .await
    .unwrap();
    // Active supply grant: the enforced page predicate's ELSE branch
    // for ordinary (non-initial-physical) counts.
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)\
         VALUES('company-1','supply',1,'active',0,$1,1,'Fixture purchase','Fixture evidence',$2)",
    )
    .bind(FAR_FUTURE)
    .bind(NOW)
    .execute(&mut *c)
    .await
    .unwrap();
    // The grant audit trigger requires the matching event row in
    // the same transaction.
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)\
         SELECT 'grant-'||package_id,'company-1',package_id,'fixture-a','fixture-hash',NULL,\
           jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 \
         FROM company_package_grants WHERE company_id='company-1' AND package_id='supply'",
    )
    .bind(NOW)
    .execute(&mut *c)
    .await
    .unwrap();
    // Current branch assignment for the enforced scope gate.
    sqlx::query(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,source,scope_kind)\
         VALUES('assignment-count-reader','warehouse-user','warehouse_manager','[]','company-1','branch-1',0,$1,'manual','holding')",
    )
    .bind(FAR_FUTURE)
    .execute(&mut *c)
    .await
    .unwrap();
    // 35 draft counts with same-width 13-digit updated_at values so
    // the retained text page_key ordering matches numeric order.
    for index in 1..=SEEDED_COUNTS {
        let stamp = NOW + index * 1000;
        sqlx::query(
            "INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,version,net_value_minor,created_by,prepared_by,created_at,updated_at)\
             VALUES($1,'company-1','branch-1','warehouse-1',$2,'2026-01-10','Cycle count','draft',1,0,'maker','maker',$3,$4)",
        )
        .bind(format!("count-{index:02}"))
        .bind(format!("CNT-{index:02}"))
        .bind(stamp)
        .bind(stamp)
        .execute(&mut *c)
        .await
        .unwrap();
    }
    // One posted count and one branch-2 count, both newer than
    // every draft: only the filters may surface or hide them.
    for (id, number, branch, warehouse, stamp) in [
        (
            "count-posted",
            "CNT-POSTED",
            "branch-1",
            "warehouse-1",
            NOW + 100_000,
        ),
        (
            "count-branch-2",
            "CNT-B2",
            "branch-2",
            "warehouse-2",
            NOW + 200_000,
        ),
    ] {
        sqlx::query(
            "INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,version,net_value_minor,created_by,prepared_by,created_at,updated_at)\
             VALUES($1,'company-1',$2,$3,$4,'2026-01-10','Cycle count',$5,1,0,'maker','maker',$6,$6)",
        )
        .bind(id)
        .bind(branch)
        .bind(warehouse)
        .bind(number)
        .bind(if id == "count-posted" { "posted" } else { "draft" })
        .bind(stamp)
        .execute(&mut *c)
        .await
        .unwrap();
    }
    c.commit().await.unwrap();
}

async fn page(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    query: &CountPageQuery,
    mode: InventoryEnforcementMode,
    facts: &dyn InventoryPurchaseAccessPort,
) -> CountPage {
    read_count_page_pg(
        connection,
        actor,
        query,
        mode,
        true,
        TimestampMillis::new(NOW),
        facts,
    )
    .await
    .expect("page read must succeed on seeded rows")
}

/// Forward pagination over the 36 seeded branch-1 counts (35
/// drafts plus the newer posted count the empty status filter
/// admits): page 1 is full with a next cursor, page 2 is the
/// short tail with only a previous cursor. Returns both pages
/// for backward checks.
async fn assert_forward_pages(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    mode: InventoryEnforcementMode,
    facts: &dyn InventoryPurchaseAccessPort,
) -> (CountPage, CountPage) {
    let first = page(connection, actor, &CountPageQuery::default(), mode, facts).await;
    assert_eq!(first.items.len(), PAGE_SIZE);
    let mut expected_first = vec!["count-posted".to_owned()];
    expected_first.extend(expected_ids(7..=SEEDED_COUNTS));
    assert_eq!(ids(&first), expected_first);
    assert!(first.has_more);
    assert_eq!(first.previous_cursor, None);
    let next_cursor = first.next_cursor.clone().expect("full first page");
    let scope = page_scope_hash("company-1", Some("branch-1"), "", "");
    let decoded = decode_page_cursor(Some(&next_cursor), &scope)
        .unwrap()
        .expect("next cursor decodes in scope");
    assert_eq!(decoded.id, "count-07");
    assert_eq!(decoded.key, (NOW + 7_000).to_string());
    assert!(!decoded.reverse);

    let second = page(
        connection,
        actor,
        &CountPageQuery {
            cursor: Some(next_cursor),
            ..CountPageQuery::default()
        },
        mode,
        facts,
    )
    .await;
    assert_eq!(
        ids(&second),
        expected_ids(1..=SEEDED_COUNTS - PAGE_SIZE as i64 + 1)
    );
    assert!(!second.has_more);
    assert_eq!(second.next_cursor, None);
    let previous_cursor = second.previous_cursor.clone().expect("tail page");
    let decoded = decode_page_cursor(Some(&previous_cursor), &scope)
        .unwrap()
        .expect("previous cursor decodes in scope");
    assert_eq!(decoded.id, "count-06");
    assert!(decoded.reverse);
    (first, second)
}

#[tokio::test]
async fn count_page_pg_cursor_semantics_on_live_postgres() {
    if skip_without_admin_url() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let reader = actor();
        // Disabled admits with no purchase facts at all, so the
        // denied facts double proves the plain page variant runs
        // on the retained SQL alone.
        let facts = PurchaseFacts { granted: false };
        let (first, second) = assert_forward_pages(
            &mut connection,
            &reader,
            InventoryEnforcementMode::Disabled,
            &facts,
        )
        .await;

        // Joined projections ride every item.
        assert_eq!(first.items[0]["warehouse_name"], "Main warehouse");
        assert_eq!(first.items[0]["currency"], "THB");
        assert_eq!(first.items[0]["number"], "CNT-POSTED");
        assert_eq!(first.items[1]["number"], "CNT-35");
        assert_eq!(
            first.items[1]["page_key"],
            (NOW + SEEDED_COUNTS * 1000).to_string()
        );

        // Backward cursor from the tail page returns page 1 in
        // DESC order and re-mints the identical next cursor.
        let back = page(
            &mut connection,
            &reader,
            &CountPageQuery {
                cursor: second.previous_cursor.clone(),
                ..CountPageQuery::default()
            },
            InventoryEnforcementMode::Disabled,
            &facts,
        )
        .await;
        assert_eq!(ids(&back), ids(&first));
        assert_eq!(back.previous_cursor, None);
        assert_eq!(back.next_cursor, first.next_cursor);
        assert!(back.has_more);

        // Status filter narrows the listing to the posted count.
        let posted = page(
            &mut connection,
            &reader,
            &CountPageQuery {
                status: "posted".into(),
                ..CountPageQuery::default()
            },
            InventoryEnforcementMode::Disabled,
            &facts,
        )
        .await;
        assert_eq!(ids(&posted), ["count-posted"]);
        assert!(!posted.has_more);
        assert_eq!(posted.previous_cursor, None);

        // Free-text filter matches the count number.
        let searched = page(
            &mut connection,
            &reader,
            &CountPageQuery {
                q: "CNT-07".into(),
                ..CountPageQuery::default()
            },
            InventoryEnforcementMode::Disabled,
            &facts,
        )
        .await;
        assert_eq!(ids(&searched), ["count-07"]);

        // Malformed and foreign-scope cursors fail closed with the
        // retained INVALID_CURSOR code after the gates.
        for cursor in [
            "not!base64url".to_owned(),
            encode_page_cursor(
                "x",
                "count-1",
                false,
                &page_scope_hash("company-1", Some("branch-1"), "other", ""),
            )
            .unwrap(),
        ] {
            let error = read_count_page_pg(
                &mut connection,
                &reader,
                &CountPageQuery {
                    cursor: Some(cursor),
                    ..CountPageQuery::default()
                },
                InventoryEnforcementMode::Disabled,
                true,
                TimestampMillis::new(NOW),
                &facts,
            )
            .await
            .expect_err("bad cursor must fail closed");
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "INVALID_CURSOR");
                }
                PgTransactionError::Persistence(error) => {
                    panic!("expected business INVALID_CURSOR, got persistence {error:?}")
                }
            }
        }

        // The readable gate still denies a permission-less actor.
        let mut denied_actor = actor();
        denied_actor.has_inventory_read = false;
        let error = read_count_page_pg(
            &mut connection,
            &denied_actor,
            &CountPageQuery::default(),
            InventoryEnforcementMode::Disabled,
            true,
            TimestampMillis::new(NOW),
            &facts,
        )
        .await
        .expect_err("permission-less actor must fail closed");
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "INVENTORY_SCOPE_REQUIRED");
            }
            PgTransactionError::Persistence(error) => {
                panic!("expected business scope denial, got persistence {error:?}")
            }
        }
    })
    .await;
}

#[tokio::test]
async fn count_page_pg_enforced_current_with_supply_grant() {
    if skip_without_admin_url() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        // Enforced runs the real current-assignment SQL gate and
        // the enforced_current page predicate (supply grant).
        let facts = PurchaseFacts { granted: true };
        assert_forward_pages(
            &mut connection,
            &actor(),
            InventoryEnforcementMode::Enforced,
            &facts,
        )
        .await;
    })
    .await;
}
