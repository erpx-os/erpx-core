#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_files_server::public::business_evidence::{
    PgBusinessEvidenceFiles, PreparedBusinessEvidence, evidence_context, policy_fact,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{CompanyId, TimestampMillis};
use erpx_records_server::public::business_evidence::{
    BusinessEvidenceRequest, EvidencePolicyFact, prepare_business_evidence,
};
use sqlx::PgConnection;

const NOW: i64 = 1_800_000_000_000;
const FAR: i64 = 9_007_199_254_740_991;
const USER: &str = "linkguard-user";
const CHANGED: &str = "ATTACHMENT_TARGET_CHANGED";

fn company() -> CompanyId {
    CompanyId::new("company").unwrap()
}

async fn serial(c: &mut PgConnection) {
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(c)
        .await
        .unwrap();
}

struct SetSpec {
    id: &'static str,
    target_type: &'static str,
    target_id: &'static str,
    version: i64,
    purpose: &'static str,
    kind: &'static str,
    component_ref: &'static str,
}

const SETS: &[SetSpec] = &[
    SetSpec {
        id: "set-main",
        target_type: "stock_transfer",
        target_id: "transfer-1",
        version: 3,
        purpose: "dispatch_evidence",
        kind: "action",
        component_ref: "dispatch",
    },
    SetSpec {
        id: "set-receipt",
        target_type: "stock_transfer",
        target_id: "transfer-1",
        version: 3,
        purpose: "receipt_evidence",
        kind: "event",
        component_ref: "receive:line-1",
    },
    SetSpec {
        id: "set-direct",
        target_type: "inventory_transit",
        target_id: "transit-1",
        version: 1,
        purpose: "dispatch_evidence",
        kind: "action",
        component_ref: "dispatch",
    },
    SetSpec {
        id: "set-var-approver",
        target_type: "stock_transfer",
        target_id: "transfer-var-approver",
        version: 3,
        purpose: "dispatch_evidence",
        kind: "action",
        component_ref: "dispatch",
    },
    SetSpec {
        id: "set-var-src-wh",
        target_type: "stock_transfer",
        target_id: "transfer-var-src-wh",
        version: 3,
        purpose: "dispatch_evidence",
        kind: "action",
        component_ref: "dispatch",
    },
    SetSpec {
        id: "set-var-tgt-wh",
        target_type: "stock_transfer",
        target_id: "transfer-var-tgt-wh",
        version: 3,
        purpose: "dispatch_evidence",
        kind: "action",
        component_ref: "dispatch",
    },
    SetSpec {
        id: "set-var-src-br",
        target_type: "stock_transfer",
        target_id: "transfer-var-src-br",
        version: 3,
        purpose: "dispatch_evidence",
        kind: "action",
        component_ref: "dispatch",
    },
    SetSpec {
        id: "set-var-tgt-br",
        target_type: "stock_transfer",
        target_id: "transfer-var-tgt-br",
        version: 3,
        purpose: "dispatch_evidence",
        kind: "action",
        component_ref: "dispatch",
    },
];

async fn setup(pool: &DatabasePool) {
    let files = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
        MigrationTrack::HoldingWrite,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id)VALUES('company','company','company','Company','company');\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id)VALUES\
           ('branch','branch','branch','Branch','company','company','branch'),\
           ('branch-two','branch','branch-two','Second branch','company','company','branch-two'),\
           ('branch-other','branch','branch-other','Other branch','company','company','branch-other');\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at)VALUES('chart','company','Primary','THB','maker',0,0);\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,created_at,updated_at)VALUES\
           ('inventory-account','company','chart','100','Inventory','asset','THB',0,0);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name)VALUES\
           ('warehouse','company','branch','W1','Main warehouse'),\
           ('warehouse-two','company','branch-two','W2','Second warehouse'),\
           ('warehouse-three','company','branch','W3','Third warehouse');\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES\
           ('*','linkguard_operator','Linkguard operator',false,1,'active'),\
           ('*','linkguard_reader','Linkguard reader',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES\
           ('*','linkguard_operator',1,'[\"inventory.read\",\"inventory.prepare\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0),\
           ('*','linkguard_reader',1,'[\"inventory.read\"]','[]','[\"holding\",\"branch\"]','synthetic-fixture',0);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    for (id, role, scope_kind, scope_node) in [
        ("assignment-holding", "linkguard_operator", "holding", None),
        (
            "assignment-branch-source",
            "linkguard_operator",
            "branch",
            Some("branch"),
        ),
        (
            "assignment-branch-target",
            "linkguard_operator",
            "branch",
            Some("branch-two"),
        ),
        (
            "assignment-branch-other",
            "linkguard_operator",
            "branch",
            Some("branch-other"),
        ),
        (
            "assignment-department",
            "linkguard_operator",
            "department",
            Some("department-1"),
        ),
        ("assignment-reader", "linkguard_reader", "holding", None),
    ] {
        sqlx::query(
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind,scope_node_id)\
             VALUES($1,$2,$3,'[\"inventory\"]','company',0,$4,3,$5,$6)",
        )
        .bind(id)
        .bind(USER)
        .bind(role)
        .bind(FAR)
        .bind(scope_kind)
        .bind(scope_node)
        .execute(pool.raw())
        .await
        .unwrap();
    }
    seed_pair(
        pool,
        "transfer-1",
        "transit-1",
        "company",
        "approver",
        "warehouse",
        "branch",
        "warehouse-two",
        "branch-two",
        "warehouse",
        "branch",
        "warehouse-two",
        "branch-two",
        "TR-LG-1",
    )
    .await;
    seed_pair(
        pool,
        "transfer-foreign",
        "transit-foreign",
        "other-company",
        "approver",
        "warehouse",
        "branch",
        "warehouse-two",
        "branch-two",
        "warehouse",
        "branch",
        "warehouse-two",
        "branch-two",
        "TR-LG-F",
    )
    .await;
    seed_pair(
        pool,
        "transfer-var-approver",
        "transit-var-approver",
        "company",
        "approver",
        "warehouse",
        "branch",
        "warehouse-two",
        "branch-two",
        "warehouse",
        "branch",
        "warehouse-two",
        "branch-two",
        "TR-LG-A",
    )
    .await;
    sqlx::query(
        "UPDATE inventory_transit SET approved_by='other-approver' WHERE id='transit-var-approver'",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    seed_pair(
        pool,
        "transfer-var-src-wh",
        "transit-var-src-wh",
        "company",
        "approver",
        "warehouse",
        "branch",
        "warehouse-two",
        "branch-two",
        "warehouse-three",
        "branch",
        "warehouse-two",
        "branch-two",
        "TR-LG-B",
    )
    .await;
    seed_pair(
        pool,
        "transfer-var-tgt-wh",
        "transit-var-tgt-wh",
        "company",
        "approver",
        "warehouse",
        "branch",
        "warehouse-two",
        "branch-two",
        "warehouse",
        "branch",
        "warehouse-three",
        "branch-two",
        "TR-LG-C",
    )
    .await;
    seed_pair(
        pool,
        "transfer-var-src-br",
        "transit-var-src-br",
        "company",
        "approver",
        "warehouse",
        "branch",
        "warehouse-two",
        "branch-two",
        "warehouse",
        "branch-other",
        "warehouse-two",
        "branch-two",
        "TR-LG-D",
    )
    .await;
    seed_pair(
        pool,
        "transfer-var-tgt-br",
        "transit-var-tgt-br",
        "company",
        "approver",
        "warehouse",
        "branch",
        "warehouse-two",
        "branch-two",
        "warehouse",
        "branch",
        "warehouse-two",
        "branch-other",
        "TR-LG-E",
    )
    .await;
    for (index, spec) in SETS.iter().enumerate() {
        let n = index + 1;
        let upload = format!("upload-{n}");
        let attachment = format!("attachment-{n}");
        let link = format!("link-{n}");
        sqlx::query(
            "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) \
             VALUES($1,'holding','company','delivery',$2,'image/png',10,$3,'ready','fixture',4102444800000,0,0)",
        )
        .bind(&upload)
        .bind(format!("proof-{n}.png"))
        .bind(format!("staging-{n}"))
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) \
             VALUES($1,$2,'holding','company','delivery',$3,1,'proof.png','image/png',10,repeat('a',64),'fixture',0,'company','image/png','available',1,1)",
        )
        .bind(&attachment)
        .bind(&upload)
        .bind(format!("original-{n}"))
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at) \
             VALUES($1,'company',NULL,NULL,$2,$3,$4,$5,$6,$7,1,'internal','[]',1,2,'draft','fixture',0,0)",
        )
        .bind(spec.id)
        .bind(spec.target_type)
        .bind(spec.target_id)
        .bind(spec.kind)
        .bind(spec.component_ref)
        .bind(spec.purpose)
        .bind(spec.version)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) \
             VALUES($1,$2,$3,'draft','fixture',0,4102444800000)",
        )
        .bind(&link)
        .bind(spec.id)
        .bind(&attachment)
        .execute(pool.raw())
        .await
        .unwrap();
    }
}

#[allow(clippy::too_many_arguments)]
async fn seed_pair(
    pool: &DatabasePool,
    transfer: &str,
    transit: &str,
    company: &str,
    approver: &str,
    t_src_wh: &str,
    t_src_br: &str,
    t_tgt_wh: &str,
    t_tgt_br: &str,
    d_src_wh: &str,
    d_src_br: &str,
    d_tgt_wh: &str,
    d_tgt_br: &str,
    number: &str,
) {
    sqlx::query(
        "INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,submitted_at,posted_at,created_at,updated_at,delivery_mode,arrival_due_date) \
         VALUES($1,$2,$3,$5,$4,$6,1,1,$7,'2026-11-01','Guard leg','posted',3,5000,'maker','maker',$8,0,0,0,0,'transit','2026-11-10')",
    )
    .bind(transfer)
    .bind(company)
    .bind(t_src_wh)
    .bind(t_src_br)
    .bind(t_tgt_wh)
    .bind(t_tgt_br)
    .bind(number)
    .bind(approver)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,version,created_at,updated_at) \
         VALUES($1,$2,$3,$4,$6,$5,$7,'awaiting_dispatch','2026-11-10','THB','chart','inventory-account','maker',$8,1,0,0)",
    )
    .bind(transit)
    .bind(transfer)
    .bind(company)
    .bind(d_src_wh)
    .bind(d_src_br)
    .bind(d_tgt_wh)
    .bind(d_tgt_br)
    .bind(approver)
    .execute(pool.raw())
    .await
    .unwrap();
}

fn policies(target_type: &str, purpose: &str, kind: &str) -> Vec<EvidencePolicyFact> {
    vec![policy_fact(target_type, purpose, &[kind], 1)]
}

#[allow(clippy::too_many_arguments)]
fn req(
    set: &str,
    target_types: &[&str],
    target_id: &str,
    expected: i64,
    purpose: &str,
    kind: &str,
    component_ref: Option<&str>,
    binding_type: &str,
    command: &str,
    linked: Option<(Option<&str>, Option<i64>)>,
) -> BusinessEvidenceRequest {
    BusinessEvidenceRequest {
        attachment_set_ids: vec![set.to_owned()],
        target_types: target_types
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        contexts: vec![evidence_context(purpose, kind, component_ref)],
        target_id: target_id.to_owned(),
        expected_target_version: expected,
        command_id: command.to_owned(),
        binding_type: binding_type.to_owned(),
        binding_id: format!("{binding_type}-{target_id}"),
        linked_transit_id: linked.and_then(|pair| pair.0.map(str::to_owned)),
        linked_transit_version: linked.and_then(|pair| pair.1),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run(
    pool: &DatabasePool,
    set: &str,
    branch: Option<&str>,
    actor: &str,
    builder: Option<(&str, i64)>,
    policy_facts: Vec<EvidencePolicyFact>,
    request: BusinessEvidenceRequest,
) -> Result<PreparedBusinessEvidence, String> {
    let mut tx = pool.raw().begin().await.unwrap();
    serial(&mut tx).await;
    let files = PgBusinessEvidenceFiles::new(
        &mut tx,
        company(),
        actor.to_owned(),
        branch.map(str::to_owned),
        None,
        policy_facts,
        TimestampMillis::new(NOW),
    );
    let mut files = match builder {
        Some((assignment, version)) => {
            files.with_transit_parent_actor(assignment.to_owned(), version)
        }
        None => files,
    };
    let outcome = prepare_business_evidence(&mut files, request).await;
    match outcome {
        Ok(Some(prepared)) => {
            let state: String = sqlx::query_scalar("SELECT state FROM attachment_sets WHERE id=$1")
                .bind(set)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(state, "bound");
            let events: i64 =
                sqlx::query_scalar("SELECT count(*) FROM attachment_events WHERE set_id=$1")
                    .bind(set)
                    .fetch_one(&mut *tx)
                    .await
                    .unwrap();
            assert_eq!(events, 1);
            tx.rollback().await.unwrap();
            Ok(prepared)
        }
        Ok(None) => panic!("expected prepared evidence"),
        Err(PgTransactionError::Business(error)) => {
            let state: String = sqlx::query_scalar("SELECT state FROM attachment_sets WHERE id=$1")
                .bind(set)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(state, "draft");
            let links: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM attachment_links WHERE set_id=$1 AND state='bound'",
            )
            .bind(set)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(links, 0);
            let events: i64 =
                sqlx::query_scalar("SELECT count(*) FROM attachment_events WHERE set_id=$1")
                    .bind(set)
                    .fetch_one(&mut *tx)
                    .await
                    .unwrap();
            assert_eq!(events, 0);
            tx.rollback().await.unwrap();
            Err(error.code.to_owned())
        }
        Err(other) => panic!("unexpected error: {other:?}"),
    }
}

fn dispatch_req(
    set: &str,
    target_id: &str,
    expected: i64,
    command: &str,
    linked: Option<(Option<&str>, Option<i64>)>,
) -> BusinessEvidenceRequest {
    req(
        set,
        &["stock_transfer", "inventory_transfer"],
        target_id,
        expected,
        "dispatch_evidence",
        "action",
        Some("dispatch"),
        "inventory_transit_dispatch",
        command,
        linked,
    )
}

fn receipt_req(
    set: &str,
    command: &str,
    linked: Option<(Option<&str>, Option<i64>)>,
) -> BusinessEvidenceRequest {
    req(
        set,
        &["stock_transfer", "inventory_transfer"],
        "transfer-1",
        3,
        "receipt_evidence",
        "event",
        Some("receive:line-1"),
        "inventory_transit_receipt",
        command,
        linked,
    )
}

const HOLDING: Option<(&str, i64)> = Some(("assignment-holding", 3));
const GOOD_PAIR: Option<(Option<&str>, Option<i64>)> = Some((Some("transit-1"), Some(1)));

#[tokio::test]
async fn transit_linkguard_l1_admit_l2_stale_and_builder_absent() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let agent = policies("stock_transfer", "dispatch_evidence", "action");
        let prepared = run(
            &pool,
            "set-main",
            None,
            USER,
            HOLDING,
            agent.clone(),
            dispatch_req("set-main", "transfer-1", 3, "lg-l1", GOOD_PAIR),
        )
        .await
        .unwrap();
        assert_eq!(prepared.set_ids, ["set-main"]);
        assert_eq!(prepared.manifest.len(), 1);
        assert_eq!(prepared.target_id, "transfer-1");
        let stale = run(
            &pool,
            "set-main",
            None,
            USER,
            HOLDING,
            agent.clone(),
            dispatch_req(
                "set-main",
                "transfer-1",
                3,
                "lg-l2",
                Some((Some("transit-1"), Some(2))),
            ),
        )
        .await;
        assert_eq!(stale, Err(CHANGED.to_owned()));
        let absent = run(
            &pool,
            "set-main",
            None,
            USER,
            None,
            agent.clone(),
            dispatch_req("set-main", "transfer-1", 3, "lg-l2b", GOOD_PAIR),
        )
        .await;
        assert_eq!(absent, Err(CHANGED.to_owned()));
        let set_stale = run(
            &pool,
            "set-main",
            None,
            USER,
            HOLDING,
            agent.clone(),
            dispatch_req("set-main", "transfer-1", 99, "lg-l2c", GOOD_PAIR),
        )
        .await;
        assert_eq!(set_stale, Err("ATTACHMENT_SET_STALE".to_owned()));
        let retried = run(
            &pool,
            "set-main",
            None,
            USER,
            HOLDING,
            agent,
            dispatch_req("set-main", "transfer-1", 3, "lg-l2d", GOOD_PAIR),
        )
        .await
        .unwrap();
        assert_eq!(retried.command_id, "lg-l2d");
    })
    .await;
}

#[tokio::test]
async fn transit_linkguard_l3_status_l4_approver_l5_mismatch() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let agent = policies("stock_transfer", "dispatch_evidence", "action");
        sqlx::query("UPDATE inventory_transit SET status='in_transit' WHERE id='transit-1'")
            .execute(pool.raw())
            .await
            .unwrap();
        let not_awaiting = run(
            &pool,
            "set-main",
            None,
            USER,
            HOLDING,
            agent.clone(),
            dispatch_req("set-main", "transfer-1", 3, "lg-l3", GOOD_PAIR),
        )
        .await;
        assert_eq!(not_awaiting, Err(CHANGED.to_owned()));
        let plain_receipt = run(
            &pool,
            "set-receipt",
            None,
            USER,
            None,
            policies("stock_transfer", "receipt_evidence", "event"),
            receipt_req("set-receipt", "lg-l3r", None),
        )
        .await
        .unwrap();
        assert_eq!(plain_receipt.set_ids, ["set-receipt"]);
        for (set, transfer, transit, command) in [
            (
                "set-var-approver",
                "transfer-var-approver",
                "transit-var-approver",
                "lg-l4",
            ),
            (
                "set-var-src-wh",
                "transfer-var-src-wh",
                "transit-var-src-wh",
                "lg-l5a",
            ),
            (
                "set-var-tgt-wh",
                "transfer-var-tgt-wh",
                "transit-var-tgt-wh",
                "lg-l5b",
            ),
            (
                "set-var-src-br",
                "transfer-var-src-br",
                "transit-var-src-br",
                "lg-l5c",
            ),
            (
                "set-var-tgt-br",
                "transfer-var-tgt-br",
                "transit-var-tgt-br",
                "lg-l5d",
            ),
        ] {
            let rejected = run(
                &pool,
                set,
                None,
                USER,
                HOLDING,
                agent.clone(),
                dispatch_req(set, transfer, 3, command, Some((Some(transit), Some(1)))),
            )
            .await;
            assert_eq!(rejected, Err(CHANGED.to_owned()), "{set}");
        }
    })
    .await;
}

#[tokio::test]
async fn transit_linkguard_l6_scope_l7_actor_freshness() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let agent = policies("stock_transfer", "dispatch_evidence", "action");
        let other_branch = run(
            &pool,
            "set-main",
            Some("branch"),
            USER,
            Some(("assignment-branch-other", 3)),
            agent.clone(),
            dispatch_req("set-main", "transfer-1", 3, "lg-l6a", GOOD_PAIR),
        )
        .await;
        assert_eq!(other_branch, Err(CHANGED.to_owned()));
        let source_branch = run(
            &pool,
            "set-main",
            Some("branch"),
            USER,
            Some(("assignment-branch-source", 3)),
            agent.clone(),
            dispatch_req("set-main", "transfer-1", 3, "lg-l6b", GOOD_PAIR),
        )
        .await
        .unwrap();
        assert_eq!(source_branch.set_ids, ["set-main"]);
        let target_branch = run(
            &pool,
            "set-main",
            Some("branch-two"),
            USER,
            Some(("assignment-branch-target", 3)),
            agent.clone(),
            dispatch_req("set-main", "transfer-1", 3, "lg-l6c", GOOD_PAIR),
        )
        .await
        .unwrap();
        assert_eq!(target_branch.set_ids, ["set-main"]);
        let department = run(
            &pool,
            "set-main",
            None,
            USER,
            Some(("assignment-department", 3)),
            agent.clone(),
            dispatch_req("set-main", "transfer-1", 3, "lg-l6d", GOOD_PAIR),
        )
        .await;
        assert_eq!(department, Err(CHANGED.to_owned()));
        let stale_version = run(
            &pool,
            "set-main",
            None,
            USER,
            Some(("assignment-holding", 999)),
            agent.clone(),
            dispatch_req("set-main", "transfer-1", 3, "lg-l7a", GOOD_PAIR),
        )
        .await;
        assert_eq!(stale_version, Err(CHANGED.to_owned()));
        let wrong_user = run(
            &pool,
            "set-main",
            None,
            "other-user",
            HOLDING,
            agent.clone(),
            dispatch_req("set-main", "transfer-1", 3, "lg-l7b", GOOD_PAIR),
        )
        .await;
        assert_eq!(wrong_user, Err(CHANGED.to_owned()));
        let read_only = run(
            &pool,
            "set-main",
            None,
            USER,
            Some(("assignment-reader", 3)),
            agent,
            dispatch_req("set-main", "transfer-1", 3, "lg-l7c", GOOD_PAIR),
        )
        .await;
        assert_eq!(read_only, Err(CHANGED.to_owned()));
    })
    .await;
}

#[tokio::test]
async fn transit_linkguard_l8_receipt_gate_l9_direct_l10_cross_company_and_parity() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let agent = policies("stock_transfer", "dispatch_evidence", "action");
        sqlx::query("UPDATE inventory_transit SET status='in_transit' WHERE id='transit-1'")
            .execute(pool.raw())
            .await
            .unwrap();
        let receipt_with_pair = run(
            &pool,
            "set-receipt",
            None,
            USER,
            HOLDING,
            policies("stock_transfer", "receipt_evidence", "event"),
            receipt_req("set-receipt", "lg-l8", GOOD_PAIR),
        )
        .await
        .unwrap();
        assert_eq!(receipt_with_pair.set_ids, ["set-receipt"]);
        let direct = run(
            &pool,
            "set-direct",
            None,
            USER,
            None,
            policies("inventory_transit", "dispatch_evidence", "action"),
            req(
                "set-direct",
                &["inventory_transit"],
                "transit-1",
                1,
                "dispatch_evidence",
                "action",
                Some("dispatch"),
                "inventory_transit_dispatch",
                "lg-l9",
                GOOD_PAIR,
            ),
        )
        .await
        .unwrap();
        assert_eq!(direct.set_ids, ["set-direct"]);
        sqlx::query("UPDATE inventory_transit SET status='awaiting_dispatch' WHERE id='transit-1'")
            .execute(pool.raw())
            .await
            .unwrap();
        let foreign = run(
            &pool,
            "set-main",
            None,
            USER,
            HOLDING,
            agent.clone(),
            dispatch_req(
                "set-main",
                "transfer-1",
                3,
                "lg-l10",
                Some((Some("transit-foreign"), Some(1))),
            ),
        )
        .await;
        assert_eq!(foreign, Err(CHANGED.to_owned()));
        let zero_version = run(
            &pool,
            "set-main",
            None,
            USER,
            HOLDING,
            agent.clone(),
            dispatch_req(
                "set-main",
                "transfer-1",
                3,
                "lg-l10b",
                Some((Some("transit-1"), Some(0))),
            ),
        )
        .await
        .unwrap();
        assert_eq!(zero_version.set_ids, ["set-main"]);
        let empty_id = run(
            &pool,
            "set-main",
            None,
            USER,
            HOLDING,
            agent,
            dispatch_req(
                "set-main",
                "transfer-1",
                3,
                "lg-l10c",
                Some((Some(""), Some(1))),
            ),
        )
        .await
        .unwrap();
        assert_eq!(empty_id.set_ids, ["set-main"]);
    })
    .await;
}
