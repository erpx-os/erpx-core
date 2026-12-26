//! Same-transaction frozen-vs-native parity for the Assets field-service reference
//! and package-obligation read tail (`G4 / retire.assets.read-tail-r26`).
//!
//! The TypeScript readers are retired; their statements are frozen byte-exact
//! below and pinned to the registered owner-local native plans. Each frozen
//! statement and the matching plan run on ONE freshly opened transaction over
//! the same fixture rows, including an uncommitted write. Both result
//! projections must match. Nothing commits; cross-owner sources and the owner
//! lock/guard authority stay retained.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_assets_server::public::native_read as plans;
use erpx_assets_server::public::{bind, ReadScope};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

/// Cross-owner and cutover-guard TypeScript authority, read at compile time.
const TS_PKG: &str = include_str!("../../../modules/assets/server/src/adapters/package-obligations.ts");
const TS_PROBE: &str = include_str!("../../../modules/assets/server/src/adapters/record-purchases.ts");
const TS_PLACEMENTS: &str = include_str!("../../../modules/organization/server/src/adapters/talent-settlement-sources.ts");
const TS_FINANCIAL: &str = include_str!("../../../modules/finance/server/src/adapters/assets-settlement-sources.ts");
const TS_REFS: &str = include_str!("../../../modules/maintenance/server/src/adapters/asset-settlement-refs.ts");
const TS_CONSUMPTIONS: &str = include_str!("../../../modules/inventory/server/src/adapters/maintenance-settlement-sources.ts");

// Verbatim fragments from the cross-owner TypeScript source adapters. Macros
// (not named consts) let `concat!` compose the byte-exact live statements.
macro_rules! placements {
    () => {
        "SELECT id,company_id,branch_id,kind,status FROM organization_nodes"
    };
}
macro_rules! financial {
    () => {
        "SELECT id,company_id,status,currency,cost_minor,residual_minor,accumulated_depreciation_minor,activation_journal_id,version FROM finance_assets"
    };
}
macro_rules! links {
    () => {
        "SELECT * FROM operational_asset_finance_links"
    };
}
macro_rules! consumptions {
    () => {
        "SELECT * FROM operational_inventory_consumptions WHERE source_kind='maintenance'"
    };
}
macro_rules! preventive {
    () => {
        "SELECT company_id,asset_id FROM maintenance_preventive_plans"
    };
}
macro_rules! parts {
    () => {
        concat!(
            "SELECT consumption.company_id,work.asset_id FROM (",
            consumptions!(),
            ") consumption LEFT JOIN maintenance_work_orders work ON work.id=consumption.source_id AND work.company_id=consumption.company_id"
        )
    };
}
macro_rules! asset_sources {
    () => {
        concat!(
            "SELECT asset.*,COALESCE(EXISTS(SELECT 1 FROM (",
            placements!(),
            ") branch WHERE branch.id=asset.branch_id AND branch.company_id=asset.company_id AND branch.kind IN ('branch','headquarters')) AND (asset.department_id IS NULL OR EXISTS(SELECT 1 FROM (",
            placements!(),
            ") department WHERE department.id=asset.department_id AND department.company_id=asset.company_id AND department.branch_id=asset.branch_id AND department.kind='department')),false) source_valid FROM operational_assets asset"
        )
    };
}

// Frozen native literals, byte-identical to the retired TypeScript statements.
const FROZEN_FS_ROWS: &str =
    "SELECT id,company_id,branch_id,department_id,lifecycle_status,warranty_end,version FROM operational_assets WHERE company_id=?";
const FROZEN_FS_IMAGE: &str =
    "SELECT to_jsonb(source)::text image FROM operational_assets source WHERE source.id=? AND source.company_id=?";
/// Retired TypeScript clock scalar, now owner-planned on the native read route.
const FROZEN_PACKAGE_CLOCK: &str =
    "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms";

macro_rules! obligations {
    ($refs:expr) => {
        concat!(
            "WITH scope AS(SELECT ?::text company_id,?::boolean is_base),assets AS MATERIALIZED(SELECT asset.* FROM (",
            asset_sources!(),
            ") asset,scope WHERE asset.company_id=scope.company_id AND (scope.is_base OR EXISTS(SELECT 1 FROM (",
            $refs,
            ") source WHERE source.asset_id=asset.id AND source.company_id=asset.company_id)))\n SELECT 'asset' kind,asset.id,asset.version,asset.lifecycle_status state,NOT asset.source_valid OR (SELECT is_base FROM scope) AND (asset.lifecycle_status IN ('maintenance','retirement_pending') OR asset.cost_minor>0 AND NOT EXISTS(SELECT 1 FROM (",
            financial!(),
            ") financial JOIN (",
            links!(),
            ") link ON link.asset_id=asset.id AND link.finance_asset_id=financial.id WHERE financial.id=asset.finance_asset_id AND financial.company_id=asset.company_id AND financial.currency=asset.currency AND financial.cost_minor=asset.cost_minor AND link.cost_minor=asset.cost_minor AND link.currency=asset.currency AND link.asset_version<=asset.version AND link.finance_asset_version<=financial.version AND financial.activation_journal_id IS NOT NULL AND (asset.lifecycle_status='retired' AND financial.status='retired' OR asset.lifecycle_status<>'retired' AND financial.status='in_service'))) FROM assets asset\n UNION ALL SELECT 'asset-link',link.id,link.asset_version,'ambiguous-source',true FROM (",
            links!(),
            ") link JOIN assets asset ON asset.id=link.asset_id LEFT JOIN (",
            financial!(),
            ") financial ON financial.id=link.finance_asset_id AND financial.company_id=asset.company_id WHERE financial.id IS NULL OR link.currency<>asset.currency OR link.cost_minor<>asset.cost_minor OR financial.cost_minor<>link.cost_minor OR financial.currency<>link.currency OR link.asset_version>asset.version OR link.finance_asset_version>financial.version\n ORDER BY kind,id"
        )
    };
}
const FROZEN_OBLIGATIONS_BASE: &str = obligations!(parts!());
const FROZEN_OBLIGATIONS_PREVENTIVE: &str = obligations!(preventive!());
const FROZEN_OBLIGATIONS_PARTS: &str = obligations!(parts!());

const DDL: &str = "\
CREATE TABLE operational_assets(id text primary key,company_id text not null,branch_id text,department_id text,lifecycle_status text,warranty_end text,version bigint,code text,name text,cost_minor bigint,currency text,finance_asset_id text);\
CREATE TABLE operational_asset_finance_links(id text primary key,asset_id text,finance_asset_id text,cost_minor bigint,currency text,asset_version bigint,finance_asset_version bigint);\
CREATE TABLE organization_nodes(id text primary key,company_id text,branch_id text,kind text,status text);\
CREATE TABLE finance_assets(id text primary key,company_id text,status text,currency text,cost_minor bigint,residual_minor bigint,accumulated_depreciation_minor bigint,activation_journal_id text,version bigint);\
CREATE TABLE maintenance_preventive_plans(id text primary key,company_id text,asset_id text);\
CREATE TABLE maintenance_work_orders(id text primary key,company_id text,asset_id text);\
CREATE TABLE operational_inventory_consumptions(id text primary key,company_id text,source_id text,source_kind text);\
INSERT INTO organization_nodes VALUES ('company','company',NULL,'company','active'),('branch','company',NULL,'branch','active'),('dept','company','branch','department','active');\
INSERT INTO operational_assets VALUES ('asset-1','company','branch','dept','in_service',NULL,3,'A-1','Asset One',1000,'THB','finance-1'),('asset-2','company','branch',NULL,'maintenance',NULL,1,'A-2','Asset Two',0,'THB',NULL),('asset-3','company','missing-branch','dept','maintenance',NULL,1,'A-3','Asset Three',0,'THB',NULL),('asset-foreign','foreign','branch','dept','maintenance',NULL,1,'A-F','Foreign',0,'THB',NULL);\
INSERT INTO operational_asset_finance_links VALUES ('link-1','asset-1','finance-1',1000,'THB',3,2),('link-2','asset-2','finance-missing',0,'THB',1,1);\
INSERT INTO finance_assets VALUES ('finance-1','company','in_service','THB',1000,0,0,'journal-1',2);\
INSERT INTO maintenance_preventive_plans VALUES ('plan-1','company','asset-2');\
INSERT INTO maintenance_work_orders VALUES ('work-1','company','asset-1');\
INSERT INTO operational_inventory_consumptions VALUES ('cons-1','company','work-1','maintenance');";

/// Cross-owner fragments are retired from TypeScript to native lock plans.
#[test]
fn cross_owner_fragments_match_typescript_authority() {
    // r36: the record-purchase fragments are owner-planned; no TS composition
    // or cross-owner fragment helpers remain in the adapter.
    assert!(TS_PROBE.contains("nativeAssetsPredicate"));
    assert!(!TS_PROBE.contains("assetProjectionFromSql"));
    assert!(!TS_PROBE.contains("assignmentReadSql"));
    assert!(!TS_PROBE.contains("purchasedCapabilityPredicate"));
    // The universal head token lives only in the Rust-owned JSON contract.
    assert!(!std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/adapters/asset-scope-tuple.ts")
        .exists());
    assert_eq!(
        erpx_assets_server::public::projection_head::render_projection_from(
            "id,version", " operational_assets", " WHERE id=?"
        ),
        "SELECT id,version FROM operational_assets WHERE id=?"
    );
    assert!(!TS_PROBE.contains("nativeAssetsClockScalar"));
    assert!(!TS_PROBE.contains("assetClockNowMsSql"));
    assert!(!TS_PROBE.contains("packageClockSql"));
    // Cross-owner fragments are retired from TypeScript: the Assets adapter
    // fences the placements/finance/refs/consumptions sources through the
    // owners' native lock plans and emits no inline fragment SQL.
    assert!(!TS_PKG.contains("${assetSourceExistsSql(placements"));
    assert!(TS_PKG.contains("placementLocks(database)"));
    assert!(TS_PKG.contains("assetsSettlementFinancialAssetReadLocks(database)"));
    assert!(TS_PKG.contains("maintenanceAssetSettlementRefReadLocks(database)"));
    assert!(TS_PKG.contains("maintenanceSettlementInventoryReadLocks(database)"));
    assert!(TS_PLACEMENTS.contains("talentSettlementPlacementReadLocks"));
    assert!(TS_PLACEMENTS.contains("nativeOrgLockStatement(database,'org_lock_talent_settlement_placements')"));
    assert!(!TS_PLACEMENTS.contains("'id,company_id,branch_id,kind,status','organization_nodes'"));
    assert!(TS_FINANCIAL.contains("assetsSettlementFinancialAssetReadLocks"));
    assert!(TS_FINANCIAL.contains("nativeFinanceLockEffect('finance_lock_assets_only_share',[],database)"));
    assert!(!TS_FINANCIAL.contains(financial!()));
    assert!(TS_REFS.contains("maintenanceAssetSettlementRefReadLocks"));
    assert!(!TS_REFS.contains("settlementRefSource(\"company_id,asset_id\",\"maintenance_preventive_plans\")"));
    assert!(TS_CONSUMPTIONS.contains("maintenanceSettlementInventoryReadLocks"));
    assert!(!TS_CONSUMPTIONS.contains(consumptions!()));
}

/// Every `.ts` file under the Assets owner that still names a native read kind.
fn assets_ts_naming(kind: &str) -> Vec<String> {
    let root = format!("{}/src/adapters", env!("CARGO_MANIFEST_DIR"));
    let mut hits = Vec::new();
    for entry in std::fs::read_dir(&root).expect("Assets adapters directory") {
        let path = entry.expect("Assets adapter entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("ts") {
            continue;
        }
        let source = std::fs::read_to_string(&path).expect("readable Assets adapter");
        if source.contains(kind) {
            hits.push(path.file_name().unwrap().to_string_lossy().into_owned());
        }
    }
    hits.sort();
    hits
}

/// 73c3dca33 deleted the unreachable field-service reference TypeScript adapter
/// and its public barrel; the read plans it delegated to are the only remaining
/// authority, so the module must stay unresolvable and the kind must stay
/// registry-owned rather than re-imported by some owner adapter.
#[test]
fn retired_field_service_typescript_authority_stays_unresolvable() {
    let owner = env!("CARGO_MANIFEST_DIR");
    for retired in [
        "src/adapters/field-service-references.ts",
        "src/public/field-service-references.ts",
    ] {
        assert!(
            !std::path::Path::new(owner).join(retired).exists(),
            "{retired} must stay deleted; the native plans own these reads"
        );
    }
    let manifest = std::fs::read_to_string(format!("{owner}/package.json")).expect("Assets manifest");
    assert!(
        !manifest.contains("field-service-references"),
        "the Assets package must not re-export the retired field-service reference barrel"
    );
    // The kind is named by the native registry and by no owner adapter, so no
    // TypeScript reader can re-import the retired delegation.
    assert_eq!(
        assets_ts_naming(plans::RD_FS_ASSET_ATTACHMENT_IMAGE),
        vec!["native-assets-read.ts".to_owned()],
        "only the native registry may name the field-service image kind"
    );
    assert_eq!(
        assets_ts_naming(plans::RD_FS_ASSET_SOURCE_ROWS),
        vec!["native-assets-read.ts".to_owned()],
        "only the native registry may name the field-service source-rows kind"
    );
}

/// r25/r26 retired statement SQL must be gone from the owner TS readers; the
/// callers route unconditionally to native plans and keep their lock/guards.
#[test]
fn retired_statements_are_absent_from_typescript_authority() {
    assert!(!TS_PKG.contains("WITH scope AS(SELECT ?::text company_id,?::boolean is_base)"));
    assert!(!TS_PKG.contains("UNION ALL SELECT 'asset-link'"));
    assert!(!TS_PKG.contains("${assetSourceExistsSql(refs"));
    assert!(!TS_PKG.contains("NOT ${assetExistsSql("));
    assert!(!TS_PKG.contains("nativeAssetsReadConfigured"));
    assert!(TS_PKG.contains("nativeAssetsReadAll<{kind:string;id:string;version:number;state:string;pending:boolean}>(kind,{isBase:full},database)"));
    // The package-obligation lease moved to a native lock plan: the TS adapter
    // names the kind and holds no inline lock literal, and the registry keeps
    // the retired statement byte-exact.
    assert!(
        !TS_PKG.contains("LOCK TABLE"),
        "the Assets package adapter must not inline a LOCK TABLE literal"
    );
    assert!(TS_PKG.contains("nativeAssetsLock(\"asset-lock-package-obligation\""));
    assert_eq!(
        plans::plan(plans::LK_PACKAGE_OBLIGATION).expect("registered lock plan").sql,
        "LOCK TABLE operational_assets,operational_asset_events,operational_asset_finance_links IN SHARE MODE"
    );
    assert!(TS_PKG.contains("throw Error(\"ASSETS_PACKAGE_OBLIGATION_SOURCE_REQUIRED\")"));
    assert!(TS_PKG.contains("throw Error(\"ASSETS_PACKAGE_OBLIGATION_SCOPE_REQUIRED\")"));

}

/// The registry must hold the exact frozen native statements.
#[test]
fn native_plans_match_frozen_literals() {
    let cases = [
        (plans::RD_PACKAGE_CLOCK, FROZEN_PACKAGE_CLOCK),
        (plans::RD_FS_ASSET_SOURCE_ROWS, FROZEN_FS_ROWS),
        (plans::RD_FS_ASSET_ATTACHMENT_IMAGE, FROZEN_FS_IMAGE),
        (plans::RD_PKG_ASSET_SOURCES, concat!(asset_sources!(), " WHERE asset.company_id=?")),
        (plans::RD_PKG_LINKS, "SELECT link.* FROM operational_asset_finance_links link JOIN operational_assets asset ON asset.id=link.asset_id WHERE asset.company_id=?"),
        (plans::RD_OBLIGATIONS_BASE, FROZEN_OBLIGATIONS_BASE),
        (plans::RD_OBLIGATIONS_PREVENTIVE, FROZEN_OBLIGATIONS_PREVENTIVE),
        (plans::RD_OBLIGATIONS_PARTS, FROZEN_OBLIGATIONS_PARTS),
    ];
    for (kind, live) in cases {
        let plan = plans::plan(kind).expect("registered plan");
        assert_eq!(plan.sql.trim(), live.trim(), "{kind}: exact SQL");
        assert_eq!(plan.binds.len(), live.matches('?').count(), "{kind}: binds");
    }
}

/// The runtime binds `?` positionally; convert to Postgres `$n` for direct
/// execution. No registered statement contains a literal `?`.
fn pg(sql: &str) -> String {
    let mut out = String::new();
    let mut chunks = sql.split('?');
    if let Some(first) = chunks.next() {
        out.push_str(first);
        for (index, chunk) in chunks.enumerate() {
            out.push_str(&format!("${}", index + 1));
            out.push_str(chunk);
        }
    }
    out
}

/// Project every column through `to_jsonb` so mixed PG types compare as text.
/// `BoundPlan::binds` is nullable: a scope node the caller does not hold binds
/// SQL NULL rather than failing, so both sides of the comparison carry options.
async fn rows(conn: &mut PgConnection, sql: &str, values: &[Option<&str>]) -> Vec<String> {
    let wrapped = format!("SELECT to_jsonb(q)::text FROM ({}) q ORDER BY 1", pg(sql));
    let mut query = sqlx::query(AssertSqlSafe(wrapped));
    for value in values {
        query = query.bind(*value);
    }
    query
        .fetch_all(&mut *conn)
        .await
        .unwrap()
        .iter()
        .map(|row| row.get::<String, _>(0))
        .collect()
}

/// Run the frozen statement and the registered owner plan on the same unit and
/// require identical rows and identical ordered binds.
async fn parity(
    conn: &mut PgConnection,
    live: &str,
    live_values: &[&str],
    kind: &str,
    scope: &ReadScope<'_>,
) {
    let plan = plans::plan(kind).expect("registered plan");
    assert_eq!(plan.sql.trim(), live.trim(), "{kind}: exact SQL");
    let bound = bind(kind, scope).unwrap_or_else(|e| panic!("{kind}: {e:?}"));
    let expected: Vec<Option<String>> = live_values.iter().map(|v| Some((*v).to_owned())).collect();
    assert_eq!(bound.binds, expected, "{kind}: bind order");
    let live_values: Vec<Option<&str>> = live_values.iter().map(|v| Some(*v)).collect();
    let live_rows = rows(conn, live, &live_values).await;
    let native_values: Vec<Option<&str>> = bound.binds.iter().map(Option::as_deref).collect();
    let native_rows = rows(conn, bound.sql, &native_values).await;
    assert!(!live_rows.is_empty(), "{kind}: fixture must return rows");
    assert_eq!(live_rows, native_rows, "{kind}: live and native rows must match");
}

#[tokio::test]
async fn field_service_and_package_reads_match_native_rows_on_one_transaction() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping native Assets read parity: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(1, |pool| async move {
        sqlx::raw_sql(AssertSqlSafe(DDL.to_owned()))
            .execute(pool.raw())
            .await
            .unwrap();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut tx = conn.begin().await.unwrap();
        // An uncommitted write on this unit must be visible to both sides.
        sqlx::query("UPDATE operational_assets SET version=4 WHERE id='asset-1'")
            .execute(&mut *tx)
            .await
            .unwrap();

        // The clock samples `clock_timestamp()` on every execution, so it is
        // pinned byte-exactly here rather than compared across two executions.
        let clock = plans::plan(plans::RD_PACKAGE_CLOCK).expect("clock plan");
        assert_eq!(clock.sql, FROZEN_PACKAGE_CLOCK);
        assert!(clock.binds.is_empty());
        parity(
            &mut tx,
            FROZEN_FS_ROWS,
            &["company"],
            plans::RD_FS_ASSET_SOURCE_ROWS,
            &ReadScope {
                company_id: Some("company"),
                ..ReadScope::default()
            },
        )
        .await;
        parity(
            &mut tx,
            FROZEN_FS_IMAGE,
            &["asset-1", "company"],
            plans::RD_FS_ASSET_ATTACHMENT_IMAGE,
            &ReadScope {
                asset_id: Some("asset-1"),
                company_id: Some("company"),
                ..ReadScope::default()
            },
        )
        .await;
        parity(
            &mut tx,
            concat!(asset_sources!(), " WHERE asset.company_id=?"),
            &["company"],
            plans::RD_PKG_ASSET_SOURCES,
            &ReadScope {
                company_id: Some("company"),
                ..ReadScope::default()
            },
        )
        .await;
        parity(
            &mut tx,
            "SELECT link.* FROM operational_asset_finance_links link JOIN operational_assets asset ON asset.id=link.asset_id WHERE asset.company_id=?",
            &["company"],
            plans::RD_PKG_LINKS,
            &ReadScope {
                company_id: Some("company"),
                ..ReadScope::default()
            },
        )
        .await;
        let obligation_scope = |base| ReadScope {
            company_id: Some("company"),
            is_base: Some(base),
            ..ReadScope::default()
        };
        parity(
            &mut tx,
            FROZEN_OBLIGATIONS_BASE,
            &["company", "true"],
            plans::RD_OBLIGATIONS_BASE,
            &obligation_scope(true),
        )
        .await;
        parity(
            &mut tx,
            FROZEN_OBLIGATIONS_PREVENTIVE,
            &["company", "false"],
            plans::RD_OBLIGATIONS_PREVENTIVE,
            &obligation_scope(false),
        )
        .await;
        parity(
            &mut tx,
            FROZEN_OBLIGATIONS_PARTS,
            &["company", "false"],
            plans::RD_OBLIGATIONS_PARTS,
            &obligation_scope(false),
        )
        .await;

        tx.rollback().await.unwrap();
    })
    .await;
}

/// r18: Work/Plan purchase owner-source reads/guards retired from the
/// Maintenance `maintenancePurchaseSourceQuery` composition. Frozen below via
/// the same `recordImage` head + `iamScopeGuardSql` tail the TS composed;
/// the IAM scalar helpers are stubbed because the scratch DB has no Identity
/// schema — eligibility JOIN semantics still execute for real.
macro_rules! r18_eligible {
    () => {
        "EXISTS(SELECT 1 FROM assignments assignment JOIN hr_people person ON person.user_id=assignment.user_id AND person.company_id=assignment.company_id JOIN hr_engagements engagement ON engagement.person_id=person.id AND engagement.company_id=person.company_id WHERE assignment.company_id=r.company_id AND assignment.user_id=r.owner_id AND iam_assignment_active(assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(assignment.user_id,assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(assignment.role,assignment.company_id,'records.write') AND (assignment.scope_kind='holding' OR assignment.scope_kind='branch' AND assignment.scope_node_id=r.branch_id OR assignment.scope_kind='department' AND assignment.scope_node_id=r.department_id) AND person.status='active' AND person.merged_into_id IS NULL AND engagement.status='active' AND engagement.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (engagement.end_date IS NULL OR engagement.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))"
    };
}
macro_rules! r18_owner_source {
    ($table:literal, $record:literal) => {
        concat!(
            "SELECT jsonb_build_object('record',",
            $record,
            ",'asset',to_jsonb(a),'ownerEligible',",
            r18_eligible!(),
            ")::text image FROM ",
            $table,
            " r JOIN operational_assets a ON a.id=r.asset_id AND a.company_id=r.company_id AND a.branch_id=r.branch_id AND a.department_id IS NOT DISTINCT FROM r.department_id WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)"
        )
    };
}
const R18_DDL: &str = "\
CREATE TABLE operational_assets(id text primary key,company_id text,branch_id text,department_id text);\
CREATE TABLE maintenance_work_orders(id text primary key,company_id text,branch_id text,department_id text,asset_id text,owner_id text,version bigint,updated_at bigint);\
CREATE TABLE maintenance_preventive_plans(id text primary key,company_id text,branch_id text,department_id text,asset_id text,owner_id text,version bigint,updated_at bigint);\
CREATE TABLE assignments(id text primary key,user_id text,company_id text,role text,scope_kind text,scope_node_id text);\
CREATE TABLE hr_people(id text primary key,user_id text,company_id text,status text,merged_into_id text);\
CREATE TABLE hr_engagements(id text primary key,person_id text,company_id text,status text,start_date text,end_date text);\
CREATE FUNCTION iam_assignment_active(text,bigint) RETURNS boolean LANGUAGE sql AS 'SELECT true';\
CREATE FUNCTION iam_principal_active(text,text,bigint) RETURNS boolean LANGUAGE sql AS 'SELECT true';\
CREATE FUNCTION iam_role_allows(text,text,text) RETURNS boolean LANGUAGE sql AS 'SELECT true';\
INSERT INTO operational_assets VALUES ('asset-1','company','branch','dept');\
INSERT INTO assignments VALUES ('asg-1','user-1','company','worker','holding',NULL);\
INSERT INTO hr_people VALUES ('person-1','user-1','company','active',NULL);\
INSERT INTO hr_engagements VALUES ('eng-1','person-1','company','active','2000-01-01',NULL);\
INSERT INTO maintenance_work_orders VALUES ('work-1','company','branch','dept','asset-1','user-1',3,7),('work-2','company','branch','dept','asset-1','user-2',1,1),('work-foreign','company','other-branch','dept','asset-1','user-1',1,1);\
INSERT INTO maintenance_preventive_plans VALUES ('plan-1','company','branch','dept','asset-1','user-1',2,5);";

#[tokio::test]
async fn maintenance_owner_source_reads_and_guards_match_native_rows() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping r18 Assets owner-source parity: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(1, |pool| async move {
        sqlx::raw_sql(AssertSqlSafe(R18_DDL.to_owned()))
            .execute(pool.raw())
            .await
            .unwrap();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut tx = conn.begin().await.unwrap();
        let scope = |target: &'static str| ReadScope {
            target_id: Some(target),
            company_id: Some("company"),
            branch_id: Some("branch"),
            department_id: Some("dept"),
            ..ReadScope::default()
        };
        for (kind, frozen, target) in [
            (plans::RD_WORK_OWNER_SOURCE, r18_owner_source!("maintenance_work_orders", "to_jsonb(r)"), "work-1"),
            (plans::RD_WORK_OWNER_FILE_SOURCE, r18_owner_source!("maintenance_work_orders", "to_jsonb(r)-'version'-'updated_at'"), "work-1"),
            (plans::RD_PLAN_OWNER_SOURCE, r18_owner_source!("maintenance_preventive_plans", "to_jsonb(r)"), "plan-1"),
            (plans::RD_PLAN_OWNER_FILE_SOURCE, r18_owner_source!("maintenance_preventive_plans", "to_jsonb(r)-'version'-'updated_at'"), "plan-1"),
            // No eligible assignment for user-2: ownerEligible=false branch.
            (plans::RD_WORK_OWNER_SOURCE, r18_owner_source!("maintenance_work_orders", "to_jsonb(r)"), "work-2"),
        ] {
            parity(
                &mut tx,
                frozen,
                &[target, "company", "branch", "branch", "dept", "dept"],
                kind,
                &scope(target),
            )
            .await;
        }
        // Scope binds exclude the foreign-branch Work row.
        let foreign = bind(plans::RD_WORK_OWNER_SOURCE, &scope("work-foreign")).unwrap();
        let fvals: Vec<Option<&str>> = foreign.binds.iter().map(Option::as_deref).collect();
        assert!(rows(&mut tx, foreign.sql, &fvals).await.is_empty());

        // Guards: `(frozen)=?` executed with the live image witness accepts,
        // a tampered witness rejects, for every Work/Plan/file variant.
        for (guard_kind, read_kind, frozen_read, target) in [
            (plans::GD_WORK_OWNER_SOURCE, plans::RD_WORK_OWNER_SOURCE, r18_owner_source!("maintenance_work_orders", "to_jsonb(r)"), "work-1"),
            (plans::GD_WORK_OWNER_FILE_SOURCE, plans::RD_WORK_OWNER_FILE_SOURCE, r18_owner_source!("maintenance_work_orders", "to_jsonb(r)-'version'-'updated_at'"), "work-1"),
            (plans::GD_PLAN_OWNER_SOURCE, plans::RD_PLAN_OWNER_SOURCE, r18_owner_source!("maintenance_preventive_plans", "to_jsonb(r)"), "plan-1"),
            (plans::GD_PLAN_OWNER_FILE_SOURCE, plans::RD_PLAN_OWNER_FILE_SOURCE, r18_owner_source!("maintenance_preventive_plans", "to_jsonb(r)-'version'-'updated_at'"), "plan-1"),
        ] {
            let read = bind(read_kind, &scope(target)).unwrap();
            assert_eq!(read.sql, frozen_read, "{read_kind}: exact SQL");
            let rvals: Vec<Option<&str>> = read.binds.iter().map(Option::as_deref).collect();
            let mut iq = sqlx::query(AssertSqlSafe(pg(read.sql)));
            for v in &rvals {
                iq = iq.bind(*v);
            }
            let image: String = iq.fetch_one(&mut *tx).await.unwrap().get(0);
            let guard_plan = plans::plan(guard_kind).expect("registered guard plan");
            assert_eq!(guard_plan.sql, format!("({frozen_read})=?"), "{guard_kind}: exact SQL");
            for (witness, expected) in [(image.as_str(), true), ("tampered", false)] {
                let gscope = ReadScope { witness: Some(witness), ..scope(target) };
                let bound = bind(guard_kind, &gscope).unwrap();
                assert_eq!(bound.binds.len(), guard_plan.sql.matches('?').count(), "{guard_kind}: binds");
                let mut q = sqlx::query(AssertSqlSafe(format!("SELECT {}", pg(bound.sql))));
                for (i, v) in bound.binds.iter().enumerate() {
                    // sqlx binds positionally; $n placeholders consume in order.
                    let _ = i;
                    q = q.bind(v.as_deref());
                }
                let ok: bool = q.fetch_one(&mut *tx).await.unwrap().get(0);
                assert_eq!(ok, expected, "{guard_kind}: witness accepted={expected}");
            }
        }
        tx.rollback().await.unwrap();
    })
    .await;
}
