//! Same-transaction live-vs-native parity for the Marketing assets, form-content
//! and campaign-fact point reads (`G4 / migrate.marketing.read-ports`).
//!
//! The live TypeScript statements are copied verbatim below (and checked against
//! their source files). Each statement and the matching owner-local native plan
//! run on ONE freshly opened transaction over the same fixture rows, including
//! an uncommitted write. Both result projections must match. Nothing commits.
//! Callers of the retired statements below plan them on the native owner port
//! and execute the planned statement inside their own transaction.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_marketing_server::public::native_read::{self as plans, BindField};
use erpx_marketing_server::public::{bind, ReadScope};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

/// Retained TypeScript authority, read at compile time for source parity.
/// W177 census: the five point-read authorities pinned below were deleted in
/// 58dac1c709 with native successors (all RETIRE). They stay pinned absent
/// (see `live_statements_match_typescript_authority`) instead of being read.
/// OC738 likewise deleted the read-tail helper; the native registry owns the
/// asset point/list statements it used to emit, pinned byte-identically below.
const RETIRED_TS_TAIL: &str = "read-tail-sql.ts";
const RETIRED_TS_LOCAL: &str = "marketing-local-point-read-sql.ts";
const RETIRED_TS_LIST: &str = "marketing-company-list-sql.ts";
const RETIRED_TS_OWNER: &str = "owner-point-read-sql.ts";
const RETIRED_TS_FORM_HEAD: &str = "form-asset-read-head.ts";
const RETIRED_TS_CONTENT: &str = "public-form-content-source.ts";
const TS_MARKETING: &str =
    include_str!("../../../modules/marketing/server/src/adapters/marketing.ts");
const TS_CAMPAIGN: &str =
    include_str!("../../../modules/marketing/server/src/adapters/campaigns.ts");
const TS_FORM: &str =
    include_str!("../../../modules/marketing/server/src/adapters/public-form.ts");
const TS_PURCHASE: &str =
    include_str!("../../../modules/marketing/server/src/adapters/marketing-purchase-rows-sql.ts");
const TS_PURCHASE_COMMAND: &str =
    include_str!("../../../modules/marketing/server/src/adapters/purchases.ts");
const TS_PUBLIC_FORM: &str =
    include_str!("../../../modules/marketing/server/src/adapters/public-form.ts");
const TS_CRM_SOURCES: &str =
    include_str!("../../../modules/marketing/server/src/adapters/crm-purchase-sources.ts");
const TS_PACKAGE: &str =
    include_str!("../../../modules/marketing/server/src/adapters/package-obligations.ts");
const TS_SELECT_HEAD_JSON: &str =
    include_str!("../../../modules/marketing/server/src/adapters/marketing-select-head.json");

// Live statement literals emitted by the retained TypeScript helpers.
const LIVE_ASSET_POINT: &str = "SELECT * FROM marketing_assets WHERE id=? AND company_id=?";
const LIVE_ASSET_LIST: &str =
    "SELECT * FROM marketing_assets WHERE company_id=? ORDER BY updated_at DESC";
const LIVE_FORM_SOURCE: &str = "SELECT configuration_json FROM marketing_assets WHERE id=? AND company_id=? AND version=? AND kind='form' AND status='active'";
const LIVE_FORM_PUBLIC: &str = "SELECT id,company_id,name,version,preview_json,configuration_json FROM marketing_assets WHERE id=? AND kind='form' AND status='active'";
const LIVE_FORM_CONTENT_EXISTS: &str = "SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?";
const LIVE_FORM_CONTENT_ROW: &str = "SELECT id,version,preview_json FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?";
const LIVE_CAMPAIGN_EXISTS: &str = "SELECT 1 FROM marketing_campaigns WHERE id=? AND company_id=?";
const LIVE_CAMPAIGN_WITNESS: &str = "SELECT campaign.id,campaign.company_id,NULL::text branch_id,NULL::text department_id,to_jsonb(campaign) witness FROM marketing_campaigns campaign";
const LIVE_CAMPAIGN_COST_WITNESS: &str = "SELECT cost.id,cost.company_id,NULL::text branch_id,NULL::text department_id,to_jsonb(cost) witness FROM marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id";

macro_rules! package_obligations {
    () => {
        concat!(
            "WITH scope AS(SELECT ?::text company_id)\n SELECT 'asset' kind,a.id,to_jsonb(a) fact,a.status IN ('draft','active') OR NOT EXISTS(SELECT 1 FROM marketing_asset_events event WHERE event.asset_id=a.id AND event.version<=a.version AND event.status=a.status AND event.action=CASE a.status WHEN 'retired' THEN 'retire' WHEN 'rejected' THEN 'reject' END AND event.actor_id=a.reviewed_by AND (a.status<>'rejected' OR event.actor_id<>a.created_by) AND EXISTS(SELECT 1 FROM command_receipts command WHERE event.id='marketing-asset-event-'||command.command_id AND command.record_id=a.id AND command.operation='marketing.asset.'||event.action AND command.actor_id=event.actor_id AND command.authority_json::jsonb->>'companyId'=a.company_id AND command.result_json::jsonb->>'status'=a.status AND command.result_json::jsonb->>'version'=event.version::text)) pending FROM marketing_assets a,scope WHERE a.company_id=scope.company_id\n UNION ALL SELECT 'provider-callback-unresolved',a.id,to_jsonb(a),true FROM marketing_assets a,scope WHERE a.company_id=scope.company_id AND a.kind IN ('provider','domain') AND EXISTS(SELECT 1 FROM marketing_asset_events event WHERE event.asset_id=a.id AND event.action='activate')\n UNION ALL SELECT 'candidate',c.id,to_jsonb(c),NOT c.source_valid OR c.status<>'handed_off' FROM (",
            package_candidates!(),
            ") c,scope WHERE c.company_id=scope.company_id\n UNION ALL SELECT 'campaign',c.id,to_jsonb(c),false FROM marketing_campaigns c,scope WHERE c.company_id=scope.company_id\n UNION ALL SELECT 'campaign-cost-source',c.id,to_jsonb(c),NOT EXISTS(SELECT 1 FROM marketing_campaigns campaign WHERE campaign.id=c.campaign_id AND campaign.company_id=c.company_id) FROM marketing_campaign_costs c,scope WHERE c.company_id=scope.company_id\n UNION ALL SELECT 'public-receipt',receipt.key,to_jsonb(receipt),NOT c.source_valid OR receipt.request_hash!~'^[a-f0-9]{64}$' OR receipt.created_at<>c.created_at FROM marketing_public_receipts receipt JOIN (",
            package_candidates!(),
            ") c ON c.id=receipt.candidate_id CROSS JOIN scope WHERE c.company_id=scope.company_id ORDER BY kind,id"
        )
    };
}
macro_rules! package_candidates {
    () => {
        concat!(
            "SELECT c.*,valid.id IS NOT NULL AND EXISTS(SELECT 1 FROM marketing_assets form JOIN marketing_asset_events activated ON activated.asset_id=form.id AND activated.version=c.form_version AND activated.action='activate' AND activated.actor_id<>form.created_by JOIN command_receipts command ON activated.id='marketing-asset-event-'||command.command_id AND command.operation='marketing.asset.activate' AND command.record_id=form.id AND command.actor_id=activated.actor_id AND command.authority_json::jsonb->>'companyId'=c.company_id WHERE form.id=c.form_id AND form.company_id=c.company_id) source_valid FROM marketing_lead_candidates c LEFT JOIN (",
            crm_candidates!(),
            ") valid ON valid.id=c.id AND valid.company_id=c.company_id"
        )
    };
}
macro_rules! crm_candidates {
    () => {
        concat!(
            "SELECT candidate.* FROM marketing_lead_candidates candidate\n JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version\n JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'\n JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'\n WHERE length(trim(candidate.consent_evidence))>=3"
        )
    };
}
const LIVE_PACKAGE_OBLIGATIONS: &str = package_obligations!();
const LIVE_PUBLIC_SUBMISSION_RECEIPT_WITNESS: &str = concat!(
    "SELECT 1 FROM marketing_public_receipts receipt JOIN (",
    crm_candidates!(),
    ") candidate ON candidate.id=receipt.candidate_id WHERE receipt.key=? AND candidate.company_id=? AND candidate.form_id=? AND candidate.form_version=?"
);

const DDL: &str = "\
CREATE TABLE marketing_assets(id text primary key,company_id text not null,name text,version bigint,preview_json text,configuration_json text,kind text,status text,updated_at text);\
CREATE TABLE marketing_campaigns(id text primary key,company_id text not null,code text,name text,version bigint,created_at text);\
CREATE TABLE marketing_campaign_costs(id text primary key,company_id text not null,campaign_id text,cost_minor bigint,currency text);\
INSERT INTO marketing_assets VALUES ('form-1','company','Form One',3,'{\"preview\":\"p\"}','{\"f\":\"v\"}','form','active','2026-01-02'),('content-1','company','Content One',2,'{\"p\":\"c\"}','{\"c\":\"v\"}','content','active','2026-01-02'),('asset-1','company','Asset One',1,NULL,NULL,'asset','active','2026-01-01'),('form-foreign','other','Foreign',3,NULL,NULL,'form','active','2026-01-01');\
INSERT INTO marketing_campaigns VALUES ('campaign-1','company','C1','Campaign One',1,'2026-01-01'),('campaign-foreign','other','CF','Foreign',1,'2026-01-01');\
INSERT INTO marketing_campaign_costs VALUES ('cost-1','company','campaign-1',1000,'THB');\
CREATE TABLE marketing_lead_candidates(id text primary key,company_id text,form_id text,form_version bigint,consent_evidence text);\
CREATE TABLE marketing_asset_events(asset_id text,version bigint,action text,status text);\
CREATE TABLE marketing_engagement_events(candidate_id text,version bigint,event_type text);\
CREATE TABLE marketing_public_receipts(key text primary key,candidate_id text);\
INSERT INTO marketing_lead_candidates VALUES ('candidate-1','company','form-1',2,'consent-ok');\
INSERT INTO marketing_asset_events VALUES ('form-1',2,'activate','active');\
INSERT INTO marketing_engagement_events VALUES ('candidate-1',1,'form_submit');\
INSERT INTO marketing_public_receipts VALUES ('submission-1','candidate-1');";

/// Live statement literals must stay verbatim against the retained TS source.
#[test]
fn live_statements_match_typescript_authority() {
    // OC738 deleted the TS read-tail helper; the native registry now owns
    // the asset point/list statements, pinned byte-identically below.
    // W177: the five TS point-read authorities were deleted in 58dac1c709;
    // pin their absence and freeze the native successors byte-identically.
    let retired_absent = |file: &str| {
        !std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../modules/marketing/server/src/adapters")
            .join(file)
            .exists()
    };
    assert!(retired_absent(RETIRED_TS_TAIL), "{RETIRED_TS_TAIL}");
    assert!(retired_absent(RETIRED_TS_LOCAL), "{RETIRED_TS_LOCAL}");
    assert!(retired_absent(RETIRED_TS_LIST), "{RETIRED_TS_LIST}");
    assert!(retired_absent(RETIRED_TS_OWNER), "{RETIRED_TS_OWNER}");
    assert!(retired_absent(RETIRED_TS_FORM_HEAD), "{RETIRED_TS_FORM_HEAD}");
    assert!(retired_absent(RETIRED_TS_CONTENT), "{RETIRED_TS_CONTENT}");
    assert_eq!(plans::plan(plans::RD_ASSET_POINT).expect("registered plan").sql, LIVE_ASSET_POINT);
    assert_eq!(plans::plan(plans::RD_ASSET_LIST).expect("registered plan").sql, LIVE_ASSET_LIST);
    assert_eq!(plans::plan(plans::RD_FORM_CONTENT_ROW).expect("registered plan").sql, LIVE_FORM_CONTENT_ROW);
    // r55 cut the workspace asset point/list reads over to the native owner
    // read ports; no TypeScript fallback statement remains in the repository.
    assert!(TS_MARKETING.contains("nativeMarketingReadAll<Row>('marketing-asset-list',{companyId:a.companyId},write)"));
    assert!(TS_MARKETING.contains("nativeMarketingReadFirst<Row>('marketing-asset-point',{assetId:id,companyId:a.companyId},write)"));
    assert!(!TS_MARKETING.contains("nativeMarketingReadConfigured"));
    assert!(!TS_MARKETING.contains("marketingCompanyListSql('marketing_assets','')"));
    // r56 deleted the campaign-existence TS wrapper; 44f5bdfa0a dropped
    // the TS campaign-exists assertion (the native link-cost path asserts
    // it on the same connection) and 85cd02942b retired the legacy
    // campaign write path. The campaign consumer now reads through the
    // native statement route; no TS campaign-exists plan remains.
    assert!(TS_CAMPAIGN.contains("nativeMarketingStatement('marketing_campaigns_read',{actor:a})"));
    assert!(!TS_CAMPAIGN.contains("nativeMarketingPlan('campaign-exists')"));
    // cebd221069 moved the purchase-row fragments into the select-head
    // JSON contract; the TS module fills the contract frames per variant.
    // The filled frames still expand to the frozen witness statements.
    assert!(TS_PURCHASE.contains("fill(contract.purchaseRowsHead, { id, scope: spec.scope, witness: spec.witness })"));
    assert!(TS_PURCHASE.contains("marketingSelectHeadSql(head, tail)"));
    assert!(!TS_PURCHASE.contains("const head = `${id}.id,${id}.company_id,${spec.scope},${spec.witness} witness`"));
    assert!(TS_SELECT_HEAD_JSON.contains("{id}.id,{id}.company_id,{scope},{witness} witness"));
    assert!(TS_SELECT_HEAD_JSON.contains("NULL::text branch_id,NULL::text department_id"));
    assert!(TS_SELECT_HEAD_JSON.contains("to_jsonb(campaign)"));
    assert!(TS_SELECT_HEAD_JSON.contains("marketing_campaigns campaign"));
    assert!(TS_SELECT_HEAD_JSON.contains("to_jsonb(cost)"));
    assert!(TS_SELECT_HEAD_JSON.contains(
        "marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id"
    ));
    // r68 retires the FOR SHARE head: the form caller plans the closed lock
    // on the owner port and runs it on its own unit; the submission adapter
    // delegates to the native route, which owns its form-version lock.
    assert!(TS_FORM.contains("nativeMarketingLock('marketing-lock-form-content'"));
    assert!(TS_FORM.contains("{assetId:refs.contentAssetId,companyId}"));
    assert!(TS_PUBLIC_FORM.contains("readMarketingLane40ForCompany(LANE40_FORM_CONTENT_ROW,companyId,{assetId:refs.contentAssetId!,version:refs.contentVersion!})"));
    assert!(TS_PUBLIC_FORM.contains("LANE40_FORM_CONTENT_ROW"));
    assert!(!TS_PUBLIC_FORM.contains("marketingFormContentSql('id,version,preview_json')"));
    assert!(!TS_PUBLIC_FORM.contains("MARKETING_RD_FORM_PUBLIC"));
    // r67 delegates the candidate projection to the shared owner head; the
    // campaign id,company_id head is absent from the TS source (native-owned).
    assert!(TS_CRM_SOURCES.contains("marketingSelectHeadSql(contract.crmCandidateSourceHead,'')"));
    assert!(TS_SELECT_HEAD_JSON.contains("candidate.* FROM marketing_lead_candidates candidate"));
    assert!(!TS_CRM_SOURCES.contains("marketingSelectHeadSql('id,company_id',' FROM marketing_campaigns')"));
    assert!(!TS_CRM_SOURCES.contains("FROM marketing_campaigns"));
    assert!(!TS_CRM_SOURCES.contains("publicSubmissionReceiptWitness="));
    assert!(TS_CRM_SOURCES.contains("nativeMarketingLock('marketing-lock-crm-purchase-source-read'"));
    assert!(!TS_CRM_SOURCES.contains("SELECT candidate.* FROM marketing_lead_candidates"));
    assert!(!TS_CRM_SOURCES.contains("SELECT id,company_id FROM marketing_campaigns"));
    // The retired candidate SELECT family is now native-owned wholesale;
    // no TS candidate SQL remains in the package adapter. Its frozen byte
    // oracle above must still equal the registered native plan.
    assert!(!TS_PACKAGE.contains("marketingSelectHeadSql(`c.*,valid.id IS NOT NULL"));
    assert!(!TS_PACKAGE.contains("marketingPointExistsSql(`marketing_assets form"));
    assert!(!TS_PACKAGE.contains("FROM marketing_lead_candidates c LEFT JOIN"));
    assert!(!TS_PACKAGE.contains("candidates:`SELECT c.*"));
    assert!(TS_PACKAGE.contains("nativeMarketingReadAll<{kind:string;id:string;fact:unknown;pending:boolean}>('marketing-package-obligations'"));
    assert!(TS_PACKAGE.contains("nativeMarketingLock('marketing-lock-package-obligation'"));
    assert!(!TS_PACKAGE.contains("LOCK TABLE marketing_assets,"));
    assert!(!TS_PACKAGE.contains("WITH scope AS(SELECT ?::text company_id)\n SELECT 'asset' kind"));
}
/// r57 retired the command-receipt prior guard from TypeScript. Its frozen
/// statement must equal the registered native plan, and the caller plans it
/// before executing on its own locked transaction.
#[test]
fn retired_command_receipt_guard_is_byte_identical() {
    const LIVE: &str = "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
    let plan = plans::plan(plans::RD_COMMAND_RECEIPT_PRIOR).expect("registered plan");
    assert_eq!(plan.sql, LIVE);
    assert_eq!(
        plan.binds,
        &[
            BindField::CommandId,
            BindField::Operation,
            BindField::RecordId,
            BindField::ActorId,
            BindField::CompanyId,
        ]
    );
    assert_eq!(plan.sql.matches('?').count(), 5);
    assert!(!TS_PURCHASE_COMMAND.contains("SELECT 1 FROM command_receipts WHERE command_id=?"));
    assert!(TS_PURCHASE_COMMAND.contains("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'"));
}
/// The retired statement has no TypeScript literal left to read; the exact
/// former live statement is frozen here and must equal the registered plan.
#[test]
fn retired_package_obligations_statement_is_byte_identical() {
    let plan = plans::plan(plans::RD_PACKAGE_OBLIGATIONS).expect("registered plan");
    assert_eq!(plan.sql, LIVE_PACKAGE_OBLIGATIONS);
    assert_eq!(plan.sql.matches("SELECT ").count(), 17);
    assert_eq!(plan.binds.len(), 1);
    assert_eq!(plan.binds, &[BindField::CompanyId]);
}
/// The retired public-submission receipt witness has no live TypeScript
/// caller left; the frozen TS oracle above composes the exact former
/// statement, which must equal the registered native plan. W161 deleted
/// the last TS caller, so the plan is now native-owned with no consumer.
#[test]
fn retired_public_submission_receipt_witness_is_byte_identical() {
    let plan = plans::plan(plans::RD_PUBLIC_SUBMISSION_RECEIPT_WITNESS).expect("registered plan");
    assert_eq!(plan.sql, LIVE_PUBLIC_SUBMISSION_RECEIPT_WITNESS);
    assert_eq!(
        plan.binds,
        &[
            BindField::SubmissionKey,
            BindField::CompanyId,
            BindField::AssetId,
            BindField::Version,
        ]
    );
    assert_eq!(plan.sql.matches('?').count(), 4);
    // W161 deleted the public-form branch that read this witness to pick
    // purpose 'history'; load now always checks 'new-work' and no longer
    // imports the read helper. The purchase path never read the witness;
    // it guards replay on command-receipt-prior. Pin the honest absence:
    // the native plan stays registered with no TS consumer.
    assert!(!TS_PUBLIC_FORM.contains("marketing-public-submission-receipt-witness"));
    assert!(!TS_PUBLIC_FORM.contains("nativeMarketingReadFirst"));
    assert!(TS_PUBLIC_FORM.contains("purpose:'new-work'"));
    assert!(!TS_PUBLIC_FORM.contains("purpose:retained"));
    assert!(!TS_PURCHASE_COMMAND.contains("marketing-public-submission-receipt-witness"));
    assert!(TS_PURCHASE_COMMAND.contains("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'"));
    assert!(!TS_PUBLIC_FORM.contains("database.prepare(publicSubmissionReceiptWitness)"));
}

/// The registry must hold the exact statements the TypeScript caller runs.
#[test]
fn native_plans_match_live_typescript_statements() {
    let cases = [
        (plans::RD_ASSET_POINT, LIVE_ASSET_POINT),
        (plans::RD_ASSET_LIST, LIVE_ASSET_LIST),
        (plans::RD_FORM_SOURCE, LIVE_FORM_SOURCE),
        (plans::RD_FORM_PUBLIC, LIVE_FORM_PUBLIC),
        (plans::RD_FORM_CONTENT_EXISTS, LIVE_FORM_CONTENT_EXISTS),
        (plans::RD_FORM_CONTENT_ROW, LIVE_FORM_CONTENT_ROW),
        (plans::RD_CAMPAIGN_EXISTS, LIVE_CAMPAIGN_EXISTS),
        (plans::RD_CAMPAIGN_WITNESS, LIVE_CAMPAIGN_WITNESS),
        (plans::RD_CAMPAIGN_COST_WITNESS, LIVE_CAMPAIGN_COST_WITNESS),
        (plans::RD_PACKAGE_OBLIGATIONS, LIVE_PACKAGE_OBLIGATIONS),
        (
            plans::RD_PUBLIC_SUBMISSION_RECEIPT_WITNESS,
            LIVE_PUBLIC_SUBMISSION_RECEIPT_WITNESS,
        ),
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

/// A bind value with the same type the live TypeScript caller supplies.
#[derive(Clone, Copy)]
enum Val<'a> {
    Text(&'a str),
    Int(i64),
}

fn as_text(value: Val<'_>) -> String {
    match value {
        Val::Text(text) => text.to_owned(),
        Val::Int(number) => number.to_string(),
    }
}

/// Project every column through `to_jsonb` so mixed PG types compare as text.
async fn rows(conn: &mut PgConnection, sql: &str, values: &[Val<'_>]) -> Vec<String> {
    let wrapped = format!("SELECT to_jsonb(q)::text FROM ({}) q ORDER BY 1", pg(sql));
    let mut query = sqlx::query(AssertSqlSafe(wrapped));
    for &value in values {
        query = match value {
            Val::Text(text) => query.bind(text),
            Val::Int(number) => query.bind(number),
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

/// Run the live statement and the registered owner plan on the same unit and
/// require identical rows and identical ordered binds.
async fn parity(
    conn: &mut PgConnection,
    live: &str,
    live_values: &[Val<'_>],
    kind: &str,
    scope: &ReadScope<'_>,
) {
    let plan = plans::plan(kind).expect("registered plan");
    assert_eq!(plan.sql.trim(), live.trim(), "{kind}: exact SQL");
    let bound = bind(kind, scope).unwrap_or_else(|e| panic!("{kind}: {e:?}"));
    let expected: Vec<Option<String>> = live_values.iter().map(|&v| Some(as_text(v))).collect();
    assert_eq!(bound.binds, expected, "{kind}: bind order");
    let native_values: Vec<Val<'_>> = bound
        .binds
        .iter()
        .zip(plan.binds.iter())
        .map(|(value, field)| match field {
            BindField::Version => {
                Val::Int(value.as_deref().expect("integer version bind").parse().expect("integer version bind"))
            }
            _ => Val::Text(value.as_deref().expect("text bind")),
        })
        .collect();
    let live_rows = rows(conn, live, live_values).await;
    let native_rows = rows(conn, bound.sql, &native_values).await;
    assert!(!live_rows.is_empty(), "{kind}: fixture must return rows");
    assert_eq!(live_rows, native_rows, "{kind}: live and native rows must match");
}

#[tokio::test]
async fn assets_forms_and_campaign_facts_match_native_rows_on_one_transaction() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping native Marketing read parity: ERPX_TEST_ADMIN_URL absent");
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
        sqlx::query("UPDATE marketing_assets SET version=4 WHERE id='form-1'")
            .execute(&mut *tx)
            .await
            .unwrap();

        let asset_scope = ReadScope {
            asset_id: Some("asset-1"),
            company_id: Some("company"),
            ..ReadScope::default()
        };
        parity(
            &mut tx,
            LIVE_ASSET_POINT,
            &[Val::Text("asset-1"), Val::Text("company")],
            plans::RD_ASSET_POINT,
            &asset_scope,
        )
        .await;
        parity(
            &mut tx,
            LIVE_ASSET_LIST,
            &[Val::Text("company")],
            plans::RD_ASSET_LIST,
            &ReadScope {
                company_id: Some("company"),
                ..ReadScope::default()
            },
        )
        .await;
        let source_scope = ReadScope {
            asset_id: Some("form-1"),
            company_id: Some("company"),
            version: Some(4),
            ..ReadScope::default()
        };
        parity(
            &mut tx,
            LIVE_FORM_SOURCE,
            &[Val::Text("form-1"), Val::Text("company"), Val::Int(4)],
            plans::RD_FORM_SOURCE,
            &source_scope,
        )
        .await;
        parity(
            &mut tx,
            LIVE_FORM_PUBLIC,
            &[Val::Text("form-1")],
            plans::RD_FORM_PUBLIC,
            &ReadScope {
                asset_id: Some("form-1"),
                ..ReadScope::default()
            },
        )
        .await;
        let content_scope = ReadScope {
            asset_id: Some("content-1"),
            company_id: Some("company"),
            version: Some(2),
            ..ReadScope::default()
        };
        parity(
            &mut tx,
            LIVE_FORM_CONTENT_EXISTS,
            &[Val::Text("content-1"), Val::Text("company"), Val::Int(2)],
            plans::RD_FORM_CONTENT_EXISTS,
            &content_scope,
        )
        .await;
        parity(
            &mut tx,
            LIVE_FORM_CONTENT_ROW,
            &[Val::Text("content-1"), Val::Text("company"), Val::Int(2)],
            plans::RD_FORM_CONTENT_ROW,
            &content_scope,
        )
        .await;
        parity(
            &mut tx,
            LIVE_CAMPAIGN_EXISTS,
            &[Val::Text("campaign-1"), Val::Text("company")],
            plans::RD_CAMPAIGN_EXISTS,
            &ReadScope {
                company_id: Some("company"),
                campaign_id: Some("campaign-1"),
                ..ReadScope::default()
            },
        )
        .await;
        parity(
            &mut tx,
            LIVE_CAMPAIGN_WITNESS,
            &[],
            plans::RD_CAMPAIGN_WITNESS,
            &ReadScope::default(),
        )
        .await;
        parity(
            &mut tx,
            LIVE_CAMPAIGN_COST_WITNESS,
            &[],
            plans::RD_CAMPAIGN_COST_WITNESS,
            &ReadScope::default(),
        )
        .await;
        parity(
            &mut tx,
            LIVE_PUBLIC_SUBMISSION_RECEIPT_WITNESS,
            &[
                Val::Text("submission-1"),
                Val::Text("company"),
                Val::Text("form-1"),
                Val::Int(2),
            ],
            plans::RD_PUBLIC_SUBMISSION_RECEIPT_WITNESS,
            &ReadScope {
                submission_key: Some("submission-1"),
                company_id: Some("company"),
                asset_id: Some("form-1"),
                version: Some(2),
                ..ReadScope::default()
            },
        )
        .await;

        tx.rollback().await.unwrap();
    })
    .await;
}

const LANE40_DDL: &str = "\
CREATE TABLE marketing_assets(id text primary key,company_id text not null,name text,kind text,version bigint,status text);\
CREATE TABLE marketing_asset_events(asset_id text,version bigint,action text,status text);\
CREATE TABLE marketing_engagement_events(candidate_id text,version bigint,event_type text);\
CREATE TABLE marketing_lead_candidates(id text primary key,company_id text,branch_id text,department_id text,form_id text,form_version bigint,consent_evidence text,status text,attribution_json text,updated_at text);\
INSERT INTO marketing_assets VALUES ('form-1','company','Form One','form',3,'active');\
INSERT INTO marketing_asset_events VALUES ('form-1',2,'activate','active');\
INSERT INTO marketing_lead_candidates VALUES ('candidate-1','company',NULL,NULL,'form-1',2,'consent-ok','pending','{\"campaign\":\"Spring\",\"source\":\"Web\"}','2026-01-02'),('candidate-2','company',NULL,NULL,'form-1',2,'x','pending','{\"campaign\":\"Spring\",\"source\":\"Web\"}','2026-01-03');\
INSERT INTO marketing_engagement_events VALUES ('candidate-1',1,'form_submit'),('candidate-2',1,'form_submit');";

fn lane40_request(
    kind: &'static str,
) -> erpx_marketing_server::public::native_lane_40::Lane40Request {
    erpx_marketing_server::public::native_lane_40::Lane40Request {
        kind,
        company_id: "company".to_owned(),
        branch_id: None,
        department_id: None,
        record_id: None,
        asset_id: None,
        version: None,
        enforced: true,
        limit: Some(25),
    }
}

#[test]
fn lane40_production_sql_keeps_keyword_boundaries() {
    use erpx_marketing_server::public::native_lane_40::postgres::{
        campaign_summary_sql, candidate_list_sql,
    };
    let rendered = [
        candidate_list_sql(true, Some(25)),
        candidate_list_sql(false, None),
        campaign_summary_sql(true),
        campaign_summary_sql(false),
    ];
    for sql in &rendered {
        for fused in [
            "candidateJOIN",
            "form_versionJOIN",
            "native_candidateWHERE",
            "company_idFROM",
            "form_submit'WHERE",
            ")GROUP",
        ] {
            assert!(!sql.contains(fused), "fused token {fused}");
        }
        for separated in [
            "candidate JOIN marketing_assets",
            "candidate.form_version JOIN marketing_asset_events",
            "'form_submit' WHERE",
            "native_candidate WHERE",
        ] {
            assert!(sql.contains(separated), "missing {separated}");
        }
    }
    assert!(campaign_summary_sql(true).contains("company_id FROM marketing_lead_candidates"));
    assert!(campaign_summary_sql(true).contains(") GROUP BY 1,2"));
}

#[tokio::test]
async fn lane40_reader_executes_candidate_list_and_campaign_summary_on_postgres() {
    use erpx_marketing_server::public::native_lane_40::postgres::PgLane40Reader;
    use erpx_marketing_server::public::native_lane_40::{
        Lane40Reader, RD_CAMPAIGN_SUMMARY, RD_CANDIDATE_LIST,
    };
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping lane-40 reader parity: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    fixture::with_database(1, |pool| async move {
        sqlx::raw_sql(AssertSqlSafe(LANE40_DDL.to_owned()))
            .execute(pool.raw())
            .await
            .unwrap();
        let reader = PgLane40Reader::new(pool.clone());
        let listed = reader
            .read(lane40_request(RD_CANDIDATE_LIST))
            .await
            .expect("candidate-list read");
        assert_eq!(listed.rows.len(), 1);
        assert_eq!(listed.rows[0]["id"].as_str(), Some("candidate-1"));
        assert_eq!(listed.rows[0]["form_name"].as_str(), Some("Form One"));
        let summary = reader
            .read(lane40_request(RD_CAMPAIGN_SUMMARY))
            .await
            .expect("campaign-summary read");
        assert_eq!(summary.rows.len(), 1);
        let row = &summary.rows[0];
        assert_eq!(row["campaign"].as_str(), Some("Spring"));
        assert_eq!(row["source"].as_str(), Some("Web"));
        assert_eq!(row["captured"].as_i64(), Some(1));
        assert_eq!(row["pending"].as_i64(), Some(1));
        assert_eq!(row["handed_off"].as_i64(), Some(0));
        assert_eq!(row["rejected"].as_i64(), Some(0));
    })
    .await;
}
