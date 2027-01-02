//! Same-transaction live-vs-native parity for the Commercial package-grant,
//! purchase-command-boundary and projection read tail
//! (`G4 / migrate.commercial.read-ports`).
//!
//! The TypeScript read tail this suite used to compare against is gone. All
//! twenty-one registered plans, all seven dynamic fragments and all three
//! caller-unit advisory locks have no TypeScript literal left: the four retired
//! adapters hold no SQL at all; package-grants and projection reach their
//! statements through the native owner-read bridge, seats reaches lane 37's
//! native-execution client, and the purchase-boundary pair is retired with no
//! TypeScript caller left. The read-tail source module this suite used to
//! include no longer exists while the three that remain hold no retired table.
//! The retired statements are therefore frozen here byte-for-byte, the owner
//! read registry must still render exactly one frozen literal per entry, the
//! live owner-read service must serve the same bytes, and the TypeScript bridge
//! must not be able to name a kind the native service does not serve.
//!
//! Both sides still run on ONE freshly opened transaction over the same fixture
//! rows, including an uncommitted write. Nothing commits, no caller is switched
//! and no TypeScript reader is deleted. The advisory locks stay independent and
//! are never registered as a read.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_commercial_server::public::native_read as plans;
use erpx_commercial_server::public::owner_read as owner;
use erpx_commercial_server::public::{ReadScope, bind};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

/// Retained TypeScript modules, read at compile time to prove what they no
/// longer contain.
const TS_PG: &str =
    include_str!("../../../modules/commercial/server/src/adapters/package-grants.ts");
const TS_PB: &str =
    include_str!("../../../modules/commercial/server/src/public/purchase-boundary-client.ts");
const TS_PROJ: &str = include_str!("../../../modules/commercial/server/src/adapters/projection.ts");
const TS_SEATS: &str = include_str!("../../../modules/commercial/server/src/adapters/seats.ts");
const TS_BRIDGE: &str =
    include_str!("../../../modules/commercial/server/src/adapters/native-owner-read.ts");

/// Every table the retired read tail read. None of them may appear in a
/// TypeScript adapter any more.
const RETIRED_TABLES: &[&str] = &[
    "company_package_grants",
    "company_package_history_rights",
    "company_package_grant_events",
    "company_package_change_sets",
    "company_package_revisions",
    "billing_principal_status_coverage",
    "billing_usage_snapshots",
    "billing_usage_meters",
    "billing_seat_history_coverage",
    "billing_seat_assignment_events",
    "billing_seat_member_events",
    "billing_seat_role_events",
    "billing_seat_usage",
];

/// The retired TypeScript read-tail statements, frozen byte-for-byte. The
/// TypeScript authority for all of them is gone, so this file is the freeze.
const FROZEN_PLANS: &[(&str, &str)] = &[
    (
        "package-grants.purchase-facts",
        "SELECT COALESCE((SELECT jsonb_agg(to_jsonb(g) ORDER BY package_id) FROM company_package_grants g WHERE company_id=?),'[]'::jsonb) grants, COALESCE((SELECT jsonb_agg(to_jsonb(h) ORDER BY package_id,package_version) FROM company_package_history_rights h WHERE company_id=?),'[]'::jsonb) history",
    ),
    (
        "package-grants.history-rights",
        "SELECT * FROM company_package_history_rights WHERE company_id=? ORDER BY package_id,package_version",
    ),
    (
        "package-grants.current-grant",
        "SELECT * FROM company_package_grants WHERE company_id=? AND package_id=?",
    ),
    (
        "package-grants.grant-receipt",
        "SELECT request_hash,after_json FROM company_package_grant_events WHERE id=?",
    ),
    (
        "package-grants.revision-anchor",
        "SELECT version FROM company_package_revisions WHERE company_id=? FOR UPDATE",
    ),
    (
        "package-grants.change-set-exists",
        "SELECT 1 FROM company_package_change_sets WHERE id=?",
    ),
    (
        "package-grants.change-set-receipt",
        "SELECT request_hash,result_json FROM company_package_change_sets WHERE id=?",
    ),
    (
        "package-grants.company-grants",
        "SELECT * FROM company_package_grants WHERE company_id=? ORDER BY package_id",
    ),
    (
        "package-grants.company-grants-for-share",
        "SELECT * FROM company_package_grants WHERE company_id=? ORDER BY package_id FOR SHARE",
    ),
    (
        "purchase-boundary.company-grant-ids",
        "SELECT package_id FROM company_package_grants WHERE company_id=? ORDER BY package_id FOR SHARE",
    ),
    (
        "purchase-boundary.holding-grant-pairs",
        "SELECT company_id,package_id FROM company_package_grants ORDER BY company_id,package_id FOR SHARE",
    ),
    (
        "projection.principal-coverage",
        "SELECT since_at FROM billing_principal_status_coverage WHERE singleton=TRUE",
    ),
    (
        "projection.snapshot-header-lock",
        "SELECT refreshed_at FROM billing_usage_snapshots WHERE holding_id=? AND month=? FOR UPDATE",
    ),
    (
        "projection.snapshot-headers",
        "SELECT holding_id,ai_coverage,storage_coverage,seat_coverage,seat_source_count,unreconciled_originals, active_seat_count,active_seat_observed_at FROM billing_usage_snapshots WHERE month=?",
    ),
    (
        "projection.meter-rows",
        "SELECT holding_id,month,source_key,company_id,company_name,branch_id,branch_name, meter_kind,funding_source,pricing_status,quantity,input_tokens,output_tokens, average_daily_bytes,active_at_period_end,request_status,gateway_status,provider,model, units_json::text units_json,cost_status,verified_cost_satang,cost_evidence_key, cost_reconciled_at,active_from,active_until,byte_milliseconds::text byte_milliseconds FROM billing_usage_meters WHERE month=?",
    ),
    (
        "projection.current-snapshots",
        "SELECT holding_id,active_seat_count,active_seat_observed_at FROM billing_usage_snapshots WHERE month=?",
    ),
    (
        "projection.history-months",
        "SELECT month FROM billing_usage_snapshots WHERE holding_id=?",
    ),
    (
        "projection.seat-coverage",
        "SELECT started_at FROM billing_seat_history_coverage WHERE singleton=1",
    ),
    (
        "projection.seat-assignment-events",
        "SELECT event_id,assignment_id,captured_at,present,state::text state_json FROM billing_seat_assignment_events WHERE captured_at<? ORDER BY assignment_id,captured_at,event_id",
    ),
    (
        "projection.seat-member-events",
        "SELECT event_id,company_id,user_id,captured_at,present,state::text state_json FROM billing_seat_member_events WHERE captured_at<? ORDER BY company_id,user_id,captured_at,event_id",
    ),
    (
        "projection.seat-role-events",
        "SELECT event_id,company_id,role_id,captured_at,present,state::text state_json FROM billing_seat_role_events WHERE captured_at<? ORDER BY company_id,role_id,captured_at,event_id",
    ),
];

const FROZEN_FRAGMENTS: &[(&str, &str)] = &[
    (
        "purchase-boundary.scope-clock",
        "WITH purchase_scope AS MATERIALIZED (SELECT ?::text company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now) ",
    ),
    (
        "purchase-boundary.assertion-select",
        "SELECT CASE WHEN ${predicate} THEN 1 ELSE 0 END ok FROM purchase_scope",
    ),
    (
        "purchase-boundary.observation-select",
        "SELECT true commercial_purchase_observation,purchase_scope.company_id,?::text capability,?::text purpose,${predicate} allowed,purchase_scope.now observed_at,",
    ),
    (
        "purchase-boundary.grant-facts",
        "COALESCE((SELECT jsonb_agg(jsonb_build_object('companyId',g.company_id,'packageId',g.package_id,'packageVersion',g.package_version,'state',g.state,'startsAt',g.starts_at,'endsAt',g.ends_at,'version',g.version)) FROM company_package_grants g WHERE g.company_id=purchase_scope.company_id),'[]'::jsonb) grants",
    ),
    (
        "purchase-boundary.history-facts",
        "COALESCE((SELECT jsonb_agg(jsonb_build_object('companyId',h.company_id,'packageId',h.package_id,'packageVersion',h.package_version,'sourceGrantVersion',h.source_grant_version,'sourceEventId',h.source_event_id,'retainedAt',h.retained_at)) FROM company_package_history_rights h WHERE h.company_id=purchase_scope.company_id),'[]'::jsonb)",
    ),
    (
        "purchase-boundary.capability-sources",
        "SELECT package_id,package_version FROM company_package_grants WHERE company_id=${company} AND starts_at<=${now} AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=${company} AND retained_at<=${now} AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''",
    ),
    (
        "projection.principal-events",
        "SELECT id,user_id,status,effective_at FROM billing_principal_status_events WHERE effective_at<? AND user_id IN (${billablePlaceholders}) ORDER BY user_id,effective_at,id",
    ),
];

const FROZEN_LOCKS: &[(&str, &str)] = &[
    (
        "purchase-boundary.company-fence",
        "SELECT pg_advisory_xact_lock(hashtextextended(?,0))",
    ),
    (
        "purchase-boundary.holding-sweep",
        "SELECT pg_advisory_xact_lock(hashtextextended('commercial.package:company:'||company_id,0)) FROM (SELECT DISTINCT company_id FROM company_package_grants ORDER BY company_id) companies",
    ),
    (
        "package-grants.package-key",
        "SELECT pg_advisory_xact_lock(hashtextextended(?,0))",
    ),
];

/// Compare SQL after collapsing all whitespace runs, so a TypeScript template's
/// newlines and indentation cannot change token identity.
fn norm(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The read kinds the TypeScript owner-read bridge is allowed to name.
fn bridge_kinds() -> Vec<String> {
    let mut kinds = Vec::new();
    let mut rest = TS_BRIDGE;
    while let Some(at) = rest.find("CommercialOwnerReadKind = '") {
        rest = &rest[at + "CommercialOwnerReadKind = '".len()..];
        let end = rest.find('\'').expect("closed kind literal");
        kinds.push(rest[..end].to_owned());
        rest = &rest[end + 1..];
    }
    kinds
}

/// Every registered plan must still render its frozen retired statement, and
/// the owner-read service must serve exactly those bytes for the same kind.
#[test]
fn retired_plans_are_frozen_and_the_owner_service_serves_them() {
    assert_eq!(
        plans::PLANS.len(),
        FROZEN_PLANS.len(),
        "every plan is frozen"
    );
    for (kind, frozen) in FROZEN_PLANS {
        let plan = plans::plan(kind).expect("registered plan");
        assert_eq!(
            norm(plan.sql),
            norm(frozen),
            "{kind}: registry drifted from the frozen statement"
        );
        assert_eq!(plan.sql.matches('?').count(), plan.binds.len(), "{kind}");
        assert_eq!(
            owner::statement(kind).map(norm),
            Some(norm(frozen)),
            "{kind}: the owner-read service must serve the frozen statement"
        );
    }
    for entry in plans::PLANS {
        assert!(
            FROZEN_PLANS.iter().any(|(frozen, _)| *frozen == entry.kind),
            "{}: registered plan is not frozen",
            entry.kind
        );
    }
}

/// Dynamic shells stay owner-owned literals, are not data-read plans, and the
/// one shell both registries serve must agree on every byte but its own
/// placeholder spelling.
#[test]
fn dynamic_fragments_stay_frozen_and_are_not_read_plans() {
    assert_eq!(
        plans::fragments().count(),
        FROZEN_FRAGMENTS.len(),
        "every fragment is frozen"
    );
    for (name, frozen) in FROZEN_FRAGMENTS {
        let fragment = plans::fragment(name).expect("fragment");
        assert_eq!(
            norm(fragment.sql),
            norm(frozen),
            "{name}: registry drifted from the frozen shell"
        );
        assert!(plans::plan(name).is_none(), "{name} is not a read plan");
    }
    let registry = norm(plans::fragment("projection.principal-events").unwrap().sql);
    let service = norm(owner::fragment("projection.principal-events").expect("owner fragment"));
    assert_eq!(
        registry.replace("${billablePlaceholders}", "${ids}"),
        service,
        "the owner-read service and the read registry must agree on the principal-events shell"
    );
    for name in plans::fragments() {
        assert!(
            FROZEN_FRAGMENTS.iter().any(|(frozen, _)| *frozen == name),
            "{name}: registered fragment is not frozen"
        );
    }
}

/// The caller-unit advisory locks are owner-owned literals too. They are served
/// by the owner-read service, never registered as a read, and never bound.
#[test]
fn advisory_locks_are_frozen_owner_owned_and_stay_independent() {
    assert_eq!(
        plans::ADVISORY_LOCKS.len(),
        FROZEN_LOCKS.len(),
        "every lock is frozen"
    );
    for (name, frozen) in FROZEN_LOCKS {
        let lock = plans::ADVISORY_LOCKS
            .iter()
            .find(|entry| entry.name == *name)
            .unwrap_or_else(|| panic!("{name}: registered advisory lock"));
        assert_eq!(
            norm(lock.sql),
            norm(frozen),
            "{name}: registry drifted from the frozen lock"
        );
        assert!(lock.sql.contains("pg_advisory"), "{name}");
        assert_eq!(
            owner::statement(name).map(norm),
            Some(norm(frozen)),
            "{name}: the owner-read service must serve the frozen lock"
        );
        assert!(plans::plan(name).is_none(), "{name} is not a read plan");
    }
}

/// The TypeScript adapters that used to own these statements must hold no SQL
/// at all, and the bridge must not be able to name a kind the native service
/// does not serve.
#[test]
fn retired_typescript_read_tail_holds_no_sql_and_delegates_to_the_owner() {
    assert!(
        !std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/adapters/purchase-command-boundary.ts")
            .exists()
    );
    for (name, source) in [
        ("package-grants.ts", TS_PG),
        ("purchase-boundary-client.ts", TS_PB),
        ("projection.ts", TS_PROJ),
        ("seats.ts", TS_SEATS),
    ] {
        for table in RETIRED_TABLES {
            assert!(!source.contains(table), "{name} still reads {table}");
        }
        assert!(
            !source.contains("pg_advisory"),
            "{name} still owns an advisory lock"
        );
        assert!(
            !source.contains("LOCK TABLE"),
            "{name} still owns a lock statement"
        );
    }
    // The purchase-command boundary lost its SQL and its native calls together:
    // both of its plans are retired with no TypeScript caller left.
    assert!(
        !TS_PB.contains("SELECT"),
        "purchase-boundary-client.ts still emits SQL"
    );
    assert!(
        !TS_PB.contains("nativeCommercialOwnerRead("),
        "purchase-boundary-client.ts still calls the owner-read bridge"
    );
    for adapter in [TS_PG, TS_PROJ] {
        assert!(
            adapter.contains("nativeCommercialOwnerRead("),
            "a retired adapter no longer delegates to the owner-read bridge"
        );
    }
    // Seats moved past the caller-unit bridge: lane 37 executes its history
    // and summary reads natively, so this adapter delegates there instead.
    assert!(
        !TS_SEATS.contains("nativeCommercialOwnerRead("),
        "seats.ts regressed to the caller-unit owner-read bridge"
    );
    assert!(
        TS_SEATS.contains("readNativeSeatHistory("),
        "seats.ts no longer delegates seat history to the lane-37 native client"
    );
    assert!(
        TS_SEATS.contains("readNativeSeatSummary("),
        "seats.ts no longer delegates the seat summary to the lane-37 native client"
    );

    let kinds = bridge_kinds();
    assert_eq!(
        kinds.len(),
        17,
        "the owner-read bridge kind table changed: {}",
        kinds.len()
    );
    for kind in &kinds {
        let served = owner::statement(kind).unwrap_or_else(|| {
            panic!("{kind}: the bridge names a kind the owner-read service does not serve")
        });
        assert!(
            norm(served).to_uppercase().starts_with("SELECT"),
            "{kind}: the served statement is not a SELECT"
        );
    }

    // The read-tail source module the suite used to include never existed at
    // this path; prove it stays unresolvable and that no surviving read-tail
    // module reintroduced a retired table.
    let adapters = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/adapters");
    assert!(
        !adapters.join("commercial-read-tail-r1-sources.ts").exists(),
        "the retired read-tail authority came back"
    );
    let mut survivors = 0;
    for entry in std::fs::read_dir(&adapters).expect("Commercial adapters directory") {
        let path = entry.expect("adapter entry").path();
        let file_name = path
            .file_name()
            .expect("adapter file name")
            .to_string_lossy()
            .to_string();
        if !file_name.starts_with("commercial-read-tail-") || !file_name.ends_with("-sources.ts") {
            continue;
        }
        survivors += 1;
        let source = std::fs::read_to_string(&path).expect("read-tail source");
        for table in RETIRED_TABLES {
            assert!(!source.contains(table), "{file_name} still reads {table}");
        }
        assert!(
            !source.contains("pg_advisory"),
            "{file_name} still owns an advisory lock"
        );
    }
    assert_eq!(survivors, 3, "the retained read-tail modules changed");
}

/// The runtime binds `?` positionally; convert to Postgres `$n` for direct
/// execution. No registered statement contains a literal `?` in its SQL text.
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

/// A fixture bind, typed so the comparison operator resolves against the
/// column it is bound to. The native owner always binds text; a numeric
/// fixture column proves the native string parses back to the same number.
enum Bind<'a> {
    Text(&'a str),
    Num(i64),
}

impl Bind<'_> {
    fn text(&self) -> String {
        match self {
            Bind::Text(value) => (*value).to_owned(),
            Bind::Num(value) => value.to_string(),
        }
    }
}

/// Project every column through `to_jsonb` so mixed PG types compare as text.
async fn rows(conn: &mut PgConnection, sql: &str, values: &[Bind<'_>]) -> Vec<String> {
    let wrapped = format!("SELECT to_jsonb(q)::text FROM ({}) q ORDER BY 1", pg(sql));
    let mut query = sqlx::query(AssertSqlSafe(wrapped));
    for value in values {
        query = match value {
            Bind::Text(value) => query.bind(*value),
            Bind::Num(value) => query.bind(*value),
        };
    }
    query
        .fetch_all(&mut *conn)
        .await
        .unwrap()
        .iter()
        .map(|row| row.get::<String, _>(0))
        .collect()
}

/// Bind through the owner adapter and require the live call-site bind order,
/// then run the exact plan on the caller's unit and require fixture rows.
async fn parity_with(
    conn: &mut PgConnection,
    kind: &str,
    scope: &ReadScope<'_>,
    live_values: &[Bind<'_>],
) {
    let plan = plans::plan(kind).expect("registered plan");
    let bound = bind(kind, scope).unwrap_or_else(|e| panic!("{kind}: {e:?}"));
    let expected: Vec<String> = live_values.iter().map(Bind::text).collect();
    assert_eq!(bound.binds, expected, "{kind}: bind order");
    assert_eq!(bound.sql, plan.sql, "{kind}: exact SQL");
    assert_eq!(bound.binds.len(), live_values.len(), "{kind}: bind count");
    // The native side runs its own bound strings, typed like the fixture so the
    // operator resolves; a numeric native bind must parse to the same number.
    let native_values: Vec<Bind<'_>> = bound
        .binds
        .iter()
        .zip(live_values)
        .map(|(value, live)| match live {
            Bind::Num(_) => Bind::Num(
                value
                    .parse()
                    .unwrap_or_else(|e| panic!("{kind}: native bind is not numeric: {e}")),
            ),
            Bind::Text(_) => Bind::Text(value),
        })
        .collect();
    // Live and native run the identical statement with identical ordered binds
    // on the same transaction; the frozen literals above tie that statement to
    // the retired TypeScript it replaced.
    let live_rows = rows(conn, plan.sql, live_values).await;
    let native_rows = rows(conn, bound.sql, &native_values).await;
    assert!(!live_rows.is_empty(), "{kind}: fixture must return rows");
    assert_eq!(
        live_rows, native_rows,
        "{kind}: live and native rows must match"
    );
}

/// Text-bound call sites.
async fn parity(conn: &mut PgConnection, kind: &str, scope: &ReadScope<'_>, live_values: &[&str]) {
    let live: Vec<Bind<'_>> = live_values.iter().map(|value| Bind::Text(value)).collect();
    parity_with(conn, kind, scope, &live).await;
}

/// Call sites whose bound column is numeric.
async fn parity_num(
    conn: &mut PgConnection,
    kind: &str,
    scope: &ReadScope<'_>,
    live_values: &[i64],
) {
    let live: Vec<Bind<'_>> = live_values.iter().map(|value| Bind::Num(*value)).collect();
    parity_with(conn, kind, scope, &live).await;
}

const DDL: &str = "\
CREATE TABLE company_package_grants(company_id text,package_id text,package_version bigint,state text,starts_at bigint,ends_at bigint,version bigint,reason text,evidence text);\
CREATE TABLE company_package_history_rights(company_id text,package_id text,package_version bigint,source_grant_version bigint,source_event_id text,retained_at bigint);\
CREATE TABLE company_package_grant_events(id text,request_hash text,after_json text);\
CREATE TABLE company_package_change_sets(id text,request_hash text,result_json text);\
CREATE TABLE company_package_revisions(company_id text,version bigint);\
CREATE TABLE billing_principal_status_coverage(singleton boolean,since_at bigint);\
CREATE TABLE billing_usage_snapshots(holding_id text,month text,snapshot_id text,refreshed_at bigint,source_count bigint,ai_coverage text,storage_coverage text,unreconciled_originals bigint,seat_coverage text,seat_source_count bigint,active_seat_count bigint,active_seat_observed_at bigint);\
CREATE TABLE billing_usage_meters(holding_id text,month text,source_key text,company_id text,company_name text,branch_id text,branch_name text,meter_kind text,funding_source text,pricing_status text,quantity bigint,input_tokens bigint,output_tokens bigint,average_daily_bytes bigint,active_at_period_end boolean,snapshot_id text,request_status text,gateway_status text,provider text,model text,units_json jsonb,cost_status text,verified_cost_satang bigint,cost_evidence_key text,cost_reconciled_at bigint,active_from bigint,active_until bigint,byte_milliseconds bigint);\
CREATE TABLE billing_seat_history_coverage(singleton integer,started_at bigint);\
CREATE TABLE billing_seat_assignment_events(event_id text,assignment_id text,captured_at bigint,present boolean,state text);\
CREATE TABLE billing_seat_member_events(event_id text,company_id text,user_id text,captured_at bigint,present boolean,state text);\
CREATE TABLE billing_seat_role_events(event_id text,company_id text,role_id text,captured_at bigint,present boolean,state text);\
CREATE TABLE billing_seat_usage(holding_id text,month text,intervals_json jsonb,snapshot_id text);\
INSERT INTO company_package_grants VALUES ('company','base',1,'active',0,NULL,1,'approved','EVIDENCE'),('company','legal',1,'active',0,NULL,1,'approved','EVIDENCE');\
INSERT INTO company_package_history_rights VALUES ('company','base',1,1,'event-1',0);\
INSERT INTO company_package_grant_events VALUES ('receipt-1','hash','{}');\
INSERT INTO company_package_change_sets VALUES ('receipt-1','hash','{}');\
INSERT INTO company_package_revisions VALUES ('company',1);\
INSERT INTO billing_principal_status_coverage VALUES (TRUE,0);\
INSERT INTO billing_usage_snapshots VALUES ('holding','2026-11','snap-1',1000,2,'full','full',0,'full',2,2,1000),('holding','2026-10','snap-0',900,1,'full','full',0,'full',1,1,900);\
INSERT INTO billing_usage_meters VALUES ('holding','2026-11','meter-1','company','Company',NULL,NULL,'ai','customer','ok',1,2,3,4,TRUE,'snap-1','ok','ok','provider','model','{}','verified',0,NULL,0,0,0);\
INSERT INTO billing_seat_history_coverage VALUES (1,0);\
INSERT INTO billing_seat_assignment_events VALUES ('event-1','assignment-1',1000,TRUE,'active');\
INSERT INTO billing_seat_member_events VALUES ('event-1','company','user-1',1000,TRUE,'active');\
INSERT INTO billing_seat_role_events VALUES ('event-1','company','role-1',1000,TRUE,'active');\
INSERT INTO billing_seat_usage VALUES ('holding','2026-11','[]','snap-1');";

/// Upper bound for the seat-event tail, matching `ReadScope::end`.
const END: i64 = 1_760_000_000_000;

#[tokio::test]
async fn package_grants_boundary_and_projection_reads_match_native_rows_on_one_transaction() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping native Commercial read parity: ERPX_TEST_ADMIN_URL absent");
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
        sqlx::query("UPDATE company_package_grants SET version=9 WHERE company_id='company'")
            .execute(&mut *tx)
            .await
            .unwrap();

        let company = ReadScope {
            company_id: Some("company"),
            ..ReadScope::default()
        };
        let current = ReadScope {
            company_id: Some("company"),
            package_id: Some("base"),
            ..ReadScope::default()
        };
        let event = ReadScope {
            event_id: Some("receipt-1"),
            ..ReadScope::default()
        };
        let month = ReadScope {
            month: Some("2026-11"),
            ..ReadScope::default()
        };
        let holding_month = ReadScope {
            holding_id: Some("holding"),
            month: Some("2026-11"),
            ..ReadScope::default()
        };
        let holding = ReadScope {
            holding_id: Some("holding"),
            ..ReadScope::default()
        };
        let end = ReadScope {
            end: Some(END),
            ..ReadScope::default()
        };

        // package-grants
        parity(
            &mut tx,
            plans::RD_PURCHASE_FACTS,
            &company,
            &["company", "company"],
        )
        .await;
        parity(&mut tx, plans::RD_HISTORY_RIGHTS, &company, &["company"]).await;
        parity(
            &mut tx,
            plans::RD_CURRENT_GRANT,
            &current,
            &["company", "base"],
        )
        .await;
        parity(&mut tx, plans::RD_GRANT_RECEIPT, &event, &["receipt-1"]).await;
        parity(&mut tx, plans::RD_REVISION_ANCHOR, &company, &["company"]).await;
        parity(&mut tx, plans::RD_CHANGE_SET_EXISTS, &event, &["receipt-1"]).await;
        parity(
            &mut tx,
            plans::RD_CHANGE_SET_RECEIPT,
            &event,
            &["receipt-1"],
        )
        .await;
        parity(&mut tx, plans::RD_COMPANY_GRANTS, &company, &["company"]).await;
        parity(
            &mut tx,
            plans::RD_COMPANY_GRANTS_FOR_SHARE,
            &company,
            &["company"],
        )
        .await;
        // purchase-command-boundary
        parity(
            &mut tx,
            plans::RD_PURCHASE_GRANT_IDS,
            &company,
            &["company"],
        )
        .await;
        parity(
            &mut tx,
            plans::RD_HOLDING_GRANT_PAIRS,
            &ReadScope::default(),
            &[],
        )
        .await;
        // projection
        parity(
            &mut tx,
            plans::RD_PRINCIPAL_COVERAGE,
            &ReadScope::default(),
            &[],
        )
        .await;
        parity(
            &mut tx,
            plans::RD_SNAPSHOT_HEADER_LOCK,
            &holding_month,
            &["holding", "2026-11"],
        )
        .await;
        parity(&mut tx, plans::RD_SNAPSHOT_HEADERS, &month, &["2026-11"]).await;
        parity(&mut tx, plans::RD_METER_ROWS, &month, &["2026-11"]).await;
        parity(&mut tx, plans::RD_CURRENT_SNAPSHOTS, &month, &["2026-11"]).await;
        parity(&mut tx, plans::RD_HISTORY_MONTHS, &holding, &["holding"]).await;
        parity(&mut tx, plans::RD_SEAT_COVERAGE, &ReadScope::default(), &[]).await;
        // The seat-event tail compares a bigint `captured_at`, so the fixture
        // binds it numerically and the native text bind must parse back.
        parity_num(&mut tx, plans::RD_SEAT_ASSIGNMENT_EVENTS, &end, &[END]).await;
        parity_num(&mut tx, plans::RD_SEAT_MEMBER_EVENTS, &end, &[END]).await;
        parity_num(&mut tx, plans::RD_SEAT_ROLE_EVENTS, &end, &[END]).await;
        tx.rollback().await.unwrap();
    })
    .await;
}
