//! Same-transaction parity for the Customer Authority portal support
//! response/thread and portal binding read tail
//! (`G4 / migrate.customer_authority.portal-read-port`).
//!
//! All eight registered plans are cut over: no TypeScript mirror of their SQL
//! remains, the mounted command-plan route resolves them from this registry,
//! and the native PostgreSQL adapters derive their executable `$n` form from
//! the same registry (`pg_sql`). The source tests below pin that contract
//! against the retained TypeScript bridge files and the Rust executable
//! adapters. The execution test then runs every plan with its ordered binds
//! on ONE freshly opened transaction over the same fixture rows, including an
//! uncommitted write. Nothing commits. The support source lease stays
//! independent and is never bound/executed; its sole SQL authority is the
//! lock-plan JSON contract bound into Rust by `native_lock_plan.rs`.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_customer_authority_server::public::portal_read as plans;
use erpx_customer_authority_server::public::{ReadScope, bind, pg_sql};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

/// Retained TypeScript bridge files and the native Rust executable adapters,
/// read at compile time for source parity.
const TS_NATIVE_OWNER: &str =
    include_str!("../../../modules/customer-authority/server/src/adapters/native-owner-read.ts");
const TS_SUPPORT_SOURCES: &str = include_str!(
    "../../../modules/customer-authority/server/src/adapters/portal-support-sources.ts"
);
const TS_ACCESS: &str =
    include_str!("../../../modules/customer-authority/server/src/adapters/portal-access.ts");
const TS_ATTACH: &str = include_str!(
    "../../../modules/customer-authority/server/src/adapters/attachments-portal-facts.ts"
);
const RUST_THREADS: &str = include_str!(
    "../../../modules/customer-authority/server/src/adapters/portal_support_threads_postgres.rs"
);
const RUST_COMMANDS: &str = include_str!(
    "../../../modules/customer-authority/server/src/adapters/portal_support_commands.rs"
);
const RUST_LOCK_PLAN: &str =
    include_str!("../../../modules/customer-authority/server/src/adapters/native_lock_plan.rs");
const RUST_LOCK_PLAN_JSON: &str = include_str!(
    "../../../modules/customer-authority/server/src/adapters/customer-authority-lock-plan-sources.json"
);

/// Compare SQL after collapsing all whitespace runs, so TypeScript template
/// newlines and indentation do not change token identity.
fn norm(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        // TypeScript template newlines after a comma introduce a space the
        // rendered native literal does not carry; token identity is unchanged.
        .replace(", ", ",")
}

/// Every registered plan is a closed, SELECT-only caller-unit statement whose
/// SQL is retired from TypeScript, binds through the owner adapter, and has a
/// derived executable PostgreSQL form numbered in wire order.
#[test]
fn native_plans_are_retired_from_typescript_and_bind_in_rust() {
    assert_eq!(plans::PLANS.len(), 8);
    let full = ReadScope {
        binding_id: Some("binding-1"),
        request_id: Some("request-1"),
        user_id: Some("customer"),
        email: Some("customer@example.invalid"),
        company_id: Some("company"),
        branch_id: Some("branch"),
        department_id: Some("department"),
    };
    let ts_sources = [TS_NATIVE_OWNER, TS_SUPPORT_SOURCES, TS_ACCESS, TS_ATTACH];
    for entry in plans::PLANS {
        let sql = entry.sql;
        assert!(sql.starts_with("SELECT "), "{}", entry.kind);
        assert!(!sql.contains(';'), "{}", entry.kind);
        for banned in ["INSERT", "DELETE", "LOCK TABLE", "pg_advisory"] {
            assert!(!sql.contains(banned), "{} contains {banned}", entry.kind);
        }
        assert_eq!(sql.matches('?').count(), entry.binds.len(), "{}", entry.kind);
        assert!(!entry.caller.is_empty(), "{}", entry.kind);
        assert!(!entry.authority.is_empty(), "{}", entry.kind);
        for source in ts_sources {
            assert!(
                !norm(source).contains(&norm(sql)),
                "{}: SQL must be retired from TypeScript",
                entry.kind
            );
        }
        let bound = bind(entry.kind, &full).unwrap_or_else(|e| panic!("{}: {e:?}", entry.kind));
        assert_eq!(bound.sql, sql, "{}", entry.kind);
        assert_eq!(bound.binds.len(), entry.binds.len(), "{}", entry.kind);
        let pg = pg_sql(entry.kind).unwrap_or_else(|| panic!("{}", entry.kind));
        assert!(!pg.contains('?'), "{}", entry.kind);
        assert_eq!(pg.matches('$').count(), entry.binds.len(), "{}", entry.kind);
    }
    // The native executable adapters derive their statements from this
    // registry instead of carrying second literals for these reads.
    for marker in [
        "plan_sql(RD_BINDING_IDENTITY_EXISTS)",
        "plan_sql(RD_SUPPORT_REQUEST_ID)",
        "plan_sql(RD_SUPPORT_THREADS)",
    ] {
        assert!(RUST_THREADS.contains(marker), "threads adapter: {marker}");
    }
    assert!(!RUST_THREADS.contains("LEFT JOIN LATERAL"));
    assert!(RUST_COMMANDS.contains("pg_sql(RD_SUPPORT_LATEST_RESPONSE)"));
    assert!(!RUST_COMMANDS.contains("WHERE request_id=$1 ORDER BY response_version DESC"));
    // The TypeScript bridge still plans sibling portal reads through the
    // mounted command-plan route (generic bridge, no SQL of its own).
    assert!(TS_NATIVE_OWNER.contains("nativePortalReadFirst"));
    assert!(TS_ACCESS.contains("'customer_authority_rd_portal_binding_scope'"));
    assert!(!TS_ACCESS.contains(".prepare("));
}

/// Dynamic shells and the support source lease are owner-owned text but are
/// never data-read plans: the native resolver rejects every one of them. The
/// lease's sole SQL authority is the lock-plan JSON contract bound into
/// Rust; the TypeScript shells that once rendered these fragments are retired.
#[test]
fn fragments_and_source_leases_stay_unbindable_and_lock_matches_native_lock_plan() {
    assert_eq!(plans::fragments().count(), 7);
    for name in plans::fragments() {
        let fragment = plans::fragment(name).expect("fragment");
        assert!(fragment.sql.contains("SELECT") || fragment.sql.contains("${"), "{name}");
        assert!(!fragment.source.is_empty(), "{name}");
        assert!(plans::plan(name).is_none(), "{name} is not a read plan");
        assert!(pg_sql(name).is_none(), "{name} has no executable form");
    }
    assert!(
        plans::fragments().any(|name| plans::fragment(name)
            .is_some_and(|f| f.sql.contains("customer_access_bindings")))
    );
    // Sibling portal reads are planned from the native registry by kind; the
    // old TypeScript shell builders are gone.
    assert!(TS_ATTACH.contains("customer_authority_rd_portal_binding_facts_staff"));
    assert!(TS_ATTACH.contains("customer_authority_rd_portal_binding_facts_external"));
    assert!(TS_ATTACH.contains("customer_authority_gd_portal_binding_version"));
    assert!(!TS_ATTACH.contains("portalBindingSource"));
    assert!(!TS_ACCESS.contains("portalBindingSource"));
    assert!(TS_SUPPORT_SOURCES.contains("CA_LOCK_PORTAL_SUPPORT_SOURCES"));
    assert!(!TS_SUPPORT_SOURCES.contains("LOCK TABLE"));
    assert!(!TS_SUPPORT_SOURCES.contains("to_regclass("));
    for name in [
        "portal-support.response-source",
        "portal-support.acknowledgement-source",
        "portal-support.closure-source",
    ] {
        let fragment = plans::fragment(name).expect("fragment");
        assert!(
            fragment.sql.contains("customer_portal_support_"),
            "{name}"
        );
    }
    assert_eq!(plans::LOCKS.len(), 1);
    for entry in plans::LOCKS {
        assert!(
            norm(RUST_LOCK_PLAN_JSON).contains(&norm(entry.sql)),
            "{}: lease SQL must match the lock-plan JSON contract",
            entry.name
        );
        assert!(
            RUST_LOCK_PLAN.contains("include_str!(\"customer-authority-lock-plan-sources.json\")"),
            "{}: native_lock_plan.rs must bind the JSON contract",
            entry.name
        );
        assert!(RUST_LOCK_PLAN.contains("ca_lock_plan_sql"), "{}", entry.name);
        assert!(entry.sql.contains("LOCK TABLE"), "{}", entry.name);
        assert!(plans::plan(entry.name).is_none(), "{}", entry.name);
        assert!(pg_sql(entry.name).is_none(), "{}", entry.name);
    }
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

/// Project every column through `to_jsonb` so mixed PG types compare as text.
async fn rows(conn: &mut PgConnection, sql: &str, values: &[Option<&str>]) -> Vec<String> {
    let wrapped = format!("SELECT to_jsonb(q)::text FROM ({}) q ORDER BY 1", pg(sql));
    let mut query = sqlx::query(AssertSqlSafe(wrapped));
    for value in values {
        query = match value {
            Some(v) => query.bind(*v),
            None => query.bind(Option::<&str>::None),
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
/// then run the exact plan on the caller's unit and require matching rows.
async fn parity(
    conn: &mut PgConnection,
    kind: &str,
    scope: &ReadScope<'_>,
    live_values: &[Option<&str>],
) {
    let plan = plans::plan(kind).expect("registered plan");
    let bound = bind(kind, scope).unwrap_or_else(|e| panic!("{kind}: {e:?}"));
    let expected: Vec<Option<String>> = live_values.iter().map(|v| v.map(str::to_owned)).collect();
    assert_eq!(bound.binds, expected, "{kind}: bind order");
    assert_eq!(bound.sql, plan.sql, "{kind}: exact SQL");
    let actual: Vec<Option<&str>> = bound.binds.iter().map(|v| v.as_deref()).collect();
    // Live and native run the identical statement with identical ordered binds
    // on the same transaction; the source-parity test above ties that statement
    // to the single native registry (no TypeScript mirror remains).
    let live_rows = rows(conn, plan.sql, live_values).await;
    let native_rows = rows(conn, bound.sql, &actual).await;
    assert!(!live_rows.is_empty(), "{kind}: fixture must return rows");
    assert_eq!(
        live_rows, native_rows,
        "{kind}: live and native rows must match"
    );
}

const DDL: &str = "\
CREATE TABLE commerce_orders(id text,company_id text,branch_id text,department_id text,kind text,number text,party_id text,warehouse_id text,currency text,order_date text,due_date text,note text,state text,subtotal_minor bigint,tax_minor bigint,source_id text,version bigint,created_by text,approved_by text,created_at bigint,updated_at bigint,price_list_id text,price_list_version bigint,discount_reason text,discount_approval_required boolean,discount_approved_by text,discount_approved_at bigint);\
CREATE TABLE customer_access_bindings(id text,company_id text,order_id text,customer_id text,email text,status text,expires_at bigint,version bigint,created_by text);\
CREATE TABLE customer_access_identities(binding_id text,user_id text,email text,bound_at bigint);\
CREATE TABLE customer_portal_actions(id text,company_id text,binding_id text,order_id text,customer_id text,user_id text,action text,note text,source_version bigint,status text,created_at bigint);\
CREATE TABLE customer_portal_support_responses(id text,request_id text,binding_id text,response_version bigint,message text,actor_id text,created_at bigint);\
CREATE TABLE customer_portal_support_acknowledgements(id text,request_id text,response_id text,created_at bigint);\
CREATE TABLE customer_portal_support_closures(id text,request_id text,created_at bigint);\
INSERT INTO commerce_orders VALUES ('order-1','company','branch',NULL,'quote','Q-1','party-1','warehouse-1','THB','2026-11-01','2026-11-08','','confirmed',1000,0,NULL,3,'creator','creator',100,300,NULL,NULL,NULL,FALSE,NULL,NULL);\
INSERT INTO customer_access_bindings VALUES ('binding-1','company','order-1','party-1','customer@example.invalid','approved',1800000600000,2,'creator');\
INSERT INTO customer_access_identities VALUES ('binding-1','customer','customer@example.invalid',100);\
INSERT INTO customer_portal_actions VALUES ('request-1','company','binding-1','order-1','party-1','customer','request_support','Original customer request',3,'recorded',100),('request-2','company','binding-1','order-1','party-1','customer','request_support','Second request',3,'recorded',120);\
INSERT INTO customer_portal_support_responses VALUES ('response-1','request-1','binding-1',1,'A reviewed response','manager',500);\
INSERT INTO customer_portal_support_acknowledgements VALUES ('ack-1','request-1','response-1',600);\
INSERT INTO customer_portal_support_closures VALUES ('closure-2','request-2',800);";

#[tokio::test]
async fn portal_support_and_binding_reads_match_native_rows_on_one_transaction() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!(
            "skipping native Customer Authority portal read parity: ERPX_TEST_ADMIN_URL absent"
        );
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
        sqlx::query("INSERT INTO customer_portal_support_responses VALUES ('response-2','request-1','binding-1',2,'A newer reviewed response','manager',550)")
            .execute(&mut *tx)
            .await
            .unwrap();

        let full = ReadScope {
            binding_id: Some("binding-1"),
            request_id: Some("request-1"),
            user_id: Some("customer"),
            email: Some("customer@example.invalid"),
            company_id: Some("company"),
            branch_id: Some("branch"),
            department_id: None,
        };
        let staff = ReadScope {
            binding_id: Some("binding-1"),
            company_id: Some("company"),
            ..ReadScope::default()
        };

        // portal-support
        parity(&mut tx, plans::RD_SUPPORT_INSTALLED, &ReadScope::default(), &[]).await;
        parity(
            &mut tx,
            plans::RD_SUPPORT_LATEST_RESPONSE,
            &full,
            &[Some("request-1")],
        )
        .await;
        parity(
            &mut tx,
            plans::RD_SUPPORT_REQUEST_SOURCE,
            &full,
            &[Some("request-1")],
        )
        .await;
        parity(
            &mut tx,
            plans::RD_SUPPORT_THREADS,
            &full,
            &[Some("binding-1"), Some("customer"), Some("customer")],
        )
        .await;
        parity(
            &mut tx,
            plans::RD_SUPPORT_THREADS,
            &staff,
            &[Some("binding-1"), None, None],
        )
        .await;
        parity(
            &mut tx,
            plans::RD_SUPPORT_REQUEST_ID,
            &full,
            &[Some("binding-1"), Some("customer")],
        )
        .await;
        parity(
            &mut tx,
            plans::RD_SUPPORT_STAFF_BINDING,
            &staff,
            &[
                Some("binding-1"),
                Some("company"),
                None,
                None,
                None,
                None,
            ],
        )
        .await;
        // portal-binding
        parity(
            &mut tx,
            plans::RD_BINDING_LOCK,
            &full,
            &[Some("binding-1"), Some("customer@example.invalid")],
        )
        .await;
        parity(
            &mut tx,
            plans::RD_BINDING_IDENTITY_EXISTS,
            &full,
            &[
                Some("binding-1"),
                Some("customer"),
                Some("customer@example.invalid"),
            ],
        )
        .await;

        tx.rollback().await.unwrap();
    })
    .await;
}
