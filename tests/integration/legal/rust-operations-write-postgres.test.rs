//! Native Legal write-composing operations (`import.commit`,
//! `template.apply`, `request.convert`, `revision.create`) over leased
//! PostgreSQL: sub-command composition, replay, receipts and gate order.
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_legal_server::public::auxiliary::LegalAuxiliaryActor;
use erpx_legal_server::public::legal_records::{
    LegalRecordsActor, LegalRegisterQuery, read_legal_register,
};
use erpx_legal_server::public::operations::{
    OperationsError, execute_operations, execute_operations_write, preview_import,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{AssignmentId, CommandKey, CompanyId, HoldingId, UserId};
use serde_json::{Value, json};

fn actor(user: &str, permissions: &[&str]) -> LegalAuxiliaryActor {
    LegalAuxiliaryActor {
        user_id: UserId::new(user).unwrap(),
        assignment_id: AssignmentId::new(format!("assignment-{user}")).unwrap(),
        holding_id: HoldingId::new("holding-a").unwrap(),
        company_id: CompanyId::new("company-a").unwrap(),
        branch_id: None,
        department_id: None,
        role: "legal_manager".into(),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
    }
}

fn manager() -> LegalAuxiliaryActor {
    actor("user-one", &["legal.read", "legal.create", "legal.edit"])
}

fn key(value: &str) -> CommandKey {
    CommandKey::new(value).unwrap()
}

fn records_actor() -> LegalRecordsActor {
    LegalRecordsActor {
        holding_id: HoldingId::new("holding-a").unwrap(),
        holding_slug: "acme".into(),
        company_id: CompanyId::new("company-a").unwrap(),
        user_id: UserId::new("user-one").unwrap(),
        assignment_id: AssignmentId::new("assignment-user-one").unwrap(),
        branch_id: None,
        department_id: None,
        role: "legal_manager".into(),
        permissions: ["legal.read", "legal.create", "legal.edit"]
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        actor_json: "{}".into(),
    }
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
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status) \
         VALUES('company-a','company','acme','Synthetic Company',NULL,'company-a','active'); \
         INSERT INTO legal_settings(company_id,enabled) VALUES('company-a',true); \
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) \
         VALUES('assignment-user-one','user-one','legal_manager','[\"legal\"]','company-a',NULL,0,9007199254740991,NULL,1,'holding',NULL,NULL,'legacy',NULL); \
         INSERT INTO legal_items(id,company_id,branch_id,department_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,due_date,owner_id,created_by,state,version,created_at,updated_at) VALUES \
           ('template-1','company-a',NULL,NULL,'template','Supply agreement template','Template body source','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'user-one','user-one','approved',1,0,0), \
           ('target-1','company-a',NULL,NULL,'contract','Target agreement','Draft target','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'user-one','user-one','draft',1,0,0), \
           ('request-1','company-a',NULL,NULL,'request','Advice question','Confidential question','confidential','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'user-one','user-one','draft',2,0,0), \
           ('contract-1','company-a',NULL,NULL,'contract','Supply agreement','Current agreement','internal','TH','Thailand','th','THB','Asia/Bangkok','normal','2027-06-01','user-one','user-one','active',3,0,0), \
           ('matter-1','company-a',NULL,NULL,'matter','Open matter','A matter','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'user-one','user-one','active',1,0,0); \
         INSERT INTO legal_templates(item_id,data) VALUES('template-1','{\"templateType\":\"MSA\",\"body\":\"Dear {{name}}, welcome aboard.\",\"variables\":\"name\"}'); \
         INSERT INTO legal_contracts(item_id,data) VALUES \
           ('target-1','{\"contractType\":\"MSA\",\"parties\":\"Acme and Beta\"}'), \
           ('contract-1','{\"contractType\":\"MSA\",\"parties\":\"Acme and Beta\",\"value\":1500}'); \
         INSERT INTO legal_requests(item_id,data) VALUES('request-1','{\"requestType\":\"advice\",\"question\":\"Can we sign?\"}'); \
         INSERT INTO legal_matters(item_id,data) VALUES('matter-1','{\"parties\":\"Acme\"}'); \
         INSERT INTO legal_members(item_id,user_id,access) VALUES \
           ('target-1','user-one','edit'),('request-1','user-one','edit'), \
           ('contract-1','user-one','edit'),('matter-1','user-one','edit'),('template-1','user-one','edit');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn business_code(error: OperationsError) -> String {
    match error {
        OperationsError::Business(error) => error.code.to_owned(),
        OperationsError::Persistence(_) => "persistence".to_owned(),
    }
}

async fn scalar(pool: &DatabasePool, sql: &'static str) -> i64 {
    sqlx::query_scalar::<_, i64>(sql)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn execute(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    key_value: &str,
    hash: &str,
    body: &Value,
) -> Result<Value, OperationsError> {
    execute_operations_write(pool, actor, "acme", &key(key_value), hash, body, 1000).await
}

#[tokio::test]
async fn template_apply_renders_document_links_and_replays() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let body = json!({
            "action": "template.apply", "id": "target-1", "expectedVersion": 1,
            "templateId": "template-1", "values": {"name": "Acme"}
        });
        let out = execute(&pool, &manager(), "template-apply-key-1", "hash-t1", &body)
            .await
            .unwrap();
        assert_eq!(out["id"], "target-1");
        assert_eq!(out["version"], 2);
        let rendered: String = sqlx::query_scalar(
            "SELECT body FROM legal_documents WHERE item_id='target-1' ORDER BY version DESC LIMIT 1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(rendered, "Dear Acme, welcome aboard.");
        let doc_name: String = sqlx::query_scalar(
            "SELECT name FROM legal_documents WHERE item_id='target-1' ORDER BY version DESC LIMIT 1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(doc_name, "Supply agreement template");
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_links WHERE source_id='target-1' AND target_id='template-1' AND relation='derived'",
            )
            .await,
            1
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE operation='legal.document'",
            )
            .await,
            1
        );

        // Replay: same key and hash returns the retained result, no new version.
        let replay = execute(&pool, &manager(), "template-apply-key-1", "hash-t1", &body)
            .await
            .unwrap();
        assert_eq!(replay, out);
        assert_eq!(
            scalar(&pool, "SELECT count(*) FROM legal_documents WHERE item_id='target-1'").await,
            1
        );

        // Missing variable and missing edit permission write nothing.
        let missing = json!({
            "action": "template.apply", "id": "target-1", "expectedVersion": 2,
            "templateId": "template-1", "values": {}
        });
        let error = execute(&pool, &manager(), "template-apply-key-2", "hash-t2", &missing)
            .await
            .unwrap_err();
        assert_eq!(business_code(error), "LEGAL_INVALID");
        let denied = execute(
            &pool,
            &actor("user-one", &["legal.read"]),
            "template-apply-key-3",
            "hash-t3",
            &body,
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(denied), "PERMISSION_REQUIRED");
        assert_eq!(
            scalar(&pool, "SELECT count(*) FROM legal_documents WHERE item_id='target-1'").await,
            1
        );
        assert_eq!(
            scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='target-1'").await,
            2
        );
    })
    .await;
}

#[tokio::test]
async fn import_commit_creates_previewed_rows_and_replays() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let rows = json!([
            {
                "kind": "contract", "title": "Imported agreement", "ownerId": "user-one",
                "data": {"contractType": "MSA", "parties": "Acme and Beta", "value": 1500}
            },
            {
                "kind": "matter", "title": "Imported matter", "ownerId": "user-one",
                "data": {"parties": "Acme"}
            }
        ]);
        let digest = preview_import(&rows).unwrap()["digest"]
            .as_str()
            .unwrap()
            .to_owned();
        let body = json!({"action": "import.commit", "rows": rows, "digest": digest});
        let out = execute(&pool, &manager(), "import-commit-key-1", "hash-i1", &body)
            .await
            .unwrap();
        assert_eq!(out["items"].as_array().unwrap().len(), 2);
        assert_eq!(out["items"][0]["id"], "import-commit-key-1:0");
        assert_eq!(out["items"][1]["id"], "import-commit-key-1:1");
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE id LIKE 'import-commit-key-1:%'",
            )
            .await,
            2
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_contracts WHERE item_id='import-commit-key-1:0'",
            )
            .await,
            1
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_members WHERE item_id='import-commit-key-1:0' AND user_id='user-one' AND access='edit'",
            )
            .await,
            1
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE operation='legal.create'",
            )
            .await,
            2
        );

        let replay = execute(&pool, &manager(), "import-commit-key-1", "hash-i1", &body)
            .await
            .unwrap();
        assert_eq!(replay, out);
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE id LIKE 'import-commit-key-1:%'",
            )
            .await,
            2
        );

        let stale = json!({"action": "import.commit", "rows": rows, "digest": "stale-digest"});
        let error = execute(&pool, &manager(), "import-commit-key-2", "hash-i2", &stale)
            .await
            .unwrap_err();
        assert_eq!(business_code(error), "LEGAL_INVALID");
        let denied = execute(
            &pool,
            &actor("user-one", &["legal.read", "legal.edit"]),
            "import-commit-key-3",
            "hash-i3",
            &body,
        )
        .await
        .unwrap_err();
        assert_eq!(business_code(denied), "PERMISSION_REQUIRED");
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE operation='legal.create'",
            )
            .await,
            2
        );
    })
    .await;
}

#[tokio::test]
async fn thailand_pack_preview_commit_reread_counts_match() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let rows = json!([
            {
                "kind": "rule",
                "title": "ไทย · ตรวจอากรแสตมป์",
                "ownerId": "user-one",
                "description": "TH-2026-09-19.1 · รอตรวจรับ",
                "data": {
                    "source": "https://www.rd.go.th/2593.html",
                    "applicability": "ตรวจประเภทตราสาร คู่สัญญา ประเทศที่ทำตราสาร และข้อยกเว้นตามข้อเท็จจริง",
                    "procedure": "ระบุประเภทตราสารและฐานคำนวณจากฉบับที่จะลงนาม ตรวจอัตราและกำหนดชำระจากแหล่งทางการ บันทึกผู้มีหน้าที่ชำระ ยื่นผ่านช่องทางที่ได้รับอนุญาต แนบใบเสร็จและรหัสรับรอง ห้ามใช้กำหนดวันที่คาดเดา",
                    "effectiveDate": "",
                    "reviewNote": "",
                },
            },
            {
                "kind": "rule",
                "title": "ไทย · อำนาจนิติบุคคลและมติ",
                "ownerId": "user-one",
                "description": "TH-2026-09-19.1 · รอตรวจรับ",
                "data": {
                    "source": "https://ebiz.dbd.go.th/eservice-web/index.xhtml",
                    "applicability": "นิติบุคคลไทยที่เป็นคู่สัญญาหรือ Company ของเรื่อง",
                    "procedure": "ใช้ Company เดิม ตรวจหนังสือรับรองล่าสุด เงื่อนไขกรรมการและตราประทับ เชื่อมมติหรือหนังสือมอบอำนาจฉบับที่ตรวจแล้ว บันทึกวงเงิน วันเริ่มและวันสิ้นสุด ให้ผู้ตรวจอิสระรับรองก่อนลงนาม",
                    "effectiveDate": "",
                    "reviewNote": "",
                },
            },
            {
                "kind": "rule",
                "title": "ไทย · ใบอนุญาตโรงแรม",
                "ownerId": "user-one",
                "description": "TH-2026-09-19.1 · รอตรวจรับ",
                "data": {
                    "source": "https://multi.dopa.go.th/omd3/assets/modules/work_manual/uploads/2466e86bf2e71dc019d68c84fb681bcf67aec3acf17da2188687223106266222.pdf",
                    "applicability": "สถานประกอบการที่ฝ่ายกฎหมายประเมินว่าอยู่ในขอบเขตกฎหมายโรงแรม",
                    "procedure": "ตรวจประเภทและข้อยกเว้นของสถานประกอบการ ระบุผู้รับใบอนุญาต สถานที่ หน่วยงาน และเงื่อนไขจากใบอนุญาตจริง บันทึกวันหมดอายุและกำหนดยื่นที่ผู้ตรวจยืนยัน แนบคำขอและผลรับเรื่อง ติดตามการต่ออายุและเงื่อนไขที่ต้องแก้ไข",
                    "effectiveDate": "",
                    "reviewNote": "",
                },
            },
            {
                "kind": "rule",
                "title": "ไทย · ใบอนุญาตค้าปลีกสินค้าเฉพาะ",
                "ownerId": "user-one",
                "description": "TH-2026-09-19.1 · รอตรวจรับ",
                "data": {
                    "source": "https://www.excise.go.th/excise2017/SERVICE/E-SERVICE/index.htm",
                    "applicability": "ร้านที่จำหน่ายสินค้าซึ่งต้องขออนุญาต เช่น สุราหรือยาสูบ ตามผลประเมินของฝ่ายกฎหมาย",
                    "procedure": "ตรวจชนิดสินค้า ประเภทใบอนุญาต สถานที่ ผู้รับอนุญาต และข้อกำหนดที่ใช้จริง ลงทะเบียนใบอนุญาตและหลักฐานการชำระค่าธรรมเนียม ตั้งงานต่ออายุจากวันที่ที่ตรวจรับแล้ว ตรวจเงื่อนไขระดับท้องถิ่นเพิ่มเติม",
                    "effectiveDate": "",
                    "reviewNote": "",
                },
            },
            {
                "kind": "rule",
                "title": "ไทย · ความเป็นส่วนตัว",
                "ownerId": "user-one",
                "description": "TH-2026-09-19.1 · รอตรวจรับ",
                "data": {
                    "source": "https://www.ocs.go.th/searchlaw/law-index/item/224",
                    "applicability": "กิจกรรมข้อมูลที่ผู้ตรวจยืนยันว่าอยู่ภายใต้กฎหมายคุ้มครองข้อมูลส่วนบุคคลและกฎหมายเฉพาะที่เกี่ยวข้อง",
                    "procedure": "ระบุบทบาทผู้ควบคุมหรือผู้ประมวลผล วัตถุประสงค์ ฐานกฎหมาย กลุ่มข้อมูล ผู้รับ ระยะเก็บ และมาตรการ แยกงานคำขอเจ้าของข้อมูลและเหตุละเมิด ตรวจตัวตนหรือผลกระทบ ให้ผู้ตรวจยืนยันกำหนดแจ้งก่อนตั้งงาน และเก็บหลักฐานการตอบหรือแจ้ง",
                    "effectiveDate": "",
                    "reviewNote": "",
                },
            },
            {
                "kind": "rule",
                "title": "ไทย · การลงนามอิเล็กทรอนิกส์",
                "ownerId": "user-one",
                "description": "TH-2026-09-19.1 · รอตรวจรับ",
                "data": {
                    "source": "https://erc.etda.or.th/th/article/law-e-contract?category=digital-business",
                    "applicability": "เอกสารที่ฝ่ายกฎหมายยืนยันว่าสามารถใช้วิธีลงนามอิเล็กทรอนิกส์ที่เลือกได้",
                    "procedure": "ตรวจประเภทเอกสาร ความเหมาะสมของวิธีพิสูจน์ตัวตน อำนาจผู้ลงนาม และความยินยอม ล็อกฉบับที่อนุมัติ เก็บ hash และหลักฐานเหตุการณ์ หากตรวจ PDF ให้แยกความสมบูรณ์ chain การเพิกถอน วันหมดอายุและ timestamp ผลทางเทคนิคไม่แทนข้อวินิจฉัยผลทางกฎหมาย",
                    "effectiveDate": "",
                    "reviewNote": "",
                },
            },
            {
                "kind": "template",
                "title": "ร่างสัญญาบริการธุรกิจ",
                "ownerId": "user-one",
                "description": "TH-2026-09-19.1 · รอตรวจรับ",
                "data": {
                    "templateType": "template",
                    "variables": "company\ncounterparty\nservices\nfee\nterm\nnotice",
                    "body": "สัญญาบริการระหว่าง {{company}} และ {{counterparty}}\n\n1. ขอบเขตบริการ\n{{services}}\n\n2. ค่าบริการและเงื่อนไขการชำระ\n{{fee}}\n\n3. ระยะเวลาและการส่งมอบ\n{{term}}\n\n4. การแจ้งและการเลิกสัญญา\n{{notice}}\n\nฉบับร่างนี้ต้องให้ฝ่ายกฎหมายตรวจข้อกำหนดด้านความรับผิด ข้อมูล ทรัพย์สินทางปัญญา ข้อพิพาท และกฎหมายที่ใช้ก่อนอนุมัติ",
                },
            },
            {
                "kind": "template",
                "title": "ร่างข้อกำหนดรักษาความลับ",
                "ownerId": "user-one",
                "description": "TH-2026-09-19.1 · รอตรวจรับ",
                "data": {
                    "templateType": "template",
                    "variables": "purpose\ninformation\nrecipients\nduration\nreturn",
                    "body": "วัตถุประสงค์ที่อนุญาต: {{purpose}}\nขอบเขตข้อมูล: {{information}}\nผู้รับข้อมูลที่ได้รับอนุญาต: {{recipients}}\nระยะเวลาผูกพัน: {{duration}}\nการคืนหรือทำลายข้อมูล: {{return}}\nผู้ตรวจต้องกำหนดข้อยกเว้น การเปิดเผยตามกฎหมาย และความสัมพันธ์กับ legal hold ก่อนใช้",
                },
            },
            {
                "kind": "template",
                "title": "ร่างบริการโรงแรมและจัดงาน",
                "ownerId": "user-one",
                "description": "TH-2026-09-19.1 · รอตรวจรับ",
                "data": {
                    "templateType": "template",
                    "variables": "hotel\ncustomer\nevent\nprice\ncancellation",
                    "body": "ผู้ให้บริการ {{hotel}}\nลูกค้า {{customer}}\nรายละเอียดห้องพักหรือการจัดงาน {{event}}\nราคาและการชำระ {{price}}\nการเปลี่ยนแปลง ยกเลิก และคืนเงิน {{cancellation}}\nฝ่ายกฎหมายต้องตรวจนโยบายข้อมูลผู้เข้าพัก ข้อจำกัดความรับผิด และใบอนุญาตที่เกี่ยวข้อง",
                },
            },
            {
                "kind": "template",
                "title": "ร่างจัดซื้อสินค้าค้าปลีก",
                "ownerId": "user-one",
                "description": "TH-2026-09-19.1 · รอตรวจรับ",
                "data": {
                    "templateType": "template",
                    "variables": "buyer\nsupplier\ngoods\ndelivery\nacceptance\npayment",
                    "body": "ผู้ซื้อ {{buyer}}\nผู้ขาย {{supplier}}\nรายการและคุณสมบัติสินค้า {{goods}}\nกำหนดและสถานที่ส่งมอบ {{delivery}}\nการตรวจรับ คืนสินค้า และรับประกัน {{acceptance}}\nราคาและการชำระ {{payment}}\nฝ่ายกฎหมายต้องตรวจสิทธิในเครื่องหมาย การเรียกคืนสินค้า ความปลอดภัย และความรับผิดก่อนใช้",
                },
            },
        ]);
        let preview_body = json!({"action": "import.preview", "rows": rows});
        let preview = execute_operations(
            &pool,
            &manager(),
            &key("thailand-pack-preview-1"),
            "hash-th-preview",
            &preview_body,
            1000,
        )
        .await
        .unwrap();
        assert_eq!(preview["count"], 10);
        assert_eq!(preview["errors"], json!([]));
        let preview_count = preview["rows"].as_array().unwrap().len();
        assert_eq!(preview_count, 10);
        let digest = preview["digest"].as_str().unwrap().to_owned();
        assert_eq!(digest.len(), 64);
        assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE id LIKE 'thailand-pack-commit-1:%'",
            )
            .await,
            0
        );
        let commit_body = json!({
            "action": "import.commit",
            "rows": preview["rows"].clone(),
            "digest": digest,
        });
        let out = execute(
            &pool,
            &manager(),
            "thailand-pack-commit-1",
            "hash-th-commit",
            &commit_body,
        )
        .await
        .unwrap();
        let items = out["items"].as_array().unwrap();
        assert_eq!(items.len(), preview_count);
        for (index, item) in items.iter().enumerate() {
            let expected = format!("thailand-pack-commit-1:{index}");
            assert_eq!(item["id"], expected.as_str());
            assert_eq!(item["version"], 1);
        }
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE id LIKE 'thailand-pack-commit-1:%'",
            )
            .await,
            10
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE id LIKE 'thailand-pack-commit-1:%' AND kind='rule' AND state='draft' AND version=1",
            )
            .await,
            6
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE id LIKE 'thailand-pack-commit-1:%' AND kind='template' AND state='draft' AND version=1",
            )
            .await,
            4
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_rules WHERE item_id LIKE 'thailand-pack-commit-1:%'",
            )
            .await,
            6
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_templates WHERE item_id LIKE 'thailand-pack-commit-1:%'",
            )
            .await,
            4
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE operation='legal.create'",
            )
            .await,
            10
        );
        let reader = records_actor();
        let rules = read_legal_register(
            &pool,
            &reader,
            LegalRegisterQuery::parse(Some("rule"), "", "", 1, false).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(rules.total, 6);
        let mut rule_ids: Vec<String> = rules
            .records
            .iter()
            .map(|record| record.id.clone())
            .collect();
        rule_ids.sort();
        assert_eq!(
            rule_ids,
            (0..6)
                .map(|index| format!("thailand-pack-commit-1:{index}"))
                .collect::<Vec<_>>()
        );
        assert!(rules
            .records
            .iter()
            .all(|record| record.kind == "rule"
                && record.state == "draft"
                && record.company_id == "company-a"));
        let templates = read_legal_register(
            &pool,
            &reader,
            LegalRegisterQuery::parse(Some("template"), "", "", 1, false).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(templates.total, 5);
        let mut template_ids: Vec<String> = templates
            .records
            .iter()
            .map(|record| record.id.clone())
            .collect();
        template_ids.sort();
        for index in 6..10 {
            let expected = format!("thailand-pack-commit-1:{index}");
            assert!(template_ids.contains(&expected));
        }
        assert!(templates
            .records
            .iter()
            .all(|record| record.kind == "template"
                && record.company_id == "company-a"));
    })
    .await;
}

#[tokio::test]
async fn request_convert_creates_matter_and_links_derived() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let body = json!({
            "action": "request.convert", "id": "request-1", "expectedVersion": 2,
            "item": {
                "kind": "matter", "title": "Converted matter", "ownerId": "user-one",
                "data": {"parties": "Acme"}
            }
        });
        let out = execute(&pool, &manager(), "request-convert-key-1", "hash-c1", &body)
            .await
            .unwrap();
        assert_eq!(out, json!({"id": "request-convert-key-1:create", "version": 1}));
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_links WHERE source_id='request-1' AND target_id='request-convert-key-1:create' AND relation='derived'",
            )
            .await,
            1
        );
        assert_eq!(
            scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='request-1'").await,
            3
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE operation IN ('legal.create','legal.link')",
            )
            .await,
            2
        );

        let wrong_kind = json!({
            "action": "request.convert", "id": "request-1", "expectedVersion": 3,
            "item": {
                "kind": "license", "title": "A license record", "ownerId": "user-one",
                "data": {"issuer": "Office"}
            }
        });
        let error = execute(&pool, &manager(), "request-convert-key-2", "hash-c2", &wrong_kind)
            .await
            .unwrap_err();
        assert_eq!(business_code(error), "LEGAL_INVALID");

        let stale = json!({
            "action": "request.convert", "id": "request-1", "expectedVersion": 99,
            "item": {
                "kind": "matter", "title": "Converted matter", "ownerId": "user-one",
                "data": {"parties": "Acme"}
            }
        });
        let error = execute(&pool, &manager(), "request-convert-key-3", "hash-c3", &stale)
            .await
            .unwrap_err();
        assert_eq!(business_code(error), "LEGAL_INVALID");
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE id LIKE 'request-convert-key-%'",
            )
            .await,
            1
        );
    })
    .await;
}

#[tokio::test]
async fn revision_create_copies_links_amends_and_replays() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let body = json!({
            "action": "revision.create", "id": "contract-1", "expectedVersion": 3,
            "title": "Revised supply agreement",
            "reason": "The parties amended the renewal terms."
        });
        let out = execute(&pool, &manager(), "revision-create-key-1", "hash-r1", &body)
            .await
            .unwrap();
        assert_eq!(out, json!({"id": "revision-create-key-1:create", "version": 1}));
        let description: String = sqlx::query_scalar(
            "SELECT description FROM legal_items WHERE id='revision-create-key-1:create'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(description, "The parties amended the renewal terms.");
        let due: Option<String> = sqlx::query_scalar(
            "SELECT due_date FROM legal_items WHERE id='revision-create-key-1:create'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(due, None);
        let copied: Value = sqlx::query_scalar(
            "SELECT data FROM legal_contracts WHERE item_id='revision-create-key-1:create'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            copied,
            json!({"contractType": "MSA", "parties": "Acme and Beta", "value": 1500})
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_links WHERE source_id='contract-1' AND target_id='revision-create-key-1:create' AND relation='amends'",
            )
            .await,
            1
        );
        assert_eq!(
            scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='contract-1'").await,
            4
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE operation='legal.revision' AND record_id='contract-1'",
            )
            .await,
            1
        );

        let replay = execute(&pool, &manager(), "revision-create-key-1", "hash-r1", &body)
            .await
            .unwrap();
        assert_eq!(replay, out);
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE description='The parties amended the renewal terms.'",
            )
            .await,
            1
        );

        let matter_body = json!({
            "action": "revision.create", "id": "matter-1", "expectedVersion": 1,
            "title": "Revised matter title", "reason": "A reason for this revision."
        });
        let error = execute(&pool, &manager(), "revision-create-key-2", "hash-r2", &matter_body)
            .await
            .unwrap_err();
        assert_eq!(business_code(error), "LEGAL_INVALID");

        let stale = json!({
            "action": "revision.create", "id": "contract-1", "expectedVersion": 99,
            "title": "Revised supply agreement",
            "reason": "The parties amended the renewal terms."
        });
        let error = execute(&pool, &manager(), "revision-create-key-3", "hash-r3", &stale)
            .await
            .unwrap_err();
        assert_eq!(business_code(error), "LEGAL_VERSION_CONFLICT");
    })
    .await;
}

#[tokio::test]
async fn revision_create_denies_non_editor_and_replay() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let body = json!({
            "action": "revision.create", "id": "contract-1", "expectedVersion": 3,
            "title": "Revised supply agreement",
            "reason": "The parties amended the renewal terms."
        });
        let out = execute(&pool, &manager(), "revision-create-key-1", "hash-r1", &body)
            .await
            .unwrap();
        assert_eq!(out, json!({"id": "revision-create-key-1:create", "version": 1}));
        let outsider = actor("user-two", &["legal.read", "legal.create", "legal.edit"]);
        let fresh = json!({
            "action": "revision.create", "id": "contract-1", "expectedVersion": 4,
            "title": "Revised supply agreement",
            "reason": "The parties amended the renewal terms."
        });
        let denied = execute(&pool, &outsider, "revision-create-key-2", "hash-r2", &fresh)
            .await
            .unwrap_err();
        assert_eq!(business_code(denied), "LEGAL_EDITOR_REQUIRED");
        let replay_denied =
            execute(&pool, &outsider, "revision-create-key-1", "hash-r1", &body)
                .await
                .unwrap_err();
        assert_eq!(business_code(replay_denied), "LEGAL_EDITOR_REQUIRED");
        assert_eq!(
            scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='contract-1'").await,
            4
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_items WHERE description='The parties amended the renewal terms.'",
            )
            .await,
            1
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM legal_links WHERE source_id='contract-1' AND target_id='revision-create-key-1:create' AND relation='amends'",
            )
            .await,
            1
        );
        assert_eq!(
            scalar(
                &pool,
                "SELECT count(*) FROM command_receipts WHERE operation='legal.revision' AND record_id='contract-1'",
            )
            .await,
            1
        );
    })
    .await;
}
