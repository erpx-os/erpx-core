#![allow(clippy::duplicate_mod)]
//! Actual Account/selected Holding unit and Workflow receipt. The prior Service
//! setup is an explicitly synthetic committed prerequisite, not a setup test.
#[allow(dead_code)]
#[expect(
    unused_imports,
    reason = "Shared Account fixture reexports other owner helpers"
)]
#[path = "../../support/field_service/parts.rs"]
mod facts;
#[path = "../../support/rust-postgres.rs"]
mod projection_fixture;
use erpx_identity_access_server::public::effective_authority::WorkAuthorizationRequest;
use erpx_platform_composition::service_initial_physical_stock::*;
#[cfg(feature = "field-service-http")]
use erpx_platform_composition::service_initial_physical_stock_transport::*;
use erpx_platform_shared_server::public::{BusinessError, IdentifierSource, RecordId};
#[cfg(feature = "field-service-http")]
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use erpx_pms_server::public::initial_count_modules::InitialCountModuleMode;
use facts::*;
use sqlx::Acquire;

#[test]
fn initial_count_wire_uses_zod_codepoint_bounds_and_retains_fingerprint() {
    use erpx_platform_composition::service_initial_physical_stock::{
        normalize_initial_count_action, normalize_initial_count_create,
    };
    use erpx_platform_composition::service_initial_physical_stock_update::normalize_service_count_update;
    let lot = "😀".repeat(100);
    let reason = "😀".repeat(2000);
    let line = serde_json::json!({"productId":"p","countedQuantity":"1","allocations":[{"lotCode":lot,"countedQuantity":"1","unitCost":"2"}]});
    let input = serde_json::json!({"warehouseId":"w","countDate":"2026-09-01","reason":reason,"lines":[line]});
    let create = serde_json::json!({"expectedVersion":0,"contextKey":"a".repeat(64),"input":input});
    let parsed = normalize_initial_count_create(&create.to_string()).unwrap();
    assert!(parsed.normalized.as_str().contains(&lot));
    let update = normalize_service_count_update(&input.to_string()).unwrap();
    assert!(update.normalized.as_str().contains(&lot));
    let action = normalize_initial_count_action(
        &serde_json::json!({"expectedVersion":1,"reason":reason}).to_string(),
    )
    .unwrap();
    assert!(action.normalized.as_str().contains(&reason));
    let mut too_long = input.clone();
    too_long["lines"][0]["allocations"][0]["lotCode"] = serde_json::json!("😀".repeat(101));
    assert!(normalize_service_count_update(&too_long.to_string()).is_err());
    assert!(
        normalize_initial_count_action(
            &serde_json::json!({"expectedVersion":1,"reason":"😀".repeat(2001)}).to_string()
        )
        .is_err()
    );
}
struct Ids;
impl IdentifierSource for Ids {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).unwrap()
    }
}
struct ExpiringIds {
    clock: std::sync::Arc<account::fixture::MutableClock>,
    advanced: bool,
}
impl IdentifierSource for ExpiringIds {
    fn next(&mut self) -> RecordId {
        if !self.advanced {
            self.clock.advance(3_600_001);
            self.advanced = true;
        }
        RecordId::new(uuid::Uuid::new_v4().to_string()).unwrap()
    }
}
fn environment() -> ServiceInitialPhysicalStockEnvironment {
    static ENV: std::sync::OnceLock<ServiceInitialPhysicalStockEnvironment> =
        std::sync::OnceLock::new();
    ENV.get_or_init(|| {
        ServiceInitialPhysicalStockEnvironment::new(
            InitialCountModuleMode::Development,
            "synthetic-field-test".into(),
            None,
        )
    })
    .clone()
}
#[cfg(feature = "field-service-http")]
fn target(
    clock: std::sync::Arc<account::fixture::MutableClock>,
) -> ServiceInitialCountTarget<account::fixture::MutableClock> {
    ServiceInitialCountTarget {
        holding: HoldingId::new("h001").unwrap(),
        company: CompanyId::new("company").unwrap().into(),
        clock,
        environment: environment(),
        files_features: CountBindingFeatures {
            enabled: true,
            read_only: false,
            uploads_frozen: false,
        },
    }
}
#[cfg(feature = "field-service-http")]
fn count_http(
    method: &str,
    path: &str,
    cookie: &str,
    key: Option<&str>,
    body: String,
) -> axum::http::Request<axum::body::Body> {
    let mut r = axum::http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", "acme.example.test")
        .header("origin", "https://acme.example.test")
        .header("cookie", cookie)
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-revision", "8")
        .header("x-erpx-context-assignment", "field-fixture-a")
        .header("x-erpx-context-assignment-version", "3");
    if let Some(k) = key {
        r = r.header("idempotency-key", k);
    }
    r.body(axum::body::Body::from(body)).unwrap()
}
#[cfg(feature = "field-service-http")]
async fn count_http_raw(
    router: &axum::Router,
    request: axum::http::Request<axum::body::Body>,
) -> (axum::http::StatusCode, String) {
    use tower::ServiceExt;
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("private, no-store")
    );
    let bytes = axum::body::to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}
#[cfg(feature = "field-service-http")]
async fn count_http_response(
    router: &axum::Router,
    request: axum::http::Request<axum::body::Body>,
) -> (axum::http::StatusCode, serde_json::Value) {
    let (status, body) = count_http_raw(router, request).await;
    (status, serde_json::from_str(&body).unwrap())
}

fn access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: "inventory.read".into(),
        module: None,
        destination: "services/field-service".into(),
        api: true,
    }
}
fn sources() -> ServiceInitialPhysicalStockSources {
    environment().sources()
}

#[derive(Clone)]
struct CountedSources {
    inner: ServiceInitialPhysicalStockSources,
    attempts: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}
impl erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation
    for CountedSources
{
    fn prepare<'c>(
        &'c self,
        c: &'c mut sqlx::PgConnection,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<'c, (), BusinessError> {
        self.attempts
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.prepare(c)
    }
}

#[tokio::test]
async fn selected_account_creates_and_replays_actual_first_count() {
    for tracking in ["none", "lot"] {
        account::with_system(move|system|async move{
  let p=setup_workspace(system).await;let db=p.pool().raw();
  sqlx::raw_sql(r#"INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES('count-product','company','COUNT-SKU','Synthetic count product',0,'none');
  INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','count_maker','Synthetic Count maker',false,1,'active');
  INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','count_maker',1,'["records.read","inventory.read","inventory.prepare","inventory.approve","workflow.warehouse_manager","workflow.finance_approver","organization.manage","module.inventory.read","module.field_service.read"]','[]','["holding","branch"]','fixture',0);
  INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','count_reviewer','Synthetic Count reviewer',false,1,'active');
  INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','count_reviewer',1,'["inventory.read","inventory.approve","workflow.finance_approver","module.inventory.read","module.field_service.read"]','[]','["holding"]','fixture',0);
  UPDATE assignments SET role='count_maker',valid_from=0 WHERE id='field-fixture-a';
  UPDATE assignments SET role='count_reviewer',valid_from=0 WHERE id='finance-fixture-b';
  INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at) VALUES('count-reviewer-person','fixture-b','company','Synthetic Reviewer','TH','active','fixture',0,0);
  INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES('count-reviewer-engagement','count-reviewer-person','company','employee','salaried','active','2020-01-01','Reviewer','THB','fixture',0,0);
  INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES('company','fixture-b','local:fixture-b','count-reviewer-person','active','local',1);
  INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,control_kind,created_at,updated_at) VALUES
  ('count-ar','company','chart','111','AR','asset','THB','receivable',0,0),('count-ap','company','chart','211','AP','liability','THB','payable',0,0),('count-revenue','company','chart','411','Revenue','revenue','THB','none',0,0),('count-inventory','company','chart','121','Inventory','asset','THB','none',0,0),('count-clearing','company','chart','221','Clearing','liability','THB','none',0,0),('count-cogs','company','chart','511','COGS','expense','THB','none',0,0),('count-input','company','chart','131','Input','asset','THB','none',0,0),('count-output','company','chart','231','Output','liability','THB','none',0,0),('count-cash','company','chart','141','Cash','asset','THB','bank',0,0),('count-variance','company','chart','5400','Variance','expense','THB','none',0,0);
  UPDATE commerce_settings SET currency='THB',receivable_account_id='count-ar',payable_account_id='count-ap',revenue_account_id='count-revenue',inventory_account_id='count-inventory',clearing_account_id='count-clearing',cogs_account_id='count-cogs',input_tax_account_id='count-input',output_tax_account_id='count-output',cash_account_id='count-cash' WHERE company_id='company';"#).execute(db).await.unwrap();
  sqlx::query("UPDATE commerce_products SET tracking_mode=$1 WHERE id='count-product'").bind(tracking).execute(db).await.unwrap();
  let mut tx=db.begin().await.unwrap();
  sqlx::raw_sql(r#"INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) SELECT 'fixture-setup-key','commerce.service-parts-posting-setup.confirm-existing','fixture-a','synthetic-setup-hash','company',jsonb_build_object('id','company','status','confirmed-existing','version',1,'_servicePartsPostingSetup',jsonb_build_object('kind','service-parts-posting-setup','companyId','company','commandId','fixture-setup-key','mode','confirm-existing','mapping',to_jsonb(s)))::text,0,'{"companyId":"company"}' FROM commerce_settings s WHERE company_id='company';
  INSERT INTO commerce_service_parts_posting_sources(company_id,command_id,mode,mapping_json,proof_json,created_by,created_at) SELECT 'company','fixture-setup-key','confirm-existing',to_jsonb(s),jsonb_build_object('kind','service-parts-posting-setup','companyId','company','commandId','fixture-setup-key','mode','confirm-existing','mapping',to_jsonb(s)),'fixture-a',0 FROM commerce_settings s WHERE company_id='company'"#).execute(&mut *tx).await.unwrap();tx.commit().await.unwrap();
  #[cfg(feature="field-service-http")]
  {
   use erpx_commercial_server::public::purchases::current_package_catalogue;
   use erpx_platform_composition::{field_service_parts::FieldServicePartsEnvironment,field_service_reservation_read::{FieldServiceReservationReadConfiguration,FieldServiceReservationReadService},field_service_reservation_read_http::{field_service_reservation_read_router,FieldServiceReservationReadTarget,FieldServiceReadScopeHeaders}};
   use std::sync::Arc;use axum::http::{StatusCode,header::HeaderValue};
   sqlx::query("INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES('http-count-product','company','HTTP-COUNT','Synthetic HTTP count',0,'none')").execute(db).await.unwrap();
   let central=account::login(&p.review.system,"a@example.test",None).await;let child=account::child(&p.review.system,&central,account::ACME).await;
   let now=erpx_platform_shared_server::public::Clock::now(p.review.system.scenario.clock.as_ref()).get();sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES($1,'fixture-a','company','field-fixture-a',3,8,$2,$3)").bind(&child.result.session_id).bind(now+3_600_000).bind(now).execute(db).await.unwrap();let cookie=format!("__Host-erpx-product={}",child.token.expose());
   let base=FieldServiceReservationReadConfiguration::new(FieldServicePartsEnvironment::Development,HoldingId::new("h001").unwrap(),CompanyId::new("company").unwrap(),Arc::new(current_package_catalogue().unwrap())).unwrap();
   let mkrouter=|config|{let service=Arc::new(FieldServiceReservationReadService::new(p.review.authorizer.clone(),config,p.review.system.scenario.clock.clone()));field_service_reservation_read_router(Arc::new(account::fixture::account::policy()),account::fixture::account::holding_registry(),Arc::new(FieldServiceReadScopeHeaders),vec![FieldServiceReservationReadTarget{host:"acme.example.test".into(),holding_slug:"acme".into(),service}]).unwrap()};
   let disabled=mkrouter(base.clone());let router=mkrouter(base.with_source_record(erpx_platform_composition::field_service_source_record::SourceRecordMode::Enforced).with_initial_count(CountBindingFeatures{enabled:true,read_only:false,uploads_frozen:false}));
   let base_path="/api/v1/holdings/acme/field-service/initial-physical-stock";let selected=format!("{base_path}?warehouseId=warehouse&productId=http-count-product&countDate=2026-01-10");
   let (status,off)=count_http_response(&disabled,count_http("GET",&selected,&cookie,None,String::new())).await;assert_eq!(status,StatusCode::FORBIDDEN,"{off}");
   for path in [format!("{base_path}/masters"),format!("{base_path}/masters/flow")] {let (status,body)=count_http_response(&router,count_http("GET",&path,&cookie,None,String::new())).await;assert_eq!(status,StatusCode::NOT_FOUND,"{body}");assert_eq!(body["error"]["code"],"NOT_FOUND","{body}");}
   for path in [format!("{base_path}/masters/flow"),format!("{base_path}/masters/cancel")] {let (status,body)=count_http_response(&router,count_http("POST",&path,&cookie,Some("http-masters"),"{}".into())).await;assert_eq!(status,StatusCode::NOT_FOUND,"{body}");assert_eq!(body["error"]["code"],"NOT_FOUND","{body}");}
   let (status,view)=count_http_response(&router,count_http("GET",&selected,&cookie,None,String::new())).await;assert_eq!(status,StatusCode::OK,"{view}");assert_eq!(view["data"]["canPrepare"],true);let context=view["data"]["contextKey"].as_str().unwrap();
   let body=serde_json::json!({"expectedVersion":0,"contextKey":context,"input":{"warehouseId":"warehouse","countDate":"2026-01-10","reason":"HTTP first count","lines":[{"productId":"http-count-product","countedQuantity":"1","unitCost":"2.00"}]}}).to_string();
   let (status,off)=count_http_response(&disabled,count_http("POST",base_path,&cookie,Some("http-disabled"),body.clone())).await;assert_eq!(status,StatusCode::FORBIDDEN,"{off}");
   for (host,origin,revision,missing,expected) in [("wrong.example.test",None,"8",false,StatusCode::NOT_FOUND),("acme.example.test",Some("https://wrong.example.test"),"8",false,StatusCode::FORBIDDEN),("acme.example.test",None,"9",false,StatusCode::CONFLICT),("acme.example.test",None,"8",true,StatusCode::CONFLICT)] {let mut req=count_http("POST",base_path,&cookie,Some("http-denied"),body.clone());req.headers_mut().insert("host",HeaderValue::from_str(host).unwrap());if let Some(origin)=origin{req.headers_mut().insert("origin",HeaderValue::from_str(origin).unwrap());}req.headers_mut().insert("x-erpx-context-revision",HeaderValue::from_str(revision).unwrap());if missing{req.headers_mut().remove("x-erpx-context-assignment");}let (status,result)=count_http_response(&router,req).await;assert_eq!(status,expected,"{result}");}
   let denied:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id IN ('http-disabled','http-denied','http-masters')),(SELECT count(*) FROM inventory_counts WHERE id IN ('count-http-disabled','count-http-denied')),(SELECT count(*) FROM outbox_events WHERE command_id IN ('http-disabled','http-denied','http-masters'))").fetch_one(db).await.unwrap();assert_eq!(denied,(0,0,0));
   let (status,created)=count_http_raw(&router,count_http("POST",base_path,&cookie,Some("http-count-create"),body.clone())).await;assert_eq!(status,StatusCode::CREATED,"{created}");let created_data:serde_json::Value=serde_json::from_str(&created).unwrap();assert_eq!(created_data["data"]["id"],"count-http-count-create");let (status,retry)=count_http_raw(&router,count_http("POST",base_path,&cookie,Some("http-count-create"),body)).await;assert_eq!(status,StatusCode::CREATED,"{retry}");assert_eq!(created,retry);
   {
    use erpx_workflow_server::public::count_origin_markers::*;
    let mut tx=db.begin().await.unwrap();sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *tx).await.unwrap();
    lock_count_origin_marker_sources(&mut tx).await.unwrap();
    let count=erpx_platform_shared_server::public::RecordId::new("count-http-count-create").unwrap();
    let source=inspect_count_origin_markers(&mut tx,&count).await.unwrap();
    assert_eq!(source.markers(),CountOriginMarkers{initial:false,service:true,pos:false,manufacturing:false});source.require_current(&mut tx).await.unwrap();tx.rollback().await.unwrap();
   }
   let record=format!("{base_path}/count-http-count-create");let (status,workspace)=count_http_response(&router,count_http("GET",&record,&cookie,None,String::new())).await;assert_eq!(status,StatusCode::OK,"{workspace}");assert_eq!(workspace["data"]["record"]["id"],"count-http-count-create");assert!(workspace["data"]["selection"]["warehouseId"].is_null());let (status,flow)=count_http_response(&router,count_http("GET",&format!("{record}/flow"),&cookie,None,String::new())).await;assert_eq!(status,StatusCode::OK,"{flow}");assert_eq!(flow["data"]["kind"],"stock_count");
   // Native notification read/state uses this real created Count, current
   // Inventory authority and original receipt/masters/Flow source witnesses.
   sqlx::query("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at)VALUES('native-count-inbox','company','fixture-a','stock_count','count-http-count-create',1,'Synthetic native Count notification',$1)").bind(now).execute(db).await.unwrap();
   // The workspace fixture owns this persisted Field order; resolve it in the
   // same selected request as the freshly created Count rather than substituting
   // a client-provided source label for a source witness.
   sqlx::query("INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at)VALUES('native-count-field-inbox','company','fixture-a','field_service_order','reserve-order',1,'Synthetic Field notice beside Count',$1)").bind(now-1).execute(db).await.unwrap();
   let path="/api/v1/holdings/acme/field-service/inbox-candidates?all=true&limit=100";
   let (status,inbox)=count_http_response(&router,count_http("GET",path,&cookie,None,String::new())).await;assert_eq!(status,StatusCode::OK,"{inbox}");let item=inbox["data"].as_array().unwrap().iter().find(|r|r["id"]=="native-count-inbox").unwrap();assert_eq!(item["native_field_item"]["href"],"/services/field-service/settings/initial-stock/count-http-count-create");
   let field=inbox["data"].as_array().unwrap().iter().find(|r|r["id"]=="native-count-field-inbox").expect("actual selected Field source remains visible alongside Count");assert_eq!(field["native_field_item"]["href"],"/field-service/reserve-order");
   let state="/api/v1/holdings/acme/field-service/inbox/native-count-inbox/state";
   let (status,ack)=count_http_response(&router,count_http("POST",state,&cookie,Some("native-count-inbox-state"),r#"{"read":true}"#.into())).await;assert_eq!(status,StatusCode::OK,"{ack}");let (status,retry)=count_http_response(&router,count_http("POST",state,&cookie,Some("native-count-inbox-state"),r#"{"read":true}"#.into())).await;assert_eq!(status,StatusCode::OK,"{retry}");assert_eq!(ack,retry);
   let error=sqlx::query("UPDATE staff_notifications SET read_at=NULL WHERE id='native-count-inbox'").execute(db).await.unwrap_err();assert_eq!(error.as_database_error().and_then(|e|e.constraint()),Some("native_field_staff_state_required"));
   let assign=r#"{"stepKey":"submitted","userId":"fixture-b","expectedVersion":0,"recordVersion":1,"reason":"Assign HTTP review"}"#;let (status,result)=count_http_raw(&router,count_http("POST",&format!("{record}/flow"),&cookie,Some("http-count-assign"),assign.into())).await;assert_eq!(status,StatusCode::OK,"{result}");let (status,retry)=count_http_raw(&router,count_http("POST",&format!("{record}/flow"),&cookie,Some("http-count-assign"),assign.into())).await;assert_eq!(status,StatusCode::OK,"{retry}");assert_eq!(result,retry);
   let cancel=r#"{"expectedVersion":1,"reason":"Cancel HTTP count"}"#;let (status,result)=count_http_raw(&router,count_http("POST",&format!("{record}/cancel"),&cookie,Some("http-count-cancel"),cancel.into())).await;assert_eq!(status,StatusCode::OK,"{result}");let result_data:serde_json::Value=serde_json::from_str(&result).unwrap();assert_eq!(result_data["data"]["status"],"cancelled");let (status,retry)=count_http_raw(&router,count_http("POST",&format!("{record}/cancel"),&cookie,Some("http-count-cancel"),cancel.into())).await;assert_eq!(status,StatusCode::OK,"{retry}");assert_eq!(result,retry);
  }
  let authorizer=p.review.authorizer.clone();let clock=p.review.system.scenario.clock.clone();let proof=p.review.maker.clone();let selection=p.selection.clone();
  let view=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof.clone(),move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),{let clock=clock.clone();move|c,current,_|{let clock=clock.clone();Box::pin(async move{let v=read_initial_count_selection(c,current,clock.as_ref(),InitialCountSelection{warehouse_id:Some("warehouse".into()),product_id:Some("count-product".into()),count_date:Some("2026-01-10".into())},&environment()).await?;Ok(serde_json::to_value(v).unwrap())})}}).await.unwrap().unwrap();
  assert_eq!(view["canPrepare"],true,"{view}");let context=view["contextKey"].as_str().unwrap();
  #[cfg(feature="field-service-http")]
  {let selection=p.selection.clone();let response=read_selected_service_initial_count(&authorizer,"acme.example.test",proof.clone(),move||Ok(selection),target(clock.clone()),ServiceInitialCountReadRoute::Selection{query:Some("warehouseId=warehouse&productId=count-product&countDate=2026-01-10".into())}).await.unwrap();let data=serde_json::to_value(response.data).unwrap();assert_eq!(data["contextKey"],context);}
  #[cfg(feature="field-service-http")]
  {let mut stale=p.selection.clone();stale.expected.as_mut().unwrap().revision+=1;let result=read_selected_service_initial_count(&authorizer,"acme.example.test",proof.clone(),move||Ok(stale),target(clock.clone()),ServiceInitialCountReadRoute::Selection{query:None}).await;assert!(result.is_err());}

  #[cfg(feature="field-service-http")]
  for (key,body,expected) in [(Ok("bad-json".to_owned()),"{".to_owned(),"INVALID_JSON"),(Ok(String::new()),"{}".to_owned(),"COMMAND_KEY_REQUIRED"),(Ok("oversized".to_owned())," ".repeat(2*1024*1024+1),"VALIDATION_FAILED")] {let selection=p.selection.clone();let result=execute_selected_service_initial_count(&authorizer,"acme.example.test",proof.clone(),move||Ok(selection),target(clock.clone()),ServiceInitialCountTransportCommand{key,body:axum::body::Body::from(body),route:ServiceInitialCountCommandRoute::Create}).await;assert!(matches!(result,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code==expected));}
  #[cfg(feature="field-service-http")]
  {let mut stale=p.selection.clone();stale.expected.as_mut().unwrap().revision+=1;let result=execute_selected_service_initial_count(&authorizer,"acme.example.test",proof.clone(),move||Ok(stale),target(clock.clone()),ServiceInitialCountTransportCommand{key:Ok("stale-invalid-body".into()),body:axum::body::Body::from("{"),route:ServiceInitialCountCommandRoute::Create}).await;assert!(matches!(result,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code!="INVALID_JSON"));}
  for mismatched_mode in [true,false] {let other=ServiceInitialPhysicalStockEnvironment::new(if mismatched_mode{InitialCountModuleMode::Production}else{InitialCountModuleMode::Development},"other-environment".into(),None);let (fences,used)=if mismatched_mode{(sources(),other)}else{(other.sources(),environment())};let selection=p.selection.clone();let proof=proof.clone();let clock=clock.clone();let denial=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),fences),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=clock.clone();let used=used.clone();Box::pin(async move{read_initial_count_selection(c,current,clock.as_ref(),InitialCountSelection::default(),&used).await.map(|_|())})}).await;assert!(matches!(denial,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(e)) if e.code=="SERVICE_INITIAL_COUNT_FENCE_REQUIRED"));}
  let allocations=if tracking=="lot"{serde_json::json!([{"lotCode":"LOT-COUNT","countedQuantity":"2","unitCost":"3.00"}])}else{serde_json::json!([])};
  let raw=serde_json::json!({"expectedVersion":0,"contextKey":context,"input":{"warehouseId":"warehouse","countDate":"2026-01-10","reason":"Initial actual count","lines":[{"productId":"count-product","countedQuantity":"2","unitCost":"3.00","allocations":allocations}]}}).to_string();
  // A surrogate-containing normalized command must keep its replay identity,
  // but a fresh command must not use U+FFFD as a replacement lookup key.
  {
   let bad=raw.replace("count-product",r"count-\ud800-product");
   let input=normalize_initial_count_create(&bad).unwrap();
   let replacement=normalize_initial_count_create(&bad.replace(r"\ud800","�")).unwrap();
   assert_ne!(input.normalized.as_str(),replacement.normalized.as_str());
   let selection=p.selection.clone();let create_proof=proof.clone();let create_clock=clock.clone();
   let denied=authorizer.execute_with_selected_ingress_deferred("acme.example.test",create_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=create_clock.clone();let input=input.clone();Box::pin(async move{create_service_initial_count(c,current,clock.as_ref(),&mut Ids,"native-surrogate-create",&input,&environment()).await})}).await;
   assert!(matches!(denied,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="VALIDATION_FAILED"));
   let effects:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id='native-surrogate-create'),(SELECT count(*) FROM inventory_counts WHERE id='count-native-surrogate-create'),(SELECT count(*) FROM outbox_events WHERE command_id='native-surrogate-create')").fetch_one(db).await.unwrap();assert_eq!(effects,(0,0,0));
  }
  sqlx::query("INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES('foreign-count-product','foreign-company','FOREIGN-COUNT','Foreign product',0,'none')").execute(db).await.unwrap();
  for (key,bad) in [("stale-count-context",raw.replace(context,&"0".repeat(64))),("foreign-count-selection",raw.replace("count-product","foreign-count-product"))] {let input=normalize_initial_count_create(&bad).unwrap();let selection=p.selection.clone();let proof=proof.clone();let clock=clock.clone();let denied=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=clock.clone();let input=input.clone();Box::pin(async move{create_service_initial_count(c,current,clock.as_ref(),&mut Ids,key,&input,&environment()).await})}).await;assert!(matches!(denied,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="SERVICE_INITIAL_PHYSICAL_STOCK_CONTEXT_CHANGED"),"{key}");}
  let invalid:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id IN ('stale-count-context','foreign-count-selection')),(SELECT count(*) FROM inventory_counts WHERE id IN ('count-stale-count-context','count-foreign-count-selection'))").fetch_one(db).await.unwrap();assert_eq!(invalid,(0,0));
  sqlx::raw_sql("CREATE FUNCTION fixture_late_count_master() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE commerce_products SET name='late source change' WHERE id='count-product'; RETURN NULL; END $$; CREATE TRIGGER fixture_late_count_master AFTER DELETE ON command_assertions FOR EACH STATEMENT EXECUTE FUNCTION fixture_late_count_master()").execute(db).await.unwrap();
  {let input=normalize_initial_count_create(&raw).unwrap();let selection=p.selection.clone();let proof=proof.clone();let clock=clock.clone();let denied=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=clock.clone();let input=input.clone();Box::pin(async move{create_service_initial_count(c,current,clock.as_ref(),&mut Ids,"native-late-master",&input,&environment()).await})}).await;assert!(matches!(&denied,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="SERVICE_INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED"),"{denied:?}");}
  let master:(String,i64,i64)=sqlx::query_as("SELECT name,(SELECT count(*) FROM command_receipts WHERE command_id='native-late-master'),(SELECT count(*) FROM inventory_counts WHERE id='count-native-late-master') FROM commerce_products WHERE id='count-product'").fetch_one(db).await.unwrap();assert_eq!(master,("Synthetic count product".into(),0,0));sqlx::raw_sql("DROP TRIGGER fixture_late_count_master ON command_assertions; DROP FUNCTION fixture_late_count_master()").execute(db).await.unwrap();
  {let original=clock.0.load(std::sync::atomic::Ordering::SeqCst);let input=normalize_initial_count_create(&raw).unwrap();let selection=p.selection.clone();let proof=proof.clone();let moving=clock.clone();let denial=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=moving.clone();let input=input.clone();Box::pin(async move{let mut ids=ExpiringIds{clock:clock.clone(),advanced:false};create_service_initial_count(c,current,clock.as_ref(),&mut ids,"native-expired-create",&input,&environment()).await})}).await;clock.0.store(original,std::sync::atomic::Ordering::SeqCst);assert!(matches!(denial,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="WORK_AUTHORITY_EXPIRED"));let n:i64=sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id='native-expired-create'").fetch_one(db).await.unwrap();assert_eq!(n,0);}
  sqlx::raw_sql("CREATE FUNCTION fixture_late_count_create() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE inventory_count_lines SET counted_value_minor=counted_value_minor+1 WHERE count_id='count-native-create-late'; RETURN NULL; END $$; CREATE TRIGGER fixture_late_count_create AFTER DELETE ON command_assertions FOR EACH STATEMENT EXECUTE FUNCTION fixture_late_count_create()").execute(db).await.unwrap();
  {let input=normalize_initial_count_create(&raw).unwrap();let selection=p.selection.clone();let proof=proof.clone();let clock=clock.clone();let denied=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=clock.clone();let input=input.clone();Box::pin(async move{create_service_initial_count(c,current,clock.as_ref(),&mut Ids,"native-create-late",&input,&environment()).await})}).await;assert!(matches!(&denied,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="SERVICE_INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED"),"{denied:?}");}
  let late_create:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id='native-create-late'),(SELECT count(*) FROM inventory_counts WHERE id='count-native-create-late'),(SELECT count(*) FROM inventory_service_initial_physical_sources WHERE count_id='count-native-create-late')").fetch_one(db).await.unwrap();assert_eq!(late_create,(0,0,0));sqlx::raw_sql("DROP TRIGGER fixture_late_count_create ON command_assertions; DROP FUNCTION fixture_late_count_create()").execute(db).await.unwrap();
  #[cfg(feature="field-service-http")]
  for _ in 0..2 {let selection=p.selection.clone();let response=execute_selected_service_initial_count(&authorizer,"acme.example.test",proof.clone(),move||Ok(selection),target(clock.clone()),ServiceInitialCountTransportCommand{key:Ok("native-count-create".into()),body:axum::body::Body::from(raw.clone()),route:ServiceInitialCountCommandRoute::Create}).await.unwrap();let result=serde_json::to_value(response.data).unwrap();assert_eq!(result,serde_json::json!({"id":"count-native-count-create","status":"draft","version":1}));}
  #[cfg(not(feature="field-service-http"))]
  for _ in 0..2 {let input=normalize_initial_count_create(&raw).unwrap();let selection=p.selection.clone();let clock=clock.clone();let proof=proof.clone();let result=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=clock.clone();let input=input.clone();Box::pin(async move{create_service_initial_count(c,current,clock.as_ref(),&mut Ids,"native-count-create",&input,&environment()).await})}).await.unwrap().unwrap();assert_eq!(result,serde_json::json!({"id":"count-native-count-create","status":"draft","version":1}));}
  {let input=normalize_initial_count_create(&raw.replace("Initial actual count","Different count reason")).unwrap();let selection=p.selection.clone();let conflict_proof=proof.clone();let conflict_clock=clock.clone();let result=authorizer.execute_with_selected_ingress_deferred("acme.example.test",conflict_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=conflict_clock.clone();let input=input.clone();Box::pin(async move{create_service_initial_count(c,current,clock.as_ref(),&mut Ids,"native-count-create",&input,&environment()).await})}).await;assert!(matches!(result,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="IDEMPOTENCY_CONFLICT"));}
  #[cfg(feature="field-service-http")]
  for route in [ServiceInitialCountReadRoute::Record{id:"count-native-count-create".into(),query:None},ServiceInitialCountReadRoute::Flow{id:"count-native-count-create".into(),query:None}] {let selection=p.selection.clone();let response=read_selected_service_initial_count(&authorizer,"acme.example.test",proof.clone(),move||Ok(selection),target(clock.clone()),route.clone()).await.unwrap();let data=serde_json::to_value(response.data).unwrap();match route {ServiceInitialCountReadRoute::Record{..}=>{assert_eq!(data["currency"],"THB");assert_eq!(data["record"]["id"],"count-native-count-create");assert_eq!(data["selection"]["warehouseId"],serde_json::Value::Null);assert_eq!(data["readiness"]["postingConfigured"],false);},_=>assert_eq!(data["kind"],"stock_count")}}
  #[cfg(feature="field-service-http")]
  for route in [ServiceInitialCountReadRoute::Selection{query:Some("warehouseId=warehouse&warehouseId=warehouse".into())},ServiceInitialCountReadRoute::Selection{query:Some("countDate=2026-02-30".into())},ServiceInitialCountReadRoute::Record{id:"count-native-count-create".into(),query:Some("productId=x".into())}] {let selection=p.selection.clone();let result=read_selected_service_initial_count(&authorizer,"acme.example.test",proof.clone(),move||Ok(selection),target(clock.clone()),route).await;assert!(matches!(result,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="VALIDATION_FAILED"));}
  let counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id='native-count-create'),(SELECT count(*) FROM inventory_service_initial_physical_sources WHERE count_id='count-native-count-create'),(SELECT count(*) FROM inventory_count_lines WHERE count_id='count-native-count-create')").fetch_one(db).await.unwrap();assert_eq!(counts,(1,1,1));
  sqlx::raw_sql("INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,created_by,created_at,updated_at) VALUES('count-set','company','stock_count','count-native-count-create','action','submit','count_sheet',1,1,'internal','{}','fixture-a',1,1); INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) VALUES('count-upload','stock_count','count-native-count-create','count_sheet','sheet.pdf','application/pdf',100,'stage-count','ready','fixture-a',9007199254740991,1,1); INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,source_state) VALUES('count-attachment','count-upload','stock_count','count-native-count-create','count_sheet','object-count',1,'sheet.pdf','application/pdf',100,repeat('a',64),'fixture-a',1,'company','available'); INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at) VALUES('count-link','count-set','count-attachment','draft','fixture-a',1,9007199254740991)").execute(db).await.unwrap();
  // Fresh Flow assignments cannot resolve a lone surrogate as a different
  // user or step; the replay identity stays distinct.
  {
   let before:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM flow_routes WHERE kind='stock_count' AND record_id='count-native-count-create'),(SELECT count(*) FROM staff_notifications WHERE record_type='stock_count' AND record_id='count-native-count-create'),(SELECT version FROM inventory_counts WHERE id='count-native-count-create')").fetch_one(db).await.unwrap();
   for (key,body) in [
    ("native-surrogate-flow-user",r#"{"stepKey":"submitted","userId":"fixture-\ud800","expectedVersion":0,"recordVersion":1,"reason":"Independent review"}"#),
    ("native-surrogate-flow-step",r#"{"stepKey":"submitted-\ud800","userId":"fixture-b","expectedVersion":0,"recordVersion":1,"reason":"Independent review"}"#),
   ] {
    let input=normalize_stock_count_assignment(body).unwrap();
    let replacement=normalize_stock_count_assignment(&body.replace(r"\ud800","�")).unwrap();
    assert_ne!(input.as_str(),replacement.as_str());
    let selection=p.selection.clone();let flow_proof=proof.clone();let flow_clock=clock.clone();
    let denied=authorizer.execute_with_selected_ingress_deferred("acme.example.test",flow_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=flow_clock.clone();let input=input.clone();Box::pin(async move{assign_service_count_flow(c,current,clock.as_ref(),&mut Ids,ServiceCountAssignmentCommand{key,id:"count-native-count-create",input:&input},&environment()).await})}).await;
    assert!(matches!(&denied,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="VALIDATION_FAILED"),"{key}: {denied:?}");
   }
   let after:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM flow_routes WHERE kind='stock_count' AND record_id='count-native-count-create'),(SELECT count(*) FROM staff_notifications WHERE record_type='stock_count' AND record_id='count-native-count-create'),(SELECT version FROM inventory_counts WHERE id='count-native-count-create')").fetch_one(db).await.unwrap();assert_eq!(after,before);
   let effects:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id IN ('native-surrogate-flow-user','native-surrogate-flow-step')),(SELECT count(*) FROM audit_events WHERE command_id IN ('native-surrogate-flow-user','native-surrogate-flow-step')),(SELECT count(*) FROM outbox_events WHERE command_id IN ('native-surrogate-flow-user','native-surrogate-flow-step'))").fetch_one(db).await.unwrap();assert_eq!(effects,(0,0,0));
  }
  let assignment=normalize_stock_count_assignment(r#"{"stepKey":"submitted","userId":"fixture-b","expectedVersion":0,"recordVersion":1,"reason":"Independent Count review"}"#).unwrap();
  {
   let input=normalize_initial_count_action(r#"{"expectedVersion":1,"reason":"Submit evidence","attachmentSetIds":["count-\ud800"]}"#).unwrap();
   let replacement=normalize_initial_count_action(r#"{"expectedVersion":1,"reason":"Submit evidence","attachmentSetIds":["count-�"]}"#).unwrap();
   assert_ne!(input.normalized.as_str(),replacement.normalized.as_str());
   let selection=p.selection.clone();let action_proof=proof.clone();let action_clock=clock.clone();
   let denied=authorizer.execute_with_selected_ingress_deferred("acme.example.test",action_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=action_clock.clone();let input=input.clone();Box::pin(async move{execute_service_count_action(c,current,clock.as_ref(),&mut Ids,ServiceCountActionCommand{key:"native-surrogate-action",id:"count-native-count-create",action:CountAction::Submit,input:&input,files_features:CountBindingFeatures{enabled:true,read_only:false,uploads_frozen:false}},&environment()).await})}).await;
   assert!(matches!(denied,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="VALIDATION_FAILED"));
   let effects:(i64,String,String)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id='native-surrogate-action'),(SELECT status FROM inventory_counts WHERE id='count-native-count-create'),(SELECT state FROM attachment_sets WHERE id='count-set')").fetch_one(db).await.unwrap();assert_eq!(effects,(0,"draft".into(),"draft".into()));
  }

  for suffix in ["hash","result","authority","timestamp","audit","outbox"] {let key=format!("native-assignment-receipt-{suffix}");let sql="CREATE FUNCTION fixture_late_receipt() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE command_receipts SET request_hash=CASE WHEN command_id='native-assignment-receipt-hash' THEN 'tampered' ELSE request_hash END,result_json=CASE WHEN command_id='native-assignment-receipt-result' THEN '{}' ELSE result_json END,authority_json=CASE WHEN command_id='native-assignment-receipt-authority' THEN '{}' ELSE authority_json END,created_at=CASE WHEN command_id='native-assignment-receipt-timestamp' THEN created_at+1 ELSE created_at END WHERE command_id IN ('native-assignment-receipt-hash','native-assignment-receipt-result','native-assignment-receipt-authority','native-assignment-receipt-timestamp'); UPDATE audit_events SET actor_id='tampered' WHERE command_id='native-assignment-receipt-audit'; UPDATE outbox_events SET payload_json='{}' WHERE command_id='native-assignment-receipt-outbox'; RETURN NULL; END $$; CREATE TRIGGER fixture_late_receipt AFTER DELETE ON command_assertions FOR EACH STATEMENT EXECUTE FUNCTION fixture_late_receipt()";sqlx::raw_sql(sql).execute(db).await.unwrap();let selection=p.selection.clone();let attempt_proof=proof.clone();let attempt_clock=clock.clone();let input=assignment.clone();let action_key=key.clone();let denied=authorizer.execute_with_selected_ingress_deferred("acme.example.test",attempt_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=attempt_clock.clone();let input=input.clone();let key=action_key.clone();Box::pin(async move{assign_service_count_flow(c,current,clock.as_ref(),&mut Ids,ServiceCountAssignmentCommand{key:&key,id:"count-native-count-create",input:&input},&environment()).await})}).await;assert!(matches!(&denied,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="SERVICE_INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED"),"{denied:?}");let rows:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id=$1),(SELECT count(*) FROM flow_routes WHERE kind='stock_count' AND record_id='count-native-count-create'),(SELECT count(*) FROM staff_notifications WHERE record_type='stock_count' AND record_id='count-native-count-create')").bind(&key).fetch_one(db).await.unwrap();assert_eq!(rows,(0,0,0));sqlx::raw_sql("DROP TRIGGER fixture_late_receipt ON command_assertions; DROP FUNCTION fixture_late_receipt()").execute(db).await.unwrap();}
  sqlx::raw_sql("CREATE FUNCTION fixture_late_count_assignment() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE staff_notifications SET message='tampered' WHERE record_type='stock_count' AND record_id='count-native-count-create'; RETURN NULL; END $$; CREATE TRIGGER fixture_late_count_assignment AFTER DELETE ON command_assertions FOR EACH STATEMENT EXECUTE FUNCTION fixture_late_count_assignment()").execute(db).await.unwrap();
  {let selection=p.selection.clone();let proof=proof.clone();let clock=clock.clone();let assignment=assignment.clone();let denied=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=clock.clone();let assignment=assignment.clone();Box::pin(async move{assign_service_count_flow(c,current,clock.as_ref(),&mut Ids,ServiceCountAssignmentCommand{key:"native-assign-late",id:"count-native-count-create",input:&assignment},&environment()).await})}).await;assert!(matches!(denied,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="COUNT_FLOW_NOTIFICATION_CHANGED"));}
  let late_assignment:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id='native-assign-late'),(SELECT count(*) FROM flow_routes WHERE kind='stock_count' AND record_id='count-native-count-create'),(SELECT count(*) FROM staff_notifications WHERE record_type='stock_count' AND record_id='count-native-count-create')").fetch_one(db).await.unwrap();assert_eq!(late_assignment,(0,0,0));sqlx::raw_sql("DROP TRIGGER fixture_late_count_assignment ON command_assertions; DROP FUNCTION fixture_late_count_assignment()").execute(db).await.unwrap();
  for _ in 0..2 {let selection=p.selection.clone();let proof=proof.clone();let clock=clock.clone();let assignment=assignment.clone();let result=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=clock.clone();let assignment=assignment.clone();Box::pin(async move{assign_service_count_flow(c,current,clock.as_ref(),&mut Ids,ServiceCountAssignmentCommand{key:"native-count-assign",id:"count-native-count-create",input:&assignment},&environment()).await})}).await.unwrap().unwrap();assert_eq!(result,serde_json::json!({"id":"count-native-count-create","version":2}));}
  {let selection=p.selection.clone();let proof=proof.clone();let clock=clock.clone();let assignment=assignment.clone();let stale=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=clock.clone();let assignment=assignment.clone();Box::pin(async move{assign_service_count_flow(c,current,clock.as_ref(),&mut Ids,ServiceCountAssignmentCommand{key:"native-stale-assign",id:"count-native-count-create",input:&assignment},&environment()).await})}).await;assert!(matches!(stale,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="VERSION_CONFLICT"));}
  for suffix in ["hash","result","authority","timestamp","audit","outbox"] {let key=format!("native-action-receipt-{suffix}");let sql="CREATE FUNCTION fixture_late_receipt() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE command_receipts SET request_hash=CASE WHEN command_id='native-action-receipt-hash' THEN 'tampered' ELSE request_hash END,result_json=CASE WHEN command_id='native-action-receipt-result' THEN '{}' ELSE result_json END,authority_json=CASE WHEN command_id='native-action-receipt-authority' THEN '{}' ELSE authority_json END,created_at=CASE WHEN command_id='native-action-receipt-timestamp' THEN created_at+1 ELSE created_at END WHERE command_id IN ('native-action-receipt-hash','native-action-receipt-result','native-action-receipt-authority','native-action-receipt-timestamp'); UPDATE audit_events SET actor_id='tampered' WHERE command_id='native-action-receipt-audit'; UPDATE outbox_events SET payload_json='{}' WHERE command_id='native-action-receipt-outbox'; RETURN NULL; END $$; CREATE TRIGGER fixture_late_receipt AFTER DELETE ON command_assertions FOR EACH STATEMENT EXECUTE FUNCTION fixture_late_receipt()";sqlx::raw_sql(sql).execute(db).await.unwrap();let input=normalize_initial_count_action(r#"{"expectedVersion":1,"reason":"Submit count evidence","attachmentSetIds":["count-set"]}"#).unwrap();let selection=p.selection.clone();let attempt_proof=proof.clone();let attempt_clock=clock.clone();let action_key=key.clone();let denied=authorizer.execute_with_selected_ingress_deferred("acme.example.test",attempt_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=attempt_clock.clone();let input=input.clone();let key=action_key.clone();Box::pin(async move{execute_service_count_action(c,current,clock.as_ref(),&mut Ids,ServiceCountActionCommand{key:&key,id:"count-native-count-create",action:CountAction::Submit,input:&input,files_features:CountBindingFeatures{enabled:true,read_only:false,uploads_frozen:false}},&environment()).await})}).await;assert!(matches!(&denied,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="SERVICE_INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED"),"{denied:?}");let rows:(i64,String,String)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id=$1),(SELECT status FROM inventory_counts WHERE id='count-native-count-create'),(SELECT state FROM attachment_sets WHERE id='count-set')").bind(&key).fetch_one(db).await.unwrap();assert_eq!(rows,(0,"draft".into(),"draft".into()));sqlx::raw_sql("DROP TRIGGER fixture_late_receipt ON command_assertions; DROP FUNCTION fixture_late_receipt()").execute(db).await.unwrap();}
  sqlx::raw_sql("CREATE FUNCTION fixture_late_count_files() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) VALUES('late-files-event','company','count-set','fixture-a','set.bound','{}',1); RETURN NULL; END $$; CREATE TRIGGER fixture_late_count_files AFTER DELETE ON command_assertions FOR EACH STATEMENT EXECUTE FUNCTION fixture_late_count_files()").execute(db).await.unwrap();
  {let input=normalize_initial_count_action(r#"{"expectedVersion":1,"reason":"Submit count evidence","attachmentSetIds":["count-set"]}"#).unwrap();let selection=p.selection.clone();let proof=proof.clone();let clock=clock.clone();let denied=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=clock.clone();let input=input.clone();Box::pin(async move{execute_service_count_action(c,current,clock.as_ref(),&mut Ids,ServiceCountActionCommand{key:"native-submit-late",id:"count-native-count-create",action:CountAction::Submit,input:&input,files_features:CountBindingFeatures{enabled:true,read_only:false,uploads_frozen:false}},&environment()).await})}).await;assert!(matches!(denied,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="ATTACHMENT_SET_CHANGED"));}
  let late_files:(String,String,i64)=sqlx::query_as("SELECT (SELECT status FROM inventory_counts WHERE id='count-native-count-create'),(SELECT state FROM attachment_sets WHERE id='count-set'),(SELECT count(*) FROM command_receipts WHERE command_id='native-submit-late')").fetch_one(db).await.unwrap();assert_eq!(late_files,("draft".into(),"draft".into(),0));sqlx::raw_sql("DROP TRIGGER fixture_late_count_files ON command_assertions; DROP FUNCTION fixture_late_count_files()").execute(db).await.unwrap();
  for (key,action,version,status,reviewer) in [("native-count-submit",CountAction::Submit,1,"submitted",false),("native-count-approve",CountAction::Approve,2,"approved",true),("native-count-post",CountAction::Post,3,"posted",true)] {
   if action==CountAction::Approve {let input=normalize_initial_count_action(r#"{"expectedVersion":2,"reason":"Self review forbidden"}"#).unwrap();let selection=p.selection.clone();let proof=proof.clone();let clock=clock.clone();let denied=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=clock.clone();let input=input.clone();Box::pin(async move{execute_service_count_action(c,current,clock.as_ref(),&mut Ids,ServiceCountActionCommand{key:"native-self-approve",id:"count-native-count-create",action:CountAction::Approve,input:&input,files_features:CountBindingFeatures{enabled:true,read_only:false,uploads_frozen:false}},&environment()).await})}).await;assert!(matches!(denied,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="COUNT_ACTION_FORBIDDEN"));}
   if action==CountAction::Post {
    sqlx::raw_sql("CREATE FUNCTION fixture_tamper_count_decision() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE decision_evidence SET input_digest=repeat('0',64) WHERE command_id='native-post-tamper'; RETURN NULL; END $$; CREATE TRIGGER fixture_tamper_count_decision AFTER DELETE ON command_assertions FOR EACH STATEMENT EXECUTE FUNCTION fixture_tamper_count_decision()").execute(db).await.unwrap();
    let input=normalize_initial_count_action(r#"{"expectedVersion":3,"reason":"Post with tampered evidence"}"#).unwrap();let selection=p.review.reviewer_selection.clone();let proof=p.review.reviewer.clone();let clock=clock.clone();
    let denied=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=clock.clone();let input=input.clone();Box::pin(async move{execute_service_count_action(c,current,clock.as_ref(),&mut Ids,ServiceCountActionCommand{key:"native-post-tamper",id:"count-native-count-create",action:CountAction::Post,input:&input,files_features:CountBindingFeatures{enabled:true,read_only:false,uploads_frozen:false}},&environment()).await})}).await;assert!(matches!(&denied,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="SERVICE_INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED"),"{denied:?}");
    let rolled:(String,i64,i64,i64,i64)=sqlx::query_as("SELECT status,version,(SELECT count(*) FROM command_receipts WHERE command_id='native-post-tamper'),(SELECT count(*) FROM finance_journals WHERE source_type='stock_count' AND source_id='count-native-count-create'),(SELECT count(*) FROM commerce_stock WHERE warehouse_id='warehouse' AND product_id='count-product') FROM inventory_counts WHERE id='count-native-count-create'").fetch_one(db).await.unwrap();assert_eq!(rolled,("approved".into(),3,0,0,0));
    sqlx::raw_sql("DROP TRIGGER fixture_tamper_count_decision ON command_assertions; DROP FUNCTION fixture_tamper_count_decision()").execute(db).await.unwrap();
   }
   let sets=if action==CountAction::Submit{vec!["count-set"]}else{vec![]};let input=normalize_initial_count_action(&serde_json::json!({"expectedVersion":version,"reason":"Reviewed actual count","attachmentSetIds":sets}).to_string()).unwrap();
   for _ in 0..2 {let selection=if reviewer{p.review.reviewer_selection.clone()}else{p.selection.clone()};let proof=if reviewer{p.review.reviewer.clone()}else{proof.clone()};let clock=clock.clone();let input=input.clone();
    let result=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=clock.clone();let input=input.clone();Box::pin(async move{execute_service_count_action(c,current,clock.as_ref(),&mut Ids,ServiceCountActionCommand{key,id:"count-native-count-create",action,input:&input,files_features:CountBindingFeatures{enabled:true,read_only:false,uploads_frozen:false}},&environment()).await})}).await.unwrap().unwrap();
    assert_eq!(result["status"],status,"{result}");assert_eq!(result["version"],version+1);
   }
  }
  // Historical replays remain valid after the Count and route have advanced and
  // after outbox delivery. Corrupt committed evidence one field at a time.
  // Use real native claim/retry/projection/ack ports. An unfiltered legacy
  // UPDATE is deliberately fenced; fixture delivery cannot bypass that guard.
  let delivery_now=erpx_platform_shared_server::public::Clock::now(clock.as_ref()).get();
  for key in ["native-count-assign","native-count-post"] {
   let mut tx=db.begin().await.unwrap();
   let owned=format!("({}) AND e.command_id='{key}'",erpx_inventory_server::public::service_count_outbox::SERVICE_COUNT_OUTBOX_QUARANTINE);
   let event=erpx_workflow_server::public::service_count_outbox::claim(&mut tx,&owned,"native-replay-transient",delivery_now).await.unwrap().unwrap();
   assert!(erpx_workflow_server::public::service_count_outbox::fail(&mut tx,&event,delivery_now,"SYNTHETIC_TRANSIENT").await.unwrap());tx.commit().await.unwrap();
  }
  let replay_write=db.clone();
  projection_fixture::with_database(2,move|read|async move{
   use erpx_platform_runtime_server::public::postgres::{load_migrations,migrate_database,MigrationTrack};
   let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");let files=load_migrations(&root,MigrationTrack::HoldingRead).await.unwrap();migrate_database(&read,MigrationTrack::HoldingRead,&files).await.unwrap();
   for _ in 0..64{if !erpx_platform_composition::service_count_worker::run_once(&replay_write,read.raw(),"native-replay-project",delivery_now+10000).await.unwrap(){break;}}
   let receipts:i64=sqlx::query_scalar("SELECT count(*) FROM projection_receipts WHERE event_id=ANY($1)").bind(sqlx::query_scalar::<_,String>("SELECT id FROM outbox_events WHERE command_id IN('native-count-assign','native-count-post')").fetch_all(&replay_write).await.unwrap()).fetch_one(read.raw()).await.unwrap();assert_eq!(receipts,2);
  }).await;
  for is_assignment in [true,false] {
   let key=if is_assignment {"native-count-assign"} else {"native-count-post"};
   let delivered:(i64,Option<i64>,Option<i64>)=sqlx::query_as("SELECT attempts,processed_at,published_at FROM outbox_events WHERE command_id=$1").bind(key).fetch_one(db).await.unwrap();assert_eq!(delivered.0,2);assert!(delivered.1.is_some_and(|at|at>=delivery_now+10000));assert_eq!(delivered.1,delivered.2);
   let mut cases=vec![("command_receipts","result_json","{}"),("command_receipts","result_json",r#"{"id":"wrong","version":999}"#),("command_receipts","authority_json","{}"),("command_receipts","actor_id","tampered"),("command_receipts","operation","tampered"),("command_receipts","record_id","tampered"),("audit_events","actor_id","tampered"),("outbox_events","payload_json","{}"),("flow_events","actor_user_id","tampered"),("flow_events","reason","tampered")];
   if !is_assignment {cases.push(("flow_events","step_key","draft"));cases.push(("flow_events","next_user_id","wrong-user"));cases.push(("decision_evidence","actor_id","tampered"));cases.push(("decision_evidence","action","tampered"));cases.push(("command_receipts","result_json",r#"{"id":"count-native-count-create","status":"approved","version":4,"journalId":null}"#));cases.push(("command_receipts","result_json",r#"{"id":"count-native-count-create","status":"posted","version":4,"journalId":null}"#));}
   for table in cases.into_iter().map(Some).chain(std::iter::once(None)) {
    let (restore, original)=if let Some((table,column,tamper))=table { let read=format!("SELECT {column} FROM {table} WHERE command_id=$1");let original:Option<String>=sqlx::query_scalar(sqlx::AssertSqlSafe(read.as_str())).bind(key).fetch_one(db).await.unwrap();let update=format!("UPDATE {table} SET {column}=$2 WHERE command_id=$1");let attempt=sqlx::query(sqlx::AssertSqlSafe(update.as_str())).bind(key).bind(tamper).execute(db).await;if table=="outbox_events" || table=="flow_events" && ["actor_user_id","reason","step_key"].contains(&column) {let error=attempt.unwrap_err();let constraint=if table=="outbox_events"{"native_outbox_runtime_required"}else{"flow_event_identity_immutable"};assert!(error.as_database_error().is_some_and(|e|e.code().as_deref()==Some("23514") && e.constraint()==Some(constraint)));let after:Option<String>=sqlx::query_scalar(sqlx::AssertSqlSafe(read.as_str())).bind(key).fetch_one(db).await.unwrap();assert_eq!(after,original);continue;}attempt.unwrap();(Some(update),Some(original)) }else{(None,None)};
    let selection=if is_assignment{p.selection.clone()}else{p.review.reviewer_selection.clone()};let replay_proof=if is_assignment{proof.clone()}else{p.review.reviewer.clone()};let replay_clock=clock.clone();let assign=assignment.clone();
    let result=authorizer.execute_with_selected_ingress_deferred("acme.example.test",replay_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=replay_clock.clone();let assign=assign.clone();Box::pin(async move{if is_assignment {assign_service_count_flow(c,current,clock.as_ref(),&mut Ids,ServiceCountAssignmentCommand{key,id:"count-native-count-create",input:&assign},&environment()).await} else {let input=normalize_initial_count_action(r#"{"expectedVersion":3,"reason":"Reviewed actual count","attachmentSetIds":[]}"#)?;execute_service_count_action(c,current,clock.as_ref(),&mut Ids,ServiceCountActionCommand{key,id:"count-native-count-create",action:CountAction::Post,input:&input,files_features:CountBindingFeatures{enabled:true,read_only:false,uploads_frozen:false}},&environment()).await}})}).await;
    if let (Some(update),Some(original))=(restore,original) {assert!(matches!(result,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(ref e)) if e.code=="SERVICE_INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED" || e.code=="IDEMPOTENCY_CONFLICT"),"unexpected replay outcome for {update}: {result:?}");sqlx::query(sqlx::AssertSqlSafe(update.as_str())).bind(key).bind(original).execute(db).await.unwrap();}else{let saved=result.unwrap().unwrap();assert_eq!(saved["id"],"count-native-count-create");}
   }
  }
  #[cfg(feature="field-service-http")]
  {let selection=p.selection.clone();let raw=r#"{"stepKey":"submitted","userId":"fixture-b","expectedVersion":0,"recordVersion":1,"reason":"Independent Count review"}"#;let response=execute_selected_service_initial_count(&authorizer,"acme.example.test",proof.clone(),move||Ok(selection),target(clock.clone()),ServiceInitialCountTransportCommand{key:Ok("native-count-assign".into()),body:axum::body::Body::from(raw),route:ServiceInitialCountCommandRoute::Assign{id:"count-native-count-create".into()}}).await.unwrap();assert_eq!(serde_json::to_value(response.data).unwrap()["version"],2);}
  #[cfg(feature="field-service-http")]
  {let selection=p.review.reviewer_selection.clone();let raw=r#"{"expectedVersion":3,"reason":"Reviewed actual count","attachmentSetIds":[]}"#;let response=execute_selected_service_initial_count(&authorizer,"acme.example.test",p.review.reviewer.clone(),move||Ok(selection),target(clock.clone()),ServiceInitialCountTransportCommand{key:Ok("native-count-post".into()),body:axum::body::Body::from(raw),route:ServiceInitialCountCommandRoute::Action{id:"count-native-count-create".into(),action:CountAction::Post}}).await.unwrap();assert_eq!(serde_json::to_value(response.data).unwrap()["status"],"posted");}
  let effects:(i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT quantity_milli FROM commerce_stock WHERE warehouse_id='warehouse' AND product_id='count-product'),(SELECT value_minor FROM commerce_stock WHERE warehouse_id='warehouse' AND product_id='count-product'),(SELECT count(*) FROM finance_journals WHERE source_type='stock_count' AND source_id='count-native-count-create'),(SELECT count(*) FROM decision_evidence WHERE record_id='count-native-count-create')").fetch_one(db).await.unwrap();assert_eq!(effects,(2000,600,1,2));
  let binding:(String,i64)=sqlx::query_as("SELECT state,(SELECT count(*) FROM attachment_events WHERE set_id='count-set' AND action='set.bound') FROM attachment_sets WHERE id='count-set'").fetch_one(db).await.unwrap();assert_eq!(binding,("bound".into(),1));
  {let selection=p.selection.clone();let read_proof=proof.clone();let read_clock=clock.clone();let (record,flow)=authorizer.execute_with_selected_ingress_deferred("acme.example.test",read_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=read_clock.clone();Box::pin(async move{let record=read_service_initial_count(c,current,clock.as_ref(),"count-native-count-create",&environment()).await?;let flow=read_service_initial_count_flow(c,current,clock.as_ref(),"count-native-count-create",&environment()).await?;Ok((record,flow))})}).await.unwrap().unwrap();assert_eq!(record["status"],"posted");assert_eq!(record["terminalHistory"],true);assert_eq!(record["countedQuantity"],"2.000");assert_eq!(record["countedValue"],"6.00");assert_eq!(flow["state"],"posted");assert!(flow["history"].as_array().unwrap().len()>=4);}
  let denied:i64=sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id IN ('native-self-approve','native-stale-assign','native-post-tamper')").fetch_one(db).await.unwrap();assert_eq!(denied,0);
  if tracking=="lot"{let lot:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM inventory_lots WHERE product_id='count-product' AND lot_code='LOT-COUNT'),(SELECT sum(b.quantity_milli)::bigint FROM inventory_lot_balances b JOIN inventory_lots l ON l.id=b.lot_id WHERE l.product_id='count-product'),(SELECT count(*) FROM inventory_lot_moves m JOIN inventory_lots l ON l.id=m.lot_id WHERE l.product_id='count-product')").fetch_one(db).await.unwrap();assert_eq!(lot,(1,2000,1));}
  // Synthetic later POS stock history tests retained replay independently of
  // the original first-stock precondition; it is not a POS business journey.
  sqlx::raw_sql("BEGIN; INSERT INTO pos_stock_moves(id,company_id,warehouse_id,product_id,source_id,source_number,kind,quantity_milli,value_minor,movement_date,created_at) VALUES('later-pos-fixture','company','warehouse','count-product','later-sale-fixture','LATER-SALE','sale',-1000,-300,'2026-01-11',2); UPDATE inventory_lot_balances b SET quantity_milli=1000,value_minor=300,version=b.version+1 FROM inventory_lots l WHERE b.lot_id=l.id AND b.warehouse_id='warehouse' AND l.product_id='count-product'; UPDATE commerce_stock SET quantity_milli=1000,value_minor=300,version=version+1 WHERE warehouse_id='warehouse' AND product_id='count-product'; COMMIT").execute(db).await.unwrap();
  {let input=normalize_initial_count_create(&raw).unwrap();let selection=p.selection.clone();let replay_proof=proof.clone();let replay_clock=clock.clone();let saved=authorizer.execute_with_selected_ingress_deferred("acme.example.test",replay_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=replay_clock.clone();let input=input.clone();Box::pin(async move{create_service_initial_count(c,current,clock.as_ref(),&mut Ids,"native-count-create",&input,&environment()).await})}).await.unwrap().unwrap();assert_eq!(saved,serde_json::json!({"id":"count-native-count-create","status":"draft","version":1}));}
  {let original:String=sqlx::query_scalar("SELECT result_json FROM command_receipts WHERE command_id='native-count-post'").fetch_one(db).await.unwrap();let original:serde_json::Value=serde_json::from_str(&original).unwrap();let input=normalize_initial_count_action(r#"{"expectedVersion":3,"reason":"Reviewed actual count","attachmentSetIds":[]}"#).unwrap();let selection=p.review.reviewer_selection.clone();let replay_proof=p.review.reviewer.clone();let replay_clock=clock.clone();let saved=authorizer.execute_with_selected_ingress_deferred("acme.example.test",replay_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=replay_clock.clone();let input=input.clone();Box::pin(async move{execute_service_count_action(c,current,clock.as_ref(),&mut Ids,ServiceCountActionCommand{key:"native-count-post",id:"count-native-count-create",action:CountAction::Post,input:&input,files_features:CountBindingFeatures{enabled:true,read_only:false,uploads_frozen:false}},&environment()).await})}).await.unwrap().unwrap();assert_eq!(saved,original);}
  let later:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM inventory_ledger WHERE id='later-pos-fixture'),(SELECT count(*) FROM command_receipts WHERE command_id='native-count-create'),(SELECT count(*) FROM command_receipts WHERE command_id='native-count-post')").fetch_one(db).await.unwrap();assert_eq!(later,(1,1,1));
  sqlx::query("INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES('reject-product','company','REJECT-SKU','Synthetic rejected count product',0,'none')").execute(db).await.unwrap();
  let selection=p.selection.clone();let selected_proof=proof.clone();let selected_clock=clock.clone();let rejected_view=authorizer.execute_with_selected_ingress_deferred("acme.example.test",selected_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=selected_clock.clone();Box::pin(async move{let view=read_initial_count_selection(c,current,clock.as_ref(),InitialCountSelection{warehouse_id:Some("warehouse".into()),product_id:Some("reject-product".into()),count_date:Some("2026-01-10".into())},&environment()).await?;Ok(serde_json::to_value(view).unwrap())})}).await.unwrap().unwrap();
  let raw=serde_json::json!({"expectedVersion":0,"contextKey":rejected_view["contextKey"],"input":{"warehouseId":"warehouse","countDate":"2026-01-10","reason":"Count for rejection","lines":[{"productId":"reject-product","countedQuantity":"0"}]}}).to_string();let input=normalize_initial_count_create(&raw).unwrap();let selection=p.selection.clone();let create_proof=proof.clone();let create_clock=clock.clone();authorizer.execute_with_selected_ingress_deferred("acme.example.test",create_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=create_clock.clone();let input=input.clone();Box::pin(async move{create_service_initial_count(c,current,clock.as_ref(),&mut Ids,"native-reject-create",&input,&environment()).await})}).await.unwrap().unwrap();
  for (key,action,version,status,reviewer) in [("native-reject-submit",CountAction::Submit,1,"submitted",false),("native-reject-review",CountAction::Reject,2,"rejected",true),("native-reject-cancel",CountAction::Cancel,3,"cancelled",false)] {
   if action==CountAction::Reject {
    // Hold the real selected Count read after its Commercial source fence.
    let ready=std::sync::Arc::new(tokio::sync::Notify::new());let release=std::sync::Arc::new(tokio::sync::Notify::new());let (send_pid,recv_pid)=tokio::sync::oneshot::channel();let send_pid=std::sync::Arc::new(std::sync::Mutex::new(Some(send_pid)));
    let selected_authorizer=authorizer.clone();let selected_proof=proof.clone();let selected=p.selection.clone();let selected_clock=clock.clone();let held_ready=ready.clone();let held_release=release.clone();let reader=tokio::spawn(async move{selected_authorizer.execute_with_selected_ingress_deferred("acme.example.test",selected_proof,move||Ok(selected),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=selected_clock.clone();let ready=held_ready.clone();let release=held_release.clone();let send=send_pid.clone();Box::pin(async move{let first=read_service_initial_count(c,current,clock.as_ref(),"count-native-reject-create",&environment()).await?;let pid:i32=sqlx::query_scalar("SELECT pg_backend_pid()").fetch_one(&mut *c).await?;send.lock().unwrap().take().unwrap().send(pid).unwrap();ready.notify_one();release.notified().await;let second=read_service_initial_count(c,current,clock.as_ref(),"count-native-reject-create",&environment()).await?;assert_eq!(first,second);Ok(first)})}).await});
    ready.notified().await;let reader_pid=recv_pid.await.unwrap();let (send_writer,recv_writer)=tokio::sync::oneshot::channel();let writer_pool=db.clone();let writer=tokio::spawn(async move{let mut c=writer_pool.acquire().await.unwrap();let pid:i32=sqlx::query_scalar("SELECT pg_backend_pid()").fetch_one(&mut *c).await.unwrap();send_writer.send(pid).unwrap();let mut tx=c.begin().await.unwrap();sqlx::query("UPDATE company_package_grants SET state='draining',version=version+1 WHERE company_id='company' AND package_id='service'").execute(&mut *tx).await.unwrap();tx.rollback().await.unwrap();});
    let writer_pid=recv_writer.await.unwrap();tokio::time::timeout(std::time::Duration::from_secs(5),async{loop{let blocked:bool=sqlx::query_scalar("SELECT $2=ANY(pg_blocking_pids($1))").bind(writer_pid).bind(reader_pid).fetch_one(db).await.unwrap();if blocked{break;}tokio::time::sleep(std::time::Duration::from_millis(10)).await;}}).await.expect("grant writer must wait for selected Count source fence");release.notify_one();let read=reader.await.unwrap().unwrap().unwrap();assert_eq!(read["status"],"submitted");writer.await.unwrap();
    let now=erpx_platform_shared_server::public::Clock::now(clock.as_ref()).get();let mut draining=db.begin().await.unwrap();
    let before:serde_json::Value=sqlx::query_scalar("SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence) FROM company_package_grants WHERE company_id='company' AND package_id='service'").fetch_one(&mut *draining).await.unwrap();
    sqlx::query("UPDATE company_package_grants SET state='draining',version=version+1 WHERE company_id='company' AND package_id='service'").execute(&mut *draining).await.unwrap();sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'count-drain','company',package_id,'fixture-a','synthetic-drain',$1,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$2 FROM company_package_grants WHERE company_id='company' AND package_id='service'" ).bind(before).bind(now).execute(&mut *draining).await.unwrap();
    // A real grant writer is still uncommitted. NOWAIT must exhaust the
    // scoped retries without producing any Count/Workflow effects.
    let image_sql="SELECT jsonb_build_object('count',(SELECT to_jsonb(c) FROM inventory_counts c WHERE c.id='count-native-reject-create'),'stock',(SELECT COALESCE(jsonb_agg(to_jsonb(s) ORDER BY s.warehouse_id,s.product_id),'[]'::jsonb) FROM commerce_stock s WHERE s.warehouse_id='warehouse' AND s.product_id='reject-product'),'notifications',(SELECT COALESCE(jsonb_agg(to_jsonb(n) ORDER BY n.id),'[]'::jsonb) FROM staff_notifications n WHERE n.record_type='stock_count' AND n.record_id='count-native-reject-create'))";
    let before_effects:serde_json::Value=sqlx::query_scalar(image_sql).fetch_one(db).await.unwrap();
    let attempts=std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));let counted=CountedSources{inner:sources(),attempts:attempts.clone()};
    let input=normalize_initial_count_action(r#"{"expectedVersion":1,"reason":"Record original decision"}"#).unwrap();let selection=p.selection.clone();let submit_proof=proof.clone();let submit_clock=clock.clone();
    let blocked=authorizer.execute_with_selected_ingress_deferred("acme.example.test",submit_proof,move||Ok(selection),(access(),counted),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=submit_clock.clone();let input=input.clone();Box::pin(async move{execute_service_count_action(c,current,clock.as_ref(),&mut Ids,ServiceCountActionCommand{key:"native-locked-submit",id:"count-native-reject-create",action:CountAction::Submit,input:&input,files_features:CountBindingFeatures{enabled:true,read_only:false,uploads_frozen:false}},&environment()).await})}).await;
    assert!(matches!(blocked,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(ref e)) if e.code=="PRE_SNAPSHOT_LOCK_CONTENDED" && e.sql_state()==Some("55P03")),"{blocked:?}");
    let absent:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id='native-locked-submit'),(SELECT count(*) FROM audit_events WHERE command_id='native-locked-submit'),(SELECT count(*) FROM outbox_events WHERE command_id='native-locked-submit')").fetch_one(db).await.unwrap();assert_eq!(absent,(0,0,0));
    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst),4,"all four owned transaction attempts must reach the source fence");
    let after_effects:serde_json::Value=sqlx::query_scalar(image_sql).fetch_one(db).await.unwrap();assert_eq!(after_effects,before_effects);
    draining.commit().await.unwrap();
    for (attempt,replay) in [("native-reject-submit",true),("native-draining-submit",false)] {let input=normalize_initial_count_action(r#"{"expectedVersion":1,"reason":"Record original decision"}"#).unwrap();let selection=p.selection.clone();let submit_proof=proof.clone();let submit_clock=clock.clone();let result=authorizer.execute_with_selected_ingress_deferred("acme.example.test",submit_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=submit_clock.clone();let input=input.clone();Box::pin(async move{execute_service_count_action(c,current,clock.as_ref(),&mut Ids,ServiceCountActionCommand{key:attempt,id:"count-native-reject-create",action:CountAction::Submit,input:&input,files_features:CountBindingFeatures{enabled:true,read_only:false,uploads_frozen:false}},&environment()).await})}).await;if replay{assert_eq!(result.unwrap().unwrap()["status"],"submitted");}else{assert!(matches!(result,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.kind==erpx_platform_shared_server::public::FailureKind::Forbidden));}}
   }
   let input=normalize_initial_count_action(&serde_json::json!({"expectedVersion":version,"reason":"Record original decision"}).to_string()).unwrap();let selection=if reviewer{p.review.reviewer_selection.clone()}else{p.selection.clone()};let action_proof=if reviewer{p.review.reviewer.clone()}else{proof.clone()};let action_clock=clock.clone();let result=authorizer.execute_with_selected_ingress_deferred("acme.example.test",action_proof,move||Ok(selection),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=action_clock.clone();let input=input.clone();Box::pin(async move{execute_service_count_action(c,current,clock.as_ref(),&mut Ids,ServiceCountActionCommand{key,id:"count-native-reject-create",action,input:&input,files_features:CountBindingFeatures{enabled:true,read_only:false,uploads_frozen:false}},&environment()).await})}).await.unwrap().unwrap();assert_eq!(result["status"],status,"{result}");}
  let cancelled:(String,i64,i64)=sqlx::query_as("SELECT status,version,(SELECT count(*) FROM commerce_stock WHERE warehouse_id='warehouse' AND product_id='reject-product') FROM inventory_counts WHERE id='count-native-reject-create'").fetch_one(db).await.unwrap();assert_eq!(cancelled,("cancelled".into(),4,0));
  // Native-seeded, distinct eligible staff exercise the real witnessed Flow
  // reader above the former 500-person composition ceiling.
  if tracking=="none" {
   sqlx::raw_sql("INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at) SELECT 'flow-large-person-'||n,'flow-large-user-'||n,'company','Flow reviewer '||n,'TH','active','fixture',0,0 FROM generate_series(1,501)n; INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) SELECT 'flow-large-engagement-'||n,'flow-large-person-'||n,'company','employee','salaried','active','2000-01-01','Reviewer','THB','fixture',0,0 FROM generate_series(1,501)n; INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) SELECT 'flow-large-assignment-'||n,'flow-large-user-'||n,'count_reviewer','[]','company',0,8000000000000000,1,'holding' FROM generate_series(1,501)n; INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at) VALUES('flow-unassigned-person','flow-unassigned','company','Unassigned','TH','active','fixture',0,0); INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES('flow-unassigned-engagement','flow-unassigned-person','company','employee','salaried','active','2000-01-01','Unassigned','THB','fixture',0,0)").execute(db).await.unwrap();
   // Two active engagements deliberately exercise the legacy Map overwrite
   // for the draft owner, and HAVING COUNT(*)=1 for a reviewer.
   sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('flow-dept-a','department','flow-dept-a','Flow team A','branch','company','branch','active'),('flow-dept-b','department','flow-dept-b','Flow team B','branch','company','branch','active'); INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at) VALUES('flow-maker-person','fixture-a','company','Former maker','TH','active','fixture',0,0) ON CONFLICT(user_id) DO NOTHING; INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) SELECT 'flow-maker-engagement-a',id,'company','branch','flow-dept-a','employee','salaried','active','2000-01-01','Maker','THB','fixture',0,0 FROM hr_people WHERE user_id='fixture-a' AND company_id='company'; INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) SELECT 'flow-maker-engagement-b',id,'company','branch','flow-dept-b','employee','salaried','active','2000-01-01','Maker','THB','fixture',0,0 FROM hr_people WHERE user_id='fixture-a' AND company_id='company'; UPDATE hr_engagements SET branch_id='branch',department_id='flow-dept-a' WHERE id='flow-large-engagement-1'; INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES('flow-large-engagement-1b','flow-large-person-1','company','branch','flow-dept-b','employee','salaried','active','2000-01-01','Reviewer','THB','fixture',0,0)").execute(db).await.unwrap();
   // Role pool ordering is finance_approver first, holding_owner second in
   // TS, even when the owner ID sorts before all finance IDs. Empty names are
   // intentionally preserved by the TS nullish fallback.
   sqlx::raw_sql("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','flow-owner-only','Owner only',false,1,'active'); INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','flow-owner-only',1,'[\"workflow.holding_owner\"]','[]','[\"holding\"]','fixture',0); INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at) VALUES('flow-owner-person','aa-owner-only','company','Owner only','TH','active','fixture',0,0); INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES('flow-owner-engagement','flow-owner-person','company','employee','salaried','active','2000-01-01','Owner','THB','fixture',0,0); INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('flow-owner-assignment','aa-owner-only','flow-owner-only','[]','company',0,8000000000000000,1,'holding'); INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('flow-dept-empty','department','flow-dept-empty','','branch','company','branch','active'),('flow-dept-space','department','flow-dept-space','   ','branch','company','branch','active'); UPDATE hr_engagements SET branch_id='branch',department_id='flow-dept-empty' WHERE id='flow-large-engagement-2'; UPDATE hr_engagements SET branch_id='branch',department_id='flow-dept-space' WHERE id='flow-large-engagement-3'").execute(db).await.unwrap();
   let selected=p.selection.clone();let read_clock=clock.clone();let result=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof.clone(),move||Ok(selected),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=read_clock.clone();Box::pin(async move{read_service_initial_count_flow(c,current,clock.as_ref(),"count-native-count-create",&environment()).await})}).await.unwrap().unwrap();
   let candidates=result["steps"][1]["candidates"].as_array().expect("actual native Flow candidates");
   let users:std::collections::BTreeSet<_>=candidates.iter().filter_map(|v|v["userId"].as_str()).collect();
   assert!(users.len()>=500,"actual Flow must retain all eligible reviewers: {}",users.len());
   assert!(!users.contains("flow-large-user-1"),"two engagement reviewer must fail legacy HAVING");
   for n in 2..=501 {assert!(users.contains(format!("flow-large-user-{n}").as_str()),"missing eligible reviewer {n}");}
   assert!(!users.contains("flow-unassigned"));
   // Resolve the actual pinned legacy Flow using the same native-seeded DB
   // and the real selected actor projection, not a fabricated authority.
   let now=erpx_platform_shared_server::public::Clock::now(clock.as_ref()).get();
   let mut grant_tx=db.begin().await.unwrap();
   sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company','supply',1,'active',0,$1,1,'Flow fixture','Flow evidence',$2) ON CONFLICT(company_id,package_id) DO NOTHING").bind(now+3_600_000).bind(now).execute(&mut *grant_tx).await.unwrap();
   sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'flow-large-supply',company_id,package_id,'fixture-a','flow-large',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 FROM company_package_grants WHERE company_id='company' AND package_id='supply'").bind(now).execute(&mut *grant_tx).await.unwrap();
   grant_tx.commit().await.unwrap();
   let selected=p.selection.clone();let actor=authorizer.execute_with_selected_ingress_deferred("acme.example.test",proof.clone(),move||Ok(selected),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|_,current,_|Box::pin(async move{let w=current.selection().workspace();let a=current.selection().assignment();let iam=erpx_identity_access_server::public::command_metadata::project_command_iam(current)?;Ok(serde_json::json!({"userId":current.user_id().as_str(),"name":"Synthetic maker","email":"a@example.test","assignmentId":a.id.as_str(),"role":a.role,"companyId":w.company_id.as_str(),"branchId":w.branch_id.as_ref().map(|v|v.as_str()),"departmentId":w.department_id.as_ref().map(|v|v.as_str()),"holdingId":current.holding_id().as_str(),"holdingSlug":"acme","holdingName":"Synthetic","scope":{"kind":"holding","holdingId":current.holding_id().as_str(),"holdingSlug":"acme","holdingName":"Synthetic","companyId":w.company_id.as_str()},"assignmentScope":"holding","inherited":false,"modules":["field_service","inventory"],"assignments":[],"workspaces":[],"authority":{"sessionId":current.session_id().as_str(),"revision":current.selection().revision(),"assignmentVersion":a.version},"iam":iam}))})).await.unwrap().unwrap();
   let db_name:String=sqlx::query_scalar("SELECT current_database()").fetch_one(db).await.unwrap();
   let input=serde_json::json!({"database":db_name,"actor":actor,"id":"count-native-count-create","key":"flow-read-only","body":{},"mode":"flow-read"});
   use std::io::Write;use std::process::{Command,Stdio};
   let mut child=Command::new(std::env::var("ERPX_BUN_BIN").expect("pinned Bun required")).current_dir(concat!(env!("CARGO_MANIFEST_DIR"),"/../..")).arg("scripts/testing/fixtures/service-count-legacy-update.ts").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();child.stdin.take().unwrap().write_all(input.to_string().as_bytes()).unwrap();let output=child.wait_with_output().unwrap();assert!(output.status.success(),"actual TS Flow: {}",String::from_utf8_lossy(&output.stderr));
   let legacy:serde_json::Value=serde_json::from_slice(&output.stdout).unwrap();
   let legacy_users:std::collections::BTreeSet<_>=legacy["steps"][1]["candidates"].as_array().unwrap().iter().filter_map(|v|v["userId"].as_str()).collect();assert_eq!(users,legacy_users,"native/actual TS reviewer candidates");
   let native_candidates=result["steps"][1]["candidates"].as_array().unwrap();
   let legacy_candidates=legacy["steps"][1]["candidates"].as_array().unwrap();
   let ids=|rows:&Vec<serde_json::Value>|rows.iter().map(|v|v["userId"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
   let native_order=ids(native_candidates);let legacy_order=ids(legacy_candidates);
   let mut parity_issues=Vec::new();
   if native_order!=legacy_order {parity_issues.push(format!("role order: native owner index {:?}, TS owner index {:?}",native_order.iter().position(|v|v=="aa-owner-only"),legacy_order.iter().position(|v|v=="aa-owner-only")));}
   for id in ["flow-large-user-2","flow-large-user-3"] {
    let actual=native_candidates.iter().find(|v|v["userId"]==id).unwrap();let expected=legacy_candidates.iter().find(|v|v["userId"]==id).unwrap();
    if actual!=expected {parity_issues.push(format!("team payload {id}: native {actual}, TS {expected}"));}
   }
   if native_candidates!=legacy_candidates && parity_issues.is_empty() {parity_issues.push("other reviewer candidate payload difference".into());}
   if result["steps"][0]["candidates"]!=legacy["steps"][0]["candidates"] {parity_issues.push(format!("draft Map: native {}, TS {}",result["steps"][0]["candidates"],legacy["steps"][0]["candidates"]));}
   if result["steps"][0]["primary"]!=legacy["steps"][0]["primary"] {parity_issues.push(format!("draft primary: native {}, TS {}",result["steps"][0]["primary"],legacy["steps"][0]["primary"]));}
   assert!(parity_issues.is_empty(),"actual TS Flow parity: {}",parity_issues.join("; "));
   // Exercise `known` through its draft owner, rather than only the reviewer
   // eligibility query: the owner remains active People but loses IAM.
   sqlx::raw_sql("INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at) VALUES('flow-maker-person','fixture-a','company','Former maker','TH','active','fixture',0,0) ON CONFLICT(user_id) DO NOTHING; INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) SELECT 'flow-maker-engagement',id,'company','employee','salaried','active','2000-01-01','Maker','THB','fixture',0,0 FROM hr_people WHERE user_id='fixture-a' AND company_id='company' ON CONFLICT(id) DO NOTHING").execute(db).await.unwrap();
   let grants:Vec<String>=sqlx::query_scalar("SELECT id FROM assignments WHERE company_id='company' AND user_id='fixture-a' AND revoked_at IS NULL").fetch_all(db).await.unwrap();
   assert!(!grants.is_empty());sqlx::query("UPDATE assignments SET revoked_at=1 WHERE id=ANY($1::text[])").bind(&grants).execute(db).await.unwrap();
   let selected=p.review.reviewer_selection.clone();let read_clock=clock.clone();let inactive_flow=authorizer.execute_with_selected_ingress_deferred("acme.example.test",p.review.reviewer.clone(),move||Ok(selected),(access(),sources()),|_|Ok::<_,BusinessError>(()),move|c,current,_|{let clock=read_clock.clone();Box::pin(async move{read_service_initial_count_flow(c,current,clock.as_ref(),"count-native-count-create",&environment()).await})}).await.unwrap().unwrap();
   let drafts=inactive_flow["steps"][0]["candidates"].as_array().unwrap();assert!(drafts.is_empty(),"unassigned creator must not appear in known draft candidates: {inactive_flow}");assert!(inactive_flow["steps"][0]["primary"].is_null());
   sqlx::query("UPDATE assignments SET revoked_at=NULL WHERE id=ANY($1::text[])").bind(&grants).execute(db).await.unwrap();
  }
  #[cfg(feature="field-service-http")]
  {sqlx::query("UPDATE assignments SET role='custom_field_parts' WHERE id='field-fixture-a'").execute(db).await.unwrap();let selection=p.selection.clone();let response=read_selected_service_initial_count(&authorizer,"acme.example.test",proof.clone(),move||Ok(selection),target(clock.clone()),ServiceInitialCountReadRoute::Selection{query:None}).await.unwrap();let data=serde_json::to_value(response.data).unwrap();assert_eq!(data["available"],false);assert_eq!(data["unavailableReason"],"stock-authority-required");let selection=p.selection.clone();let flow=read_selected_service_initial_count(&authorizer,"acme.example.test",proof.clone(),move||Ok(selection),target(clock.clone()),ServiceInitialCountReadRoute::Flow{id:"count-native-count-create".into(),query:None}).await;assert!(matches!(flow,Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e)) if e.code=="PERMISSION_REQUIRED"));}

 }).await;
    }
}
