//! Same-transaction live-vs-native parity for the Talent offer/candidate
//! read-plan family (`G4 / migrate.talent.offer-read-port`).
//!
//! For each caller-unit read, the exact live TypeScript statement and the
//! owner's registered `RD_*` plan run on ONE freshly opened transaction over
//! the same fixture rows. Both projections must match byte-for-byte, including
//! an uncommitted write made on that unit. Nothing here commits, no caller is
//! switched by this test and no composition mount or TS consumer is touched.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_talent_server::public::native_talent_read_sql::{
    read_statement, witness_guard_condition, GD_OFFER_SOURCE_IMAGE, GD_OFFER_SOURCE_IMAGE_FILE,
    RD_CANDIDATE_EVENTS, RD_CANDIDATE_SOURCE_IMAGE, RD_CANDIDATE_SOURCE_IMAGE_FILE,
    RD_OFFER_EVENTS, RD_OFFER_SOURCE_IMAGE, RD_OFFER_SOURCE_IMAGE_FILE,
    RD_REQUISITION_SOURCE_IMAGE, RD_REQUISITION_SOURCE_IMAGE_FILE,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

// Owner-local Talent tables only; TEXT columns keep every projection readable
// as a string so live and native rows can be compared column-for-column.
const DDL: &str = "\
CREATE TABLE talent_requisitions(id text primary key,company_id text not null,branch_id text,department_id text,job_title text,version text,status text,updated_at text);\
CREATE TABLE talent_applications(id text primary key,company_id text not null,requisition_id text,candidate_id text,owner_id text,version text,status text,updated_at text);\
CREATE TABLE talent_candidates(id text primary key,company_id text not null,legal_name text,email text,phone text,consent_evidence text,consented_at text,retention_until text,status text,created_by text,version text,created_at text,updated_at text);\
CREATE TABLE talent_candidate_events(id text primary key,candidate_id text not null,version text,action text,actor_id text,reason text,status text,created_at text);\
CREATE TABLE talent_offers(id text primary key,company_id text not null,application_id text not null,application_version text,currency text,base_amount_minor text,start_date text,expires_on text,terms text,status text,version text,created_at text,updated_at text);\
CREATE TABLE talent_offer_events(id text primary key,offer_id text not null,version text,action text,actor_id text,reason text,status text,created_at text);\
INSERT INTO talent_requisitions VALUES ('req-1','company-1','branch-1',NULL,'Service specialist','2','open','1');\
INSERT INTO talent_candidates VALUES ('cand-1','company-1','Anong Candidate','anong@example.test','0812345678','Signed consent','1','2027-01-01','active','recruiter','1','1','1');\
INSERT INTO talent_applications VALUES ('app-1','company-1','req-1','cand-1','recruiter','1','selected','1');\
INSERT INTO talent_offers VALUES ('offer-1','company-1','app-1','1','THB','4500050','2026-12-01','2026-12-15','Twelve-month contract','accepted','2','1','1');\
INSERT INTO talent_candidate_events VALUES ('cand-ev-1','cand-1','1','consent','recruiter','Candidate consent recorded','active','1');\
INSERT INTO talent_offer_events VALUES ('offer-ev-1','offer-1','1','approve-offer','reviewer','Independent approval','approved','1');\
CREATE TABLE assignments(id text primary key,company_id text,user_id text,scope_kind text,scope_node_id text);\
CREATE FUNCTION iam_assignment_active(text,bigint) RETURNS boolean LANGUAGE sql AS $$ SELECT $1='assign-1' $$;\
CREATE FUNCTION iam_principal_active(text,text,bigint) RETURNS boolean LANGUAGE sql AS $$ SELECT $1='recruiter' AND $2='company-1' $$;\
INSERT INTO assignments VALUES ('assign-1','company-1','recruiter','branch','branch-1')";

/// Live `talentOwnerSourceQuery` candidate image literals copied verbatim from
/// `modules/talent/server/src/adapters/purchases.ts` (file=false / file=true).
const LIVE_CANDIDATE_IMAGE: &str =
    "SELECT to_jsonb(c)::text image FROM talent_candidates c WHERE c.id=? AND c.company_id=?";
const LIVE_CANDIDATE_IMAGE_FILE: &str =
    "SELECT (to_jsonb(c)-'version'-'updated_at')::text image FROM talent_candidates c WHERE c.id=? AND c.company_id=?";
/// The candidate/offer event-history projections used by the TS detail reads,
/// mirroring the existing `talent_rd_application_events` shape.
const LIVE_CANDIDATE_EVENTS: &str =
    "SELECT * FROM talent_candidate_events WHERE candidate_id=? ORDER BY version";
const LIVE_OFFER_EVENTS: &str =
    "SELECT * FROM talent_offer_events WHERE offer_id=? ORDER BY version";
/// Live `talentOwnerSourceQuery` requisition image literals copied verbatim
/// from `modules/talent/server/src/adapters/purchases.ts` (file=false / true).
const LIVE_REQUISITION_IMAGE: &str =
    "SELECT to_jsonb(r)::text image FROM talent_requisitions r WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)";
const LIVE_REQUISITION_IMAGE_FILE: &str =
    "SELECT (to_jsonb(r)-'version'-'updated_at')::text image FROM talent_requisitions r WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)";
/// Retired TS `talentOwnerSourceQuery` offer composite image literals
/// (file=false / file=true), byte-identical to the registered owner plans.
const LIVE_OFFER_IMAGE: &str =
    "SELECT jsonb_build_object('record',to_jsonb(t),'application',to_jsonb(a),'requisition',to_jsonb(r),'candidate',to_jsonb(c),'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment WHERE owner_assignment.company_id=a.company_id AND owner_assignment.user_id=a.owner_id AND iam_assignment_active(owner_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(owner_assignment.user_id,owner_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (owner_assignment.scope_kind='holding' OR owner_assignment.scope_kind='branch' AND owner_assignment.scope_node_id=r.branch_id OR owner_assignment.scope_kind='department' AND owner_assignment.scope_node_id=r.department_id)))::text image FROM talent_offers t JOIN talent_applications a ON a.id=t.application_id AND a.company_id=t.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id  WHERE t.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND t.application_version<=a.version";
const LIVE_OFFER_IMAGE_FILE: &str =
    "SELECT jsonb_build_object('record',to_jsonb(t)-'version'-'updated_at','application',to_jsonb(a),'requisition',to_jsonb(r),'candidate',to_jsonb(c),'ownerEligible',EXISTS(SELECT 1 FROM assignments owner_assignment WHERE owner_assignment.company_id=a.company_id AND owner_assignment.user_id=a.owner_id AND iam_assignment_active(owner_assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(owner_assignment.user_id,owner_assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (owner_assignment.scope_kind='holding' OR owner_assignment.scope_kind='branch' AND owner_assignment.scope_node_id=r.branch_id OR owner_assignment.scope_kind='department' AND owner_assignment.scope_node_id=r.department_id)))::text image FROM talent_offers t JOIN talent_applications a ON a.id=t.application_id AND a.company_id=t.company_id JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id  WHERE t.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?) AND t.application_version<=a.version";

/// The runtime binds `?` positionally; convert to Postgres `$n` for direct
/// execution. No registered statement contains a literal `?` in its SQL text
/// beyond these positional placeholders.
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

async fn rows(
    conn: &mut PgConnection,
    sql: &str,
    values: &[Option<String>],
) -> Vec<Vec<Option<String>>> {
    let mut query = sqlx::query(AssertSqlSafe(pg(sql)));
    for value in values {
        query = query.bind(value.clone());
    }
    query
        .fetch_all(&mut *conn)
        .await
        .unwrap()
        .iter()
        .map(|row| {
            (0..row.columns().len())
                .map(|index| row.get::<Option<String>, _>(index))
                .collect()
        })
        .collect()
}

/// Run the live statement and the registered owner plan on the same unit and
/// require exact SQL, exact ordered binds and identical rows.
async fn parity(
    conn: &mut PgConnection,
    live_sql: &str,
    live_values: Vec<Option<String>>,
    kind: &str,
) {
    let statement = read_statement(kind).unwrap_or_else(|| panic!("{kind}: unregistered owner read"));
    assert_eq!(statement.sql.trim(), live_sql.trim(), "{kind}: exact SQL");
    assert_eq!(statement.bind_count, live_values.len(), "{kind}: bind count");
    let live = rows(conn, live_sql, &live_values).await;
    let native = rows(conn, statement.sql, &live_values).await;
    assert!(!live.is_empty(), "{kind}: fixture must return rows");
    assert_eq!(live, native, "{kind}: live and native rows must match");
}

#[tokio::test]
async fn offer_and_candidate_reads_match_native_plans_on_one_transaction() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping Talent offer/candidate read parity: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(1, |pool| async move {
        sqlx::raw_sql(AssertSqlSafe(DDL.to_owned()))
            .execute(pool.raw())
            .await
            .unwrap();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut tx = conn.begin().await.unwrap();

        // Uncommitted writes on this unit must be visible to both sides.
        sqlx::query("INSERT INTO talent_candidate_events VALUES ('cand-ev-2','cand-1','2','hold','legal-a','Privacy hold recorded','active','2')")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("INSERT INTO talent_offer_events VALUES ('offer-ev-2','offer-1','2','accept-offer','recruiter','Candidate accepted','accepted','2')")
            .execute(&mut *tx)
            .await
            .unwrap();

        parity(
            &mut tx,
            LIVE_CANDIDATE_IMAGE,
            vec![Some("cand-1".into()), Some("company-1".into())],
            RD_CANDIDATE_SOURCE_IMAGE,
        )
        .await;
        parity(
            &mut tx,
            LIVE_CANDIDATE_IMAGE_FILE,
            vec![Some("cand-1".into()), Some("company-1".into())],
            RD_CANDIDATE_SOURCE_IMAGE_FILE,
        )
        .await;
        parity(
            &mut tx,
            LIVE_CANDIDATE_EVENTS,
            vec![Some("cand-1".into())],
            RD_CANDIDATE_EVENTS,
        )
        .await;
        parity(
            &mut tx,
            LIVE_OFFER_EVENTS,
            vec![Some("offer-1".into())],
            RD_OFFER_EVENTS,
        )
        .await;
        let requisition_values = vec![
            Some("req-1".into()),
            Some("company-1".into()),
            Some("branch-1".into()),
            Some("branch-1".into()),
            None,
            None,
        ];
        parity(
            &mut tx,
            LIVE_REQUISITION_IMAGE,
            requisition_values.clone(),
            RD_REQUISITION_SOURCE_IMAGE,
        )
        .await;
        parity(
            &mut tx,
            LIVE_REQUISITION_IMAGE_FILE,
            requisition_values.clone(),
            RD_REQUISITION_SOURCE_IMAGE_FILE,
        )
        .await;

        // The candidate image exposes the full source row; the file variant
        // strips version/updated_at; event history is version-ordered.
        let full = rows(&mut tx, LIVE_CANDIDATE_IMAGE, &[Some("cand-1".into()), Some("company-1".into())]).await;
        let file = rows(&mut tx, LIVE_CANDIDATE_IMAGE_FILE, &[Some("cand-1".into()), Some("company-1".into())]).await;
        assert!(full[0][0].as_deref().unwrap().contains("Anong Candidate"));
        assert!(full[0][0].as_deref().unwrap().contains("\"version\""));
        assert!(file[0][0].as_deref().unwrap().contains("Anong Candidate"));
        assert!(!file[0][0].as_deref().unwrap().contains("\"version\""));
        let events = rows(&mut tx, LIVE_OFFER_EVENTS, &[Some("offer-1".into())]).await;
        assert_eq!(events.len(), 2);
        assert_eq!(events[0][2].as_deref(), Some("1"));
        assert_eq!(events[1][2].as_deref(), Some("2"));
        let req_full = rows(&mut tx, LIVE_REQUISITION_IMAGE, &requisition_values).await;
        let req_file = rows(&mut tx, LIVE_REQUISITION_IMAGE_FILE, &requisition_values).await;
        assert!(req_full[0][0].as_deref().unwrap().contains("Service specialist"));
        assert!(req_full[0][0].as_deref().unwrap().contains("\"version\""));
        assert!(req_file[0][0].as_deref().unwrap().contains("Service specialist"));
        assert!(!req_file[0][0].as_deref().unwrap().contains("\"version\""));

        // Offer composite image (record/application/requisition/candidate plus
        // the owner-eligibility witness), both the full and file-stripped
        // variants, on the same six positional binds as every owner image.
        let offer_values = vec![
            Some("offer-1".into()),
            Some("company-1".into()),
            Some("branch-1".into()),
            Some("branch-1".into()),
            None,
            None,
        ];
        parity(
            &mut tx,
            LIVE_OFFER_IMAGE,
            offer_values.clone(),
            RD_OFFER_SOURCE_IMAGE,
        )
        .await;
        parity(
            &mut tx,
            LIVE_OFFER_IMAGE_FILE,
            offer_values.clone(),
            RD_OFFER_SOURCE_IMAGE_FILE,
        )
        .await;
        let offer_full = rows(&mut tx, LIVE_OFFER_IMAGE, &offer_values).await;
        let offer_file = rows(&mut tx, LIVE_OFFER_IMAGE_FILE, &offer_values).await;
        let offer_full = offer_full[0][0].as_deref().unwrap();
        let offer_file = offer_file[0][0].as_deref().unwrap();
        assert!(offer_full.contains("Twelve-month contract"), "{offer_full}");
        assert!(offer_full.contains("\"ownerEligible\": true"), "{offer_full}");
        assert!(offer_file.contains("Twelve-month contract"), "{offer_file}");
        assert!(offer_file.contains("\"ownerEligible\": true"), "{offer_file}");
        // The file variant strips exactly the record version/updated_at.
        assert_eq!(
            offer_full.matches("\"version\"").count(),
            offer_file.matches("\"version\"").count() + 1,
            "file image must strip only the offer record version"
        );
        assert_eq!(
            offer_full.matches("\"updated_at\"").count(),
            offer_file.matches("\"updated_at\"").count() + 1,
            "file image must strip only the offer record updated_at"
        );

        // Deferred witness guard: the registered owner condition is the exact
        // image read wrapped in the fixed witness comparison (binds + witness).
        for (guard_kind, live_sql) in [
            (GD_OFFER_SOURCE_IMAGE, LIVE_OFFER_IMAGE),
            (GD_OFFER_SOURCE_IMAGE_FILE, LIVE_OFFER_IMAGE_FILE),
        ] {
            let (condition, binds) =
                witness_guard_condition(guard_kind).expect("registered offer witness guard");
            assert_eq!(condition, format!("({live_sql})=?"), "{guard_kind}");
            assert_eq!(binds, 7, "{guard_kind}");
            let witness = rows(&mut tx, live_sql, &offer_values).await[0][0]
                .clone()
                .unwrap();
            let mut guard_values = offer_values.clone();
            guard_values.push(Some(witness.clone()));
            let held = rows(
                &mut tx,
                &format!("SELECT ({condition})::text"),
                &guard_values,
            )
            .await;
            assert_eq!(held[0][0].as_deref(), Some("true"), "{guard_kind}");
            let tampered = format!("{witness}x");
            guard_values[6] = Some(tampered);
            let broken = rows(
                &mut tx,
                &format!("SELECT ({condition})::text"),
                &guard_values,
            )
            .await;
            assert_eq!(broken[0][0].as_deref(), Some("false"), "{guard_kind}");
        }

        // An uncommitted offer write on this unit invalidates the captured
        // witness: the deferred guard must stop holding on the same unit.
        let (condition, _) =
            witness_guard_condition(GD_OFFER_SOURCE_IMAGE).expect("offer witness guard");
        let mut stale_values = offer_values.clone();
        stale_values.push(Some(offer_full.to_owned()));
        sqlx::query("UPDATE talent_offers SET terms='Amended contract terms' WHERE id='offer-1'")
            .execute(&mut *tx)
            .await
            .unwrap();
        let stale = rows(
            &mut tx,
            &format!("SELECT ({condition})::text"),
            &stale_values,
        )
        .await;
        assert_eq!(stale[0][0].as_deref(), Some("false"));

        // Cross-company and cross-branch scopes return no offer image on
        // either side (Holding/Company and branch isolation).
        for scoped in [
            vec![
                Some("offer-1".into()),
                Some("company-2".into()),
                Some("branch-1".into()),
                Some("branch-1".into()),
                None,
                None,
            ],
            vec![
                Some("offer-1".into()),
                Some("company-1".into()),
                Some("branch-9".into()),
                Some("branch-9".into()),
                None,
                None,
            ],
        ] {
            assert!(rows(&mut tx, LIVE_OFFER_IMAGE, &scoped).await.is_empty());
            let native_sql = read_statement(RD_OFFER_SOURCE_IMAGE).unwrap().sql;
            assert!(rows(&mut tx, native_sql, &scoped).await.is_empty());
        }

        // A wrong company scope returns no rows on both sides (isolation).
        let miss = rows(&mut tx, LIVE_CANDIDATE_IMAGE, &[Some("cand-1".into()), Some("company-2".into())]).await;
        assert!(miss.is_empty());

        tx.rollback().await.unwrap();
    })
    .await;
}

#[test]
fn unknown_offer_candidate_read_kinds_fail_closed() {
    assert!(read_statement("SELECT * FROM talent_offers").is_none());
    assert!(read_statement("talent_rd_unknown").is_none());
    for kind in [
        RD_CANDIDATE_SOURCE_IMAGE,
        RD_CANDIDATE_SOURCE_IMAGE_FILE,
        RD_CANDIDATE_EVENTS,
        RD_OFFER_EVENTS,
        RD_REQUISITION_SOURCE_IMAGE,
        RD_REQUISITION_SOURCE_IMAGE_FILE,
        RD_OFFER_SOURCE_IMAGE,
        RD_OFFER_SOURCE_IMAGE_FILE,
    ] {
        assert!(read_statement(kind).is_some());
    }
    // Offer witness guards resolve only through the guard registry: the bare
    // image reads are not witness guards and forged kinds fail closed.
    for guard_kind in [GD_OFFER_SOURCE_IMAGE, GD_OFFER_SOURCE_IMAGE_FILE] {
        let (condition, binds) =
            witness_guard_condition(guard_kind).expect("registered offer witness guard");
        assert_eq!(binds, 7, "{guard_kind}");
        assert!(condition.starts_with("(SELECT jsonb_build_object('record'"), "{guard_kind}");
        assert!(condition.ends_with(")=?"), "{guard_kind}");
        assert!(read_statement(guard_kind).is_none(), "{guard_kind}");
    }
    for read_kind in [RD_OFFER_SOURCE_IMAGE, RD_OFFER_SOURCE_IMAGE_FILE] {
        assert!(witness_guard_condition(read_kind).is_none(), "{read_kind}");
    }
    assert!(witness_guard_condition("talent_gd_offer_source_image_missing").is_none());
    assert!(witness_guard_condition("talent_gd_offer_source_image_file_missing").is_none());
}
