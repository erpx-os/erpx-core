#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_legal_server::public::auxiliary::LegalAuxiliaryActor;
use erpx_legal_server::public::legal_records::*;
use erpx_legal_server::public::operations::{
    OperationsError, execute_operations, execute_operations_write,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, StatusCode, body::to_bytes, header,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, CompanyId, FailureKind, HoldingId, UserId,
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

struct Identity(Mutex<BTreeMap<String, String>>);

impl Default for Identity {
    fn default() -> Self {
        Self(Mutex::new(BTreeMap::new()))
    }
}

impl LegalIdentity for Identity {
    fn same_person<'a>(
        &'a self,
        _: &'a mut PgConnection,
        left: &'a str,
        right: &'a str,
        _: &'a CompanyId,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<bool, LegalRecordsError>> + Send + 'a>,
    > {
        let aliases = self.0.lock().unwrap();
        let canonical = |value: &str| aliases.get(value).cloned().unwrap_or_else(|| value.to_owned());
        let same = canonical(left) == canonical(right);
        Box::pin(async move { Ok(same) })
    }
}

struct Notifier;

impl LegalHoldNotifier for Notifier {
    fn notify<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        notices: &'a [LegalHoldNotice],
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<(), LegalRecordsError>> + Send + 'a>,
    > {
        Box::pin(async move {
            for notice in notices {
                sqlx::query(
                    "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) \
                     VALUES($1,$2,$3,'legal',$4,$5,'A preservation notice requires acknowledgement',$6) \
                     ON CONFLICT DO NOTHING",
                )
                .bind(format!("hold-{}-{}-{}", notice.hold_id, notice.item_id, notice.user_id))
                .bind(&notice.company_id)
                .bind(&notice.user_id)
                .bind(&notice.item_id)
                .bind(notice.item_version)
                .bind(notice.notified_at)
                .execute(&mut *connection)
                .await?;
            }
            Ok(())
        })
    }
}

struct HttpBackend {
    pool: DatabasePool,
    actor: LegalRecordsActor,
}

fn rendered(actor: &LegalRecordsActor) -> LegalRenderedContext {
    LegalRenderedContext {
        user_id: actor.user_id.as_str().to_owned(),
        holding_id: actor.holding_id.as_str().to_owned(),
        company_id: actor.company_id.as_str().to_owned(),
        branch_id: actor.branch_id.as_ref().map(|value| value.as_str().to_owned()),
        department_id: actor.department_id.as_ref().map(|value| value.as_str().to_owned()),
        assignment_id: actor.assignment_id.as_str().to_owned(),
        assignment_version: 1,
        revision: 1,
        role: actor.role.clone(),
        modules: vec!["legal".into()],
        permissions: actor.permissions.iter().cloned().collect(),
        expires_at: 9_007_199_254_740_991,
    }
}

fn stamped(actor: &LegalRecordsActor, headers: &HeaderMap) -> Result<(), BusinessError> {
    let context = rendered(actor);
    let matches = |name: &'static str, expected: &str| {
        headers
            .get(header::HeaderName::from_static(name))
            .and_then(|value| value.to_str().ok())
            == Some(expected)
    };
    let revision = context.revision.to_string();
    let version = context.assignment_version.to_string();
    if matches("x-erpx-context-company", &context.company_id)
        && matches("x-erpx-context-assignment", &context.assignment_id)
        && matches("x-erpx-context-revision", &revision)
        && matches("x-erpx-context-assignment-version", &version) {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before submitting.",
        ))
    }
}

impl LegalHttpBackend for HttpBackend {
    fn read<'a>(
        &'a self,
        request: LegalHttpReadRequest<'a>,
    ) -> LegalHttpFuture<'a, LegalHttpReadReply> {
        Box::pin(async move {
            stamped(&self.actor, request.headers)?;
            let context = rendered(&self.actor);
            match request.read {
                LegalHttpRead::Register(query) => Ok(LegalHttpReadReply::Register(Box::new(
                    LegalRegisterReply {
                        data: read_legal_register(&self.pool, &self.actor, query)
                            .await
                            .map_err(legal_records_business_error)?,
                        context,
                    },
                ))),
                LegalHttpRead::Detail(id) => Ok(LegalHttpReadReply::Detail(Box::new(
                    LegalDetailReply {
                        data: read_legal_detail(&self.pool, &self.actor, &id)
                            .await
                            .map_err(legal_records_business_error)?,
                        context,
                    },
                ))),
            }
        })
    }

    fn command<'a>(
        &'a self,
        request: LegalHttpCommandRequest<'a>,
    ) -> LegalHttpFuture<'a, LegalCommandReply> {
        Box::pin(async move {
            stamped(&self.actor, request.headers)?;
            let key = CommandKey::new(request.key)?;
            Ok(LegalCommandReply {
                data: execute_legal_command(
                    &self.pool,
                    &self.actor,
                    &key,
                    request.request_hash,
                    request.body,
                    Arc::new(Identity::default()),
                    Arc::new(Notifier),
                )
                .await
                .map_err(legal_records_business_error)?,
                context: rendered(&self.actor),
            })
        })
    }
}

fn actor(permissions: &[&str]) -> LegalRecordsActor {
    LegalRecordsActor {
        holding_id: HoldingId::new("holding").unwrap(),
        holding_slug: "acme".into(),
        company_id: CompanyId::new("company").unwrap(),
        user_id: UserId::new("editor-user").unwrap(),
        assignment_id: AssignmentId::new("assignment").unwrap(),
        branch_id: None,
        department_id: None,
        role: "legal_counsel".into(),
        permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
        actor_json: "{}".into(),
    }
}

async fn migrate(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite).await.unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files).await.unwrap();
}

async fn setup_records(pool: &DatabasePool) {
    migrate(pool).await;
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status)VALUES\
         ('company','company','acme','Synthetic Company',NULL,'company','active');\
         INSERT INTO legal_settings(company_id,enabled)VALUES('company',true);\
         INSERT INTO legal_items(id,company_id,branch_id,department_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,due_date,owner_id,created_by,state,version,created_at,updated_at)VALUES\
           ('contract-1','company',NULL,NULL,'contract','Service agreement','Current service agreement','internal','TH','Thailand','th','THB','Asia/Bangkok','normal',NULL,'editor-user','editor-user','draft',1,0,0);\
         INSERT INTO legal_contracts(item_id,data)VALUES('contract-1','{\"contractType\":\"service\"}');\
         INSERT INTO legal_members(item_id,user_id,access)VALUES('contract-1','editor-user','edit');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn service(pool: DatabasePool, actor: LegalRecordsActor) -> LegalHttpService {
    LegalHttpService::new(vec![LegalHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(HttpBackend { pool, actor }),
    }])
    .unwrap()
}

fn foreign_actor(permissions: &[&str]) -> LegalRecordsActor {
    LegalRecordsActor {
        holding_id: HoldingId::new("holding").unwrap(),
        holding_slug: "acme".into(),
        company_id: CompanyId::new("other-company").unwrap(),
        user_id: UserId::new("foreign-user").unwrap(),
        assignment_id: AssignmentId::new("assignment").unwrap(),
        branch_id: None,
        department_id: None,
        role: "legal_counsel".into(),
        permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
        actor_json: "{}".into(),
    }
}

fn headers(key: &str) -> HeaderMap {
    headers_in(key, "company")
}

fn headers_in(key: &str, company: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, "acme.example.test".parse().unwrap());
    headers.insert(header::HeaderName::from_static("x-erpx-context-company"), company.parse().unwrap());
    headers.insert(header::HeaderName::from_static("x-erpx-context-assignment"), "assignment".parse().unwrap());
    headers.insert(header::HeaderName::from_static("x-erpx-context-revision"), "1".parse().unwrap());
    headers.insert(header::HeaderName::from_static("x-erpx-context-assignment-version"), "1".parse().unwrap());
    headers.insert(header::ORIGIN, "https://acme.example.test".parse().unwrap());
    headers.insert(header::HeaderName::from_static("idempotency-key"), key.parse().unwrap());
    headers
}

async fn call(service: &LegalHttpService, key: &str, raw: &Value) -> (StatusCode, Value) {
    call_in(service, key, "company", raw).await
}

async fn call_in(service: &LegalHttpService, key: &str, company: &str, raw: &Value) -> (StatusCode, Value) {
    let response = service
        .command("acme.example.test", "acme", &headers_in(key, company), serde_json::to_vec(raw).unwrap().as_slice())
        .await;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn scalar(pool: &DatabasePool, sql: &'static str) -> i64 {
    sqlx::query_scalar::<_, i64>(sql).fetch_one(pool.raw()).await.unwrap()
}

#[tokio::test]
async fn transition_live_trip_replays_and_denied_writes_nothing() {
    fixture::with_database(2, |pool| async move {
        setup_records(&pool).await;
        let editor = service(pool.clone(), actor(&["legal.read", "legal.edit", "legal.hold"]));
        let raw = json!({"action":"transition","id":"contract-1","expectedVersion":1,"state":"review","reason":"Submit the service agreement for independent review."});
        let (status, saved) = call(&editor, "legal-live-transition-1", &raw).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["data"]["state"], "review");
        assert_eq!(saved["data"]["version"], 2);
        let (status, replay) = call(&editor, "legal-live-transition-1", &raw).await;
        assert_eq!(status, StatusCode::OK, "{replay}");
        assert_eq!(replay["data"], saved["data"]);
        assert_eq!(scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='contract-1'").await, 2);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='legal-live-transition-1'").await, 1);

        let denied = service(pool.clone(), actor(&["legal.read"]));
        let raw_denied = json!({"action":"transition","id":"contract-1","expectedVersion":2,"state":"cancelled","reason":"Denied transition must not persist."});
        let (status, value) = call(&denied, "legal-live-transition-denied", &raw_denied).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(value["error"]["code"], "PERMISSION_REQUIRED");
        assert_eq!(scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='contract-1'").await, 2);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='legal-live-transition-denied'").await, 0);

        let stale = json!({"action":"transition","id":"contract-1","expectedVersion":1,"state":"cancelled","reason":"Stale transition must not persist."});
        let (status, value) = call(&editor, "legal-live-transition-stale", &stale).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(value["error"]["code"], "LEGAL_VERSION_CONFLICT");
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='legal-live-transition-stale'").await, 0);
    })
    .await;
}

#[tokio::test]
async fn hold_live_trip_replays_and_denied_writes_nothing() {
    fixture::with_database(2, |pool| async move {
        setup_records(&pool).await;
        let editor = service(pool.clone(), actor(&["legal.read", "legal.edit", "legal.hold"]));
        let raw = json!({"action":"hold.create","id":"contract-1","expectedVersion":1,"reason":"Preserve the service agreement pending review."});
        let (status, held) = call(&editor, "legal-live-hold-1", &raw).await;
        assert_eq!(status, StatusCode::OK, "{held}");
        assert!(held["data"]["holdId"].as_str().is_some_and(|id| !id.is_empty()));
        assert_eq!(held["data"]["version"], 2);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_holds WHERE item_id='contract-1'").await, 1);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM staff_notifications WHERE company_id='company' AND user_id='editor-user' AND record_type='legal' AND record_id='contract-1'").await, 1);
        assert_eq!(scalar(&pool, "SELECT record_version::bigint FROM staff_notifications WHERE record_id='contract-1'").await, 2);
        let (status, replay) = call(&editor, "legal-live-hold-1", &raw).await;
        assert_eq!(status, StatusCode::OK, "{replay}");
        assert_eq!(replay["data"], held["data"]);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_holds WHERE item_id='contract-1'").await, 1);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='legal-live-hold-1'").await, 1);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM staff_notifications WHERE company_id='company' AND user_id='editor-user' AND record_type='legal' AND record_id='contract-1'").await, 1);
        assert_eq!(scalar(&pool, "SELECT record_version::bigint FROM staff_notifications WHERE record_id='contract-1'").await, 2);

        let denied = service(pool.clone(), actor(&["legal.read", "legal.edit"]));
        let raw_denied = json!({"action":"hold.create","id":"contract-1","expectedVersion":2,"reason":"Denied hold must not persist."});
        let (status, value) = call(&denied, "legal-live-hold-denied", &raw_denied).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
        assert_eq!(value["error"]["code"], "PERMISSION_REQUIRED");
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_holds WHERE item_id='contract-1'").await, 1);
        assert_eq!(scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='contract-1'").await, 2);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='legal-live-hold-denied'").await, 0);
    })
    .await;
}

fn aux_actor(permissions: &[&str]) -> LegalAuxiliaryActor {
    LegalAuxiliaryActor {
        user_id: UserId::new("user-one").unwrap(),
        assignment_id: AssignmentId::new("assignment-user-one").unwrap(),
        holding_id: HoldingId::new("holding-a").unwrap(),
        company_id: CompanyId::new("company-a").unwrap(),
        branch_id: None,
        department_id: None,
        role: "legal_manager".into(),
        permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
    }
}

fn business_code(error: OperationsError) -> String {
    match error {
        OperationsError::Business(error) => error.code.to_owned(),
        OperationsError::Persistence(_) => "persistence".to_owned(),
    }
}

fn thailand_rows() -> Value {
    let description = "TH-2026-09-19.1 · รอตรวจรับ";
    json!([
        {
            "kind": "rule",
            "title": "ไทย · ตรวจอากรแสตมป์",
            "ownerId": "user-one",
            "description": description,
            "data": {
                "source": "https://www.rd.go.th/2593.html",
                "applicability": "ตรวจประเภทตราสาร คู่สัญญา ประเทศที่ทำตราสาร และข้อยกเว้นตามข้อเท็จจริง",
                "procedure": "ระบุประเภทตราสารและฐานคำนวณจากฉบับที่จะลงนาม ตรวจอัตราและกำหนดชำระจากแหล่งทางการ บันทึกผู้มีหน้าที่ชำระ ยื่นผ่านช่องทางที่ได้รับอนุญาต แนบใบเสร็จและรหัสรับรอง ห้ามใช้กำหนดวันที่คาดเดา",
                "effectiveDate": "",
                "reviewNote": ""
            }
        },
        {
            "kind": "rule",
            "title": "ไทย · ความเป็นส่วนตัว",
            "ownerId": "user-one",
            "description": description,
            "data": {
                "source": "https://www.ocs.go.th/searchlaw/law-index/item/224",
                "applicability": "กิจกรรมข้อมูลที่ผู้ตรวจยืนยันว่าอยู่ภายใต้กฎหมายคุ้มครองข้อมูลส่วนบุคคลและกฎหมายเฉพาะที่เกี่ยวข้อง",
                "procedure": "ระบุบทบาทผู้ควบคุมหรือผู้ประมวลผล วัตถุประสงค์ ฐานกฎหมาย กลุ่มข้อมูล ผู้รับ ระยะเก็บ และมาตรการ แยกงานคำขอเจ้าของข้อมูลและเหตุละเมิด ตรวจตัวตนหรือผลกระทบ ให้ผู้ตรวจยืนยันกำหนดแจ้งก่อนตั้งงาน และเก็บหลักฐานการตอบหรือแจ้ง",
                "effectiveDate": "",
                "reviewNote": ""
            }
        },
        {
            "kind": "template",
            "title": "ร่างสัญญาบริการธุรกิจ",
            "ownerId": "user-one",
            "description": description,
            "data": {
                "templateType": "template",
                "variables": "company\ncounterparty\nservices\nfee\nterm\nnotice",
                "body": "สัญญาบริการระหว่าง {{company}} และ {{counterparty}}"
            }
        }
    ])
}

#[tokio::test]
async fn thailand_live_trip_preview_commit_replays_and_denied_writes_nothing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status)VALUES\
             ('company-a','company','acme','Synthetic Company',NULL,'company-a','active');\
             INSERT INTO legal_settings(company_id,enabled)VALUES('company-a',true);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id)\
             VALUES('assignment-user-one','user-one','legal_manager','[\"legal\"]','company-a',NULL,0,9007199254740991,NULL,1,'holding',NULL,NULL,'legacy',NULL);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let manager = aux_actor(&["legal.read", "legal.create", "legal.edit"]);
        let rows = thailand_rows();
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_items WHERE company_id='company-a'").await, 0);

        let preview_body = json!({"action":"import.preview","rows":rows});
        let preview = execute_operations(&pool, &manager, &CommandKey::new("legal-live-thailand-preview").unwrap(), "hash-th-preview", &preview_body, 1000).await.unwrap();
        assert_eq!(preview["errors"], json!([]));
        let digest = preview["digest"].as_str().unwrap().to_owned();
        assert_eq!(digest.len(), 64);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_items WHERE company_id='company-a'").await, 0);

        let body = json!({"action":"import.commit","rows":rows,"digest":digest});
        let out = execute_operations_write(&pool, &manager, "acme", &CommandKey::new("legal-live-thailand-1").unwrap(), "hash-th-1", &body, 1000).await.unwrap();
        assert_eq!(out["items"].as_array().unwrap().len(), 3);
        assert_eq!(out["items"][0]["id"], "legal-live-thailand-1:0");
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_items WHERE id LIKE 'legal-live-thailand-1:%' AND company_id='company-a'").await, 3);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_items WHERE id LIKE 'legal-live-thailand-1:%' AND kind='rule'").await, 2);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_items WHERE id LIKE 'legal-live-thailand-1:%' AND kind='template'").await, 1);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE operation='legal.create'").await, 3);

        let replay = execute_operations_write(&pool, &manager, "acme", &CommandKey::new("legal-live-thailand-1").unwrap(), "hash-th-1", &body, 1000).await.unwrap();
        assert_eq!(replay, out);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_items WHERE id LIKE 'legal-live-thailand-1:%'").await, 3);

        let denied_actor = aux_actor(&["legal.read", "legal.edit"]);
        let denied = execute_operations_write(&pool, &denied_actor, "acme", &CommandKey::new("legal-live-thailand-denied").unwrap(), "hash-th-denied", &body, 1000).await.unwrap_err();
        assert_eq!(business_code(denied), "PERMISSION_REQUIRED");
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_items WHERE id LIKE 'legal-live-thailand-1:%'").await, 3);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='legal-live-thailand-denied'").await, 0);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE operation='legal.create'").await, 3);
    })
    .await;
}

#[tokio::test]
async fn foreign_company_same_id_detail_register_and_transition_write_nothing() {
    fixture::with_database(2, |pool| async move {
        setup_records(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status)VALUES('other-company','company','other-company','Other Company',NULL,'other-company','active');INSERT INTO legal_settings(company_id,enabled)VALUES('other-company',true);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let foreign = service(pool.clone(), foreign_actor(&["legal.read", "legal.edit", "legal.hold"]));
        let foreign_headers = headers_in("legal-live-foreign-read", "other-company");

        let response = foreign.detail("acme.example.test", "acme", &foreign_headers, "contract-1").await;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(status, StatusCode::NOT_FOUND, "{value}");
        assert_eq!(value["error"]["code"], "LEGAL_NOT_FOUND");

        let query = LegalRegisterQuery { kind: None, search: String::new(), state: String::new(), page: 1, mine: false };
        let response = foreign.register("acme.example.test", "acme", &foreign_headers, query).await;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["records"], json!([]));
        assert_eq!(value["data"]["total"], 0);

        let raw = json!({"action":"transition","id":"contract-1","expectedVersion":1,"state":"review","reason":"Foreign transition must not persist."});
        let (status, value) = call_in(&foreign, "legal-live-foreign-transition", "other-company", &raw).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{value}");
        assert_eq!(value["error"]["code"], "LEGAL_NOT_FOUND");
        assert_eq!(scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='contract-1'").await, 1);
        assert_eq!(sqlx::query_scalar::<_, String>("SELECT state FROM legal_items WHERE id='contract-1'").fetch_one(pool.raw()).await.unwrap(), "draft");
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_events WHERE item_id='contract-1'").await, 0);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='legal-live-foreign-transition'").await, 0);

        let home = service(pool.clone(), actor(&["legal.read", "legal.edit", "legal.hold"]));
        let response = home.detail("acme.example.test", "acme", &headers("legal-live-home-detail"), "contract-1").await;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["item"]["state"], "draft");
        assert_eq!(value["data"]["item"]["version"], 1);

        let forged_raw = json!({"action":"transition","id":"contract-1","expectedVersion":1,"state":"review","reason":"Forged company stamp must not persist."});
        let (status, value) = call_in(&home, "legal-live-forged-stamp", "other-company", &forged_raw).await;
        assert_eq!(status, StatusCode::CONFLICT, "{value}");
        assert_eq!(value["error"]["code"], "WORK_CONTEXT_CHANGED");
        assert_eq!(scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='contract-1'").await, 1);
        assert_eq!(sqlx::query_scalar::<_, String>("SELECT state FROM legal_items WHERE id='contract-1'").fetch_one(pool.raw()).await.unwrap(), "draft");
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_events WHERE item_id='contract-1'").await, 0);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='legal-live-forged-stamp'").await, 0);

        let home_raw = json!({"action":"transition","id":"contract-1","expectedVersion":1,"state":"review","reason":"Home transition must not replay to a foreign company."});
        let (status, saved) = call(&home, "legal-live-foreign-replay", &home_raw).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["data"]["state"], "review");
        assert_eq!(saved["data"]["version"], 2);
        let events = scalar(&pool, "SELECT count(*) FROM legal_events WHERE item_id='contract-1'").await;
        assert_eq!(events, 1);
        assert_eq!(scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='contract-1'").await, 2);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='legal-live-foreign-replay'").await, 1);

        let (status, value) = call_in(&foreign, "legal-live-foreign-replay", "other-company", &home_raw).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{value}");
        assert_eq!(value["error"]["code"], "LEGAL_NOT_FOUND");
        assert_eq!(scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='contract-1'").await, 2);
        assert_eq!(sqlx::query_scalar::<_, String>("SELECT state FROM legal_items WHERE id='contract-1'").fetch_one(pool.raw()).await.unwrap(), "review");
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_events WHERE item_id='contract-1'").await, events);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='legal-live-foreign-replay'").await, 1);

        let foreign_raw = json!({"action":"transition","id":"contract-1","expectedVersion":2,"state":"cancelled","reason":"Foreign replay with a different body must not leak."});
        let (status, value) = call_in(&foreign, "legal-live-foreign-replay", "other-company", &foreign_raw).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{value}");
        assert_eq!(value["error"]["code"], "LEGAL_NOT_FOUND");
        assert_eq!(scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='contract-1'").await, 2);
        assert_eq!(sqlx::query_scalar::<_, String>("SELECT state FROM legal_items WHERE id='contract-1'").fetch_one(pool.raw()).await.unwrap(), "review");
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_events WHERE item_id='contract-1'").await, events);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='legal-live-foreign-replay'").await, 1);

        let (status, replay) = call(&home, "legal-live-foreign-replay", &home_raw).await;
        assert_eq!(status, StatusCode::OK, "{replay}");
        assert_eq!(replay["data"], saved["data"]);
        assert_eq!(scalar(&pool, "SELECT version::bigint FROM legal_items WHERE id='contract-1'").await, 2);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM legal_events WHERE item_id='contract-1'").await, events);
        assert_eq!(scalar(&pool, "SELECT count(*) FROM command_receipts WHERE command_id='legal-live-foreign-replay'").await, 1);

        let response = home.detail("acme.example.test", "acme", &headers("legal-live-home-detail-after-replay"), "contract-1").await;
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["item"]["state"], "review");
        assert_eq!(value["data"]["item"]["version"], 2);
    })
    .await;
}

#[tokio::test]
async fn other_kinds_create_transition_replay_and_stale_write_nothing() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status)VALUES\
             ('company','company','acme','Synthetic Company',NULL,'company','active');\
             INSERT INTO legal_settings(company_id,enabled)VALUES('company',true);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id)\
             VALUES('assignment','editor-user','legal_manager','[\"legal\"]','company',NULL,0,9007199254740991,NULL,1,'holding',NULL,NULL,'legacy',NULL);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let manager = LegalAuxiliaryActor {
            user_id: UserId::new("editor-user").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            holding_id: HoldingId::new("holding").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".into(),
            permissions: ["legal.read", "legal.create", "legal.edit"].iter().map(|value| (*value).to_owned()).collect(),
        };
        let editor = service(pool.clone(), actor(&["legal.read", "legal.create", "legal.edit"]));
        let kinds: [(&str, Value); 11] = [
            ("request", json!({"requestType": "advice", "question": "Advise on the notice period."})),
            ("matter", json!({"parties": "Acme v Supplier"})),
            ("obligation", json!({"obligationType": "delivery", "requirement": "Deliver the goods by quarter end."})),
            ("compliance", json!({"source": "https://www.moi.go.th/law", "applicability": "All group companies."})),
            ("license", json!({"issuer": "Ministry of Commerce"})),
            ("corporate", json!({"recordType": "resolution"})),
            ("ip", json!({"assetType": "trademark", "rightsOwner": "Acme"})),
            ("privacy", json!({"recordType": "processing", "purpose": "Payroll administration."})),
            ("counsel", json!({"firm": "Independent Counsel LLP", "conflicts": "No conflicts found."})),
            ("template", json!({"templateType": "template", "body": "Service terms body text."})),
            ("rule", json!({"source": "https://www.rd.go.th/2593.html", "applicability": "All group companies.", "procedure": "File by the statutory deadline."})),
        ];
        for (kind, data) in kinds {
            let create_key = format!("legal-kind-{kind}-create");
            let rows = json!([{"kind": kind, "title": format!("Legal {kind} synthetic record"), "ownerId": "editor-user", "data": data}]);
            let preview_body = json!({"action": "import.preview", "rows": rows});
            let preview = execute_operations(&pool, &manager, &CommandKey::new(format!("{create_key}-preview")).unwrap(), &format!("hash-{kind}-preview"), &preview_body, 1000).await.unwrap();
            assert_eq!(preview["errors"], json!([]), "{kind}: {preview}");
            let digest = preview["digest"].as_str().unwrap().to_owned();
            let body = json!({"action": "import.commit", "rows": rows, "digest": digest});
            let created = execute_operations_write(&pool, &manager, "acme", &CommandKey::new(&create_key).unwrap(), &format!("hash-{kind}-create"), &body, 1000).await.unwrap();
            let id = created["items"][0]["id"].as_str().unwrap().to_owned();
            assert_eq!(id, format!("{create_key}:0"), "{kind}: {created}");
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM legal_items WHERE company_id='company' AND kind=$1").bind(kind).fetch_one(pool.raw()).await.unwrap(), 1, "{kind}");
            let replay = execute_operations_write(&pool, &manager, "acme", &CommandKey::new(&create_key).unwrap(), &format!("hash-{kind}-create"), &body, 1000).await.unwrap();
            assert_eq!(replay, created, "{kind}");
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM legal_items WHERE company_id='company' AND kind=$1").bind(kind).fetch_one(pool.raw()).await.unwrap(), 1, "{kind}");

            let raw = json!({"action": "transition", "id": id, "expectedVersion": 1, "state": "review", "reason": format!("Submit the {kind} record for independent review.")});
            let transition_key = format!("legal-kind-{kind}-transition");
            let (status, saved) = call(&editor, &transition_key, &raw).await;
            assert_eq!(status, StatusCode::OK, "{kind}: {saved}");
            assert_eq!(saved["data"]["state"], "review", "{kind}");
            assert_eq!(saved["data"]["version"], 2, "{kind}");
            let (status, transition_replay) = call(&editor, &transition_key, &raw).await;
            assert_eq!(status, StatusCode::OK, "{kind}: {transition_replay}");
            assert_eq!(transition_replay["data"], saved["data"], "{kind}");
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT version::bigint FROM legal_items WHERE id=$1").bind(&id).fetch_one(pool.raw()).await.unwrap(), 2, "{kind}");
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM command_receipts WHERE command_id=$1").bind(&transition_key).fetch_one(pool.raw()).await.unwrap(), 1, "{kind}");

            let stale_key = format!("legal-kind-{kind}-stale");
            let stale = json!({"action": "transition", "id": id, "expectedVersion": 1, "state": "cancelled", "reason": format!("Stale {kind} transition must not persist.")});
            let (status, value) = call(&editor, &stale_key, &stale).await;
            assert_eq!(status, StatusCode::CONFLICT, "{kind}: {value}");
            assert_eq!(value["error"]["code"], "LEGAL_VERSION_CONFLICT", "{kind}");
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT count(*) FROM command_receipts WHERE command_id=$1").bind(&stale_key).fetch_one(pool.raw()).await.unwrap(), 0, "{kind}");
            assert_eq!(sqlx::query_scalar::<_, i64>("SELECT version::bigint FROM legal_items WHERE id=$1").bind(&id).fetch_one(pool.raw()).await.unwrap(), 2, "{kind}");
            assert_eq!(sqlx::query_scalar::<_, String>("SELECT state FROM legal_items WHERE id=$1").bind(&id).fetch_one(pool.raw()).await.unwrap(), "review", "{kind}");
        }
    })
    .await;
}
