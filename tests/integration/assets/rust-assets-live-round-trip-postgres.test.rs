#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_assets_product_ui::{AssetsPort, HttpAssetsPort, RetireRequest};
use erpx_assets_server::public::asset_http::{AssetHttpTarget, asset_router};
use erpx_client::{Context, Transport, TransportResponse};
use erpx_platform_composition::asset_http::{
    AssetHttpConfiguration, AssetHttpService, FinanceAssetCost,
};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;
use erpx_maintenance_server::public::preventive_plan::*;
use erpx_maintenance_server::public::work_commands::MaintenanceCommandInputJson;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, HoldingId, IdentifierSource,
    RecordId, TimestampMillis, UserId,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandField, CommandOutcome,
    PgCommandAuthority, WorkflowRequest,
};

fn hdrs(
    p: &review::Prepared,
    assignment_version: &str,
    key: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        (
            "cookie".to_owned(),
            format!("__Host-erpx-product={}", p.maker_token.expose()),
        ),
        ("x-erpx-context-company".to_owned(), "company".to_owned()),
        (
            "x-erpx-context-assignment".to_owned(),
            "finance-fixture-a".to_owned(),
        ),
        ("x-erpx-context-revision".to_owned(), "7".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            assignment_version.to_owned(),
        ),
    ];
    if let Some(key) = key {
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
    }
    headers
}

fn exchange(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> (u16, serde_json::Value) {
    let mut stream = TcpStream::connect(addr).expect("connect test server");
    stream
        .set_read_timeout(Some(Duration::from_secs(120)))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(120)))
        .expect("write timeout");
    let mut req = format!("{method} {path} HTTP/1.1\r\nhost: acme.example.test\r\n");
    for (name, value) in &headers {
        if !name.eq_ignore_ascii_case("host") {
            req.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    if let Some(body) = &body {
        req.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    req.push_str("connection: close\r\n\r\n");
    if let Some(body) = &body {
        req.push_str(body);
    }
    stream.write_all(req.as_bytes()).expect("write request");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).expect("read response");
    let text = String::from_utf8(raw).expect("response utf8");
    let (head, reply) = text.split_once("\r\n\r\n").expect("response head");
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|token| token.parse().ok())
        .expect("response status");
    let value: serde_json::Value =
        serde_json::from_str(reply).unwrap_or_else(|_| panic!("response json: {reply}"));
    (status, value)
}

async fn call(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> (u16, serde_json::Value) {
    let method = method.to_owned();
    let path = path.to_owned();
    tokio::task::spawn_blocking(move || exchange(addr, &method, &path, headers, body))
        .await
        .expect("http exchange task")
}

async fn serve(app: axum::Router) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test server");
    let addr = listener.local_addr().expect("test server addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

struct LoopbackTransport {
    addr: std::net::SocketAddr,
}

impl LoopbackTransport {
    fn blocking(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<TransportResponse, String> {
        let path = url
            .split_once("://")
            .and_then(|(_, rest)| rest.find('/').map(|index| &rest[index..]))
            .expect("assets loopback url path")
            .to_owned();
        let addr = self.addr;
        let method = method.to_owned();
        let headers = headers.to_owned();
        let body = body.map(str::to_owned);
        let handle = tokio::runtime::Handle::current();
        let joined = tokio::task::block_in_place(|| {
            handle.block_on(tokio::task::spawn_blocking(move || {
                exchange(addr, &method, &path, headers, body)
            }))
        });
        let (status, value) =
            joined.map_err(|_| "assets loopback transport failed".to_owned())?;
        Ok(TransportResponse {
            status,
            body: value.to_string(),
        })
    }
}

impl Transport for LoopbackTransport {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.blocking("GET", url, headers, None)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.blocking("POST", url, headers, Some(body))
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.blocking("PATCH", url, headers, Some(body))
    }
}

fn router(p: &review::Prepared) -> axum::Router {
    let service = AssetHttpService::new(
        Arc::new(review::account::fixture::account::policy()),
        p.authorizer.clone(),
        AssetHttpConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
        Arc::new(FinanceAssetCost::new(
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
            p.system.scenario.clock.clone(),
        )),
    );
    asset_router(vec![AssetHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(service),
    }])
    .unwrap()
}

async fn grant(p: &review::Prepared, revision: i64, permissions: &[&str], version: i64) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',$2,$1::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)",
    )
    .bind(serde_json::to_string(&permissions).unwrap())
    .bind(revision)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE iam_roles SET published_revision=$1 WHERE company_id='*' AND id='custom_finance_review'",
    )
    .bind(revision)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE assignments SET modules_json='[\"finance\",\"assets\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"finance\",\"assets\"]' WHERE id='finance-fixture-b'",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE active_work_contexts SET assignment_version=$1 WHERE assignment_id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
}

async fn seed(p: &review::Prepared, run: &str) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('branch','branch','branch','Branch','company','company','branch','active'),\
         ('department','department','department','Department','branch','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO company_money_settings(company_id,default_currency,updated_by,updated_at) \
         VALUES('company','THB','fixture-a',0) ON CONFLICT(company_id) DO UPDATE SET default_currency='THB';\
         INSERT INTO company_currency_scales(company_id,currency,scale,configured_by,configured_at) \
         VALUES('company','THB',2,'fixture-a',0) ON CONFLICT DO NOTHING;\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) \
         VALUES('person-maker','fixture-a','company','Live Maker','TH','active',1,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,version,created_by,created_at,updated_at) \
         VALUES('engagement-maker','person-maker','company','employee','salaried','active','2020-01-01','Asset custodian','THB',1,'fixture-a',0,0) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
    let journal = format!("journal-live-{run}");
    sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,created_at,updated_at) \
         VALUES($1,'company','chart','period',$2,'2026-01-01','THB','posted','fixture-a',0,0)",
    )
    .bind(&journal)
    .bind(format!("J-LIVE-{run}"))
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO finance_assets(id,company_id,asset_number,name,account_id,cost_minor,useful_life_months,in_service_date,status,currency,version,activation_journal_id,created_by,created_at,updated_at) \
         VALUES($1,'company',$2,'Live Finance Asset','cash',1000,12,'2026-01-01','in_service','THB',1,$3,'fixture-a',0,0)",
    )
    .bind(format!("finance-live-{run}"))
    .bind(format!("FA-LIVE-{run}"))
    .bind(&journal)
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn assets_live_register_place_round_trip_and_denied_role() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.write",
                "records.read",
                "records.write",
                "module.assets.read",
                "module.finance.read",
            ],
            4,
        )
        .await;
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        let create_key = format!("assets-live-create-{run}");
        let place_key = format!("assets-live-place-{run}");
        let code = format!("LIVE-{run}");
        let finance_id = format!("finance-live-{run}");
        seed(&p, &run).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();

        let mut ch = hdrs(&p, "4", Some(&create_key));
        ch.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            ch,
            Some(
                serde_json::json!({
                    "branchId": "branch",
                    "departmentId": "department",
                    "code": code,
                    "name": "Live Asset",
                    "category": "equipment",
                    "currency": "THB",
                    "costMinor": 1000,
                    "acquiredDate": "2026-01-15",
                    "financeAssetId": finance_id,
                    "financeAssetVersion": 1
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("asset id").to_owned();
        assert_eq!(id, format!("asset-{create_key}"), "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");
        let created_version = created["data"]["version"]
            .as_i64()
            .expect("created asset version");

        let mut ph = hdrs(&p, "4", Some(&place_key));
        ph.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, placed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            ph,
            Some(
                serde_json::json!({
                    "id": id,
                    "action": "place",
                    "expectedVersion": created_version,
                    "placement": "Live desk",
                    "custodianId": "fixture-a",
                    "reason": "Assign the live custodian"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{placed}");
        assert_eq!(placed["data"]["id"], id, "{placed}");
        assert_eq!(placed["data"]["version"], 2, "{placed}");
        let placed_version = placed["data"]["version"]
            .as_i64()
            .expect("placed asset version");
        assert_eq!(placed["data"]["status"], "in_service", "{placed}");

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["asset"]["id"], id, "{detail}");
        assert_eq!(detail["data"]["asset"]["code"], code.as_str(), "{detail}");
        assert_eq!(detail["data"]["asset"]["version"], 2, "{detail}");
        assert_eq!(
            detail["data"]["asset"]["lifecycle_status"], "in_service",
            "{detail}"
        );
        assert_eq!(
            detail["data"]["history"].as_array().unwrap().len(),
            2,
            "{detail}"
        );
        let placed_history = detail["data"]["history"].as_array().unwrap();
        let placed_versions: Vec<i64> = placed_history
            .iter()
            .map(|row| row["version"].as_i64().expect("history version"))
            .collect();
        let placed_actions: Vec<&str> = placed_history
            .iter()
            .map(|row| row["action"].as_str().expect("history action"))
            .collect();
        assert_eq!(placed_versions, vec![1, 2], "{detail}");
        assert_eq!(placed_actions, vec!["register", "place"], "{detail}");
        assert_eq!(placed_history[1]["placement"], "Live desk", "{detail}");
        assert_eq!(
            placed_history[1]["custodian_id"], "fixture-a",
            "{detail}"
        );
        assert_eq!(
            placed_history[1]["lifecycle_status"], "in_service",
            "{detail}"
        );

        let condition_key = format!("assets-live-condition-{run}");
        let mut coh = hdrs(&p, "4", Some(&condition_key));
        coh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, conditioned) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            coh,
            Some(
                serde_json::json!({
                    "id": id,
                    "action": "condition",
                    "expectedVersion": placed_version,
                    "condition": "degraded",
                    "reason": "Inspection found wear"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{conditioned}");
        assert_eq!(conditioned["data"]["id"], id, "{conditioned}");
        assert_eq!(conditioned["data"]["version"], 3, "{conditioned}");
        let conditioned_version = conditioned["data"]["version"]
            .as_i64()
            .expect("conditioned asset version");

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["asset"]["version"], 3, "{detail}");
        assert_eq!(
            detail["data"]["asset"]["condition"], "degraded",
            "{detail}"
        );
        assert_eq!(
            detail["data"]["asset"]["lifecycle_status"], "in_service",
            "{detail}"
        );
        assert_eq!(
            detail["data"]["asset"]["placement"], "Live desk",
            "{detail}"
        );
        let history = detail["data"]["history"].as_array().unwrap();
        assert_eq!(history.len(), 3, "{detail}");
        let versions: Vec<i64> = history
            .iter()
            .map(|row| row["version"].as_i64().expect("history version"))
            .collect();
        let actions: Vec<&str> = history
            .iter()
            .map(|row| row["action"].as_str().expect("history action"))
            .collect();
        assert_eq!(versions, vec![1, 2, 3], "{detail}");
        assert_eq!(actions, vec!["register", "place", "condition"], "{detail}");
        assert_eq!(history[0]["action"], "register", "{detail}");
        assert_eq!(history[1]["placement"], "Live desk", "{detail}");
        assert_eq!(history[2]["condition"], "degraded", "{detail}");
        assert_eq!(history[2]["reason"], "Inspection found wear", "{detail}");
        assert_eq!(history[2]["placement"], "Live desk", "{detail}");
        assert_eq!(history[2]["custodian_id"], "fixture-a", "{detail}");
        assert_eq!(
            history[2]["lifecycle_status"], "in_service",
            "{detail}"
        );

        let (status, list) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{list}");
        let items = list["data"]["items"].as_array().expect("asset items");
        assert!(
            items
                .iter()
                .any(|row| row["id"] == id && row["code"] == code.as_str()),
            "{list}"
        );

        let row: (
            String,
            String,
            i64,
            i64,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
        ) = sqlx::query_as(
            "SELECT code,name,cost_minor,version,lifecycle_status,placement,custodian_id,finance_asset_id \
             FROM operational_assets WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                code.clone(),
                "Live Asset".into(),
                1000,
                3,
                "in_service".into(),
                Some("Live desk".into()),
                Some("fixture-a".into()),
                Some(finance_id.clone()),
            )
        );
        let events: Vec<(String, i64)> = sqlx::query_as(
            "SELECT action,version FROM operational_asset_events WHERE asset_id=$1 ORDER BY version",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            events,
            vec![
                ("register".into(), 1),
                ("place".into(), 2),
                ("condition".into(), 3)
            ]
        );
        let snapshots: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM money_transaction_snapshots \
             WHERE source_type='operational_asset' AND source_id=$1 \
             AND amount_kind='acquisition_cost' AND amount_units=1000",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(snapshots, 1);
        let retained: (i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*) FROM command_receipts WHERE command_id IN ($1,$2,$3)),\
             (SELECT count(*) FROM audit_events WHERE command_id IN ($1,$2,$3)),\
             (SELECT count(*) FROM outbox_events WHERE command_id IN ($1,$2,$3))",
        )
        .bind(&create_key)
        .bind(&place_key)
        .bind(&condition_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (3, 3, 3));

        grant(
            &p,
            3,
            &[
                "finance.read",
                "records.read",
                "module.assets.read",
                "module.finance.read",
            ],
            5,
        )
        .await;

        let denied_create_key = format!("assets-live-denied-create-{run}");
        let denied_place_key = format!("assets-live-denied-place-{run}");
        let mut dh = hdrs(&p, "5", Some(&denied_create_key));
        dh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            dh,
            Some(
                serde_json::json!({
                    "branchId": "branch",
                    "departmentId": "department",
                    "code": format!("LIVE-DENIED-{run}"),
                    "name": "Denied Asset",
                    "category": "equipment",
                    "currency": "THB",
                    "costMinor": 1000,
                    "acquiredDate": "2026-01-15"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let mut dah = hdrs(&p, "5", Some(&denied_place_key));
        dah.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied_place) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            dah,
            Some(
                serde_json::json!({
                    "id": id,
                    "action": "place",
                    "expectedVersion": conditioned_version,
                    "placement": "Denied desk",
                    "custodianId": "fixture-a",
                    "reason": "Denied placement"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 403, "{denied_place}");

        let denied_condition_key = format!("assets-live-denied-condition-{run}");
        let mut dch = hdrs(&p, "5", Some(&denied_condition_key));
        dch.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied_condition) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            dch,
            Some(
                serde_json::json!({
                    "id": id,
                    "action": "condition",
                    "expectedVersion": conditioned_version,
                    "condition": "good",
                    "reason": "Denied condition"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 403, "{denied_condition}");

        let after: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*)::bigint FROM operational_assets WHERE company_id='company'),\
             (SELECT version::bigint FROM operational_assets WHERE id=$1),\
             (SELECT count(*)::bigint FROM operational_asset_events WHERE asset_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ($2,$3,$4)),\
             (SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='operational_asset' AND source_id=$1)",
        )
        .bind(&id)
        .bind(&denied_create_key)
        .bind(&denied_place_key)
        .bind(&denied_condition_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, 3, 3, 0, 1));

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={id}"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["asset"]["id"], id, "{detail}");
        assert_eq!(detail["data"]["asset"]["version"], 3, "{detail}");
        assert_eq!(
            detail["data"]["asset"]["condition"], "degraded",
            "{detail}"
        );
        let denied_history = detail["data"]["history"].as_array().unwrap();
        assert_eq!(denied_history.len(), 3, "{detail}");
        assert_eq!(denied_history[2]["action"], "condition", "{detail}");
        assert_eq!(denied_history[2]["version"], 3, "{detail}");

        grant(
            &p,
            4,
            &[
                "finance.read",
                "finance.write",
                "records.read",
                "records.write",
                "module.assets.read",
                "module.finance.read",
            ],
            6,
        )
        .await;
        sqlx::query(
            "INSERT INTO company_currency_scales(company_id,currency,scale,configured_by,configured_at) VALUES('company','EUR',2,'fixture-a',0) ON CONFLICT DO NOTHING",
        )
        .execute(pool)
        .await
        .unwrap();
        let blocked_code = format!("EUR-BLOCKED-{run}");
        let blocked_key = format!("assets-live-eur-blocked-{run}");
        let blocked_id = format!("asset-{blocked_key}");
        let mut blocked_headers = hdrs(&p, "6", Some(&blocked_key));
        blocked_headers.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, blocked) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            blocked_headers,
            Some(
                serde_json::json!({
                    "branchId": "branch",
                    "departmentId": "department",
                    "code": blocked_code,
                    "name": "EUR Blocked Asset",
                    "category": "equipment",
                    "currency": "EUR",
                    "costMinor": 1000,
                    "acquiredDate": "2026-01-15"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 422, "{blocked}");
        assert_eq!(
            blocked["error"]["code"], "MANUAL_RATE_REQUIRED",
            "{blocked}"
        );
        let blocked_counts: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*)::bigint FROM operational_assets WHERE id=$1),\
             (SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='operational_asset' AND source_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2),\
             (SELECT count(*)::bigint FROM company_fx_rates WHERE company_id='company' AND currency='EUR')",
        )
        .bind(&blocked_id)
        .bind(&blocked_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(blocked_counts, (0, 0, 0, 0));
        let eur_code = format!("EUR-CONFIRM-{run}");
        let rate_id = format!("eur-confirm-rate-{run}");
        sqlx::query(
            "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at) \
             VALUES($1,'company','EUR','2026-01-01',2,'fixture-a',1)",
        )
        .bind(&rate_id)
        .execute(pool)
        .await
        .unwrap();
        let eur_create_key = format!("assets-live-eur-create-{run}");
        let mut eur_headers = hdrs(&p, "6", Some(&eur_create_key));
        eur_headers.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, eur_created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            eur_headers,
            Some(
                serde_json::json!({
                    "branchId": "branch",
                    "departmentId": "department",
                    "code": eur_code,
                    "name": "EUR Confirmation Asset",
                    "category": "equipment",
                    "currency": "EUR",
                    "costMinor": 1000,
                    "acquiredDate": "2026-01-15"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{eur_created}");
        let eur_id = eur_created["data"]["id"]
            .as_str()
            .expect("eur asset id")
            .to_owned();
        assert_eq!(eur_id, format!("asset-{eur_create_key}"), "{eur_created}");
        assert_eq!(eur_created["data"]["version"], 1, "{eur_created}");
        let snapshot: (String, String, Option<String>) = sqlx::query_as(
            "SELECT amount_units::text,usd_units::text,fx_rate_id FROM money_transaction_snapshots \
             WHERE source_type='operational_asset' AND source_id=$1 AND amount_kind='acquisition_cost'",
        )
        .bind(&eur_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(snapshot, ("1000".into(), "500".into(), Some(rate_id)));
        let (status, eur_detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={eur_id}"),
            hdrs(&p, "6", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{eur_detail}");
        assert_eq!(eur_detail["data"]["asset"]["code"], eur_code.as_str(), "{eur_detail}");
        let thb_seed: (String, String, String, i64, bool) = sqlx::query_as(
            "SELECT currency,effective_date::text,confirmed_by,confirmed_at,currency_per_usd=2 FROM company_fx_rates \
             WHERE id='rate' AND company_id='company'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            thb_seed,
            ("THB".into(), "2026-01-01".into(), "fixture-a".into(), 1, true)
        );
        let thb_code = format!("THB-CONFIRM-{run}");
        let thb_create_key = format!("assets-live-thb-create-{run}");
        let mut thb_headers = hdrs(&p, "6", Some(&thb_create_key));
        thb_headers.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, thb_created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            thb_headers,
            Some(
                serde_json::json!({
                    "branchId": "branch",
                    "departmentId": "department",
                    "code": thb_code,
                    "name": "THB Confirmation Asset",
                    "category": "equipment",
                    "currency": "THB",
                    "costMinor": 1000,
                    "acquiredDate": "2026-01-15"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{thb_created}");
        let thb_id = thb_created["data"]["id"]
            .as_str()
            .expect("thb asset id")
            .to_owned();
        assert_eq!(thb_id, format!("asset-{thb_create_key}"), "{thb_created}");
        assert_eq!(thb_created["data"]["version"], 1, "{thb_created}");
        let thb_snapshot: (String, String, Option<String>, bool, String, i32, String) = sqlx::query_as(
            "SELECT amount_units::text,usd_units::text,fx_rate_id,used_latest_fallback,currency,currency_scale::int,transaction_date::text FROM money_transaction_snapshots \
             WHERE source_type='operational_asset' AND source_id=$1 AND amount_kind='acquisition_cost'",
        )
        .bind(&thb_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            thb_snapshot,
            (
                "1000".into(),
                "500".into(),
                Some("rate".into()),
                false,
                "THB".into(),
                2,
                "2026-01-15".into()
            )
        );
        let (status, thb_detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={thb_id}"),
            hdrs(&p, "6", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{thb_detail}");
        assert_eq!(thb_detail["data"]["asset"]["code"], thb_code.as_str(), "{thb_detail}");
    })
    .await;
}


fn item_ids(value: &serde_json::Value) -> Vec<String> {
    let mut ids: Vec<String> = value["data"]["items"]
        .as_array()
        .expect("asset items")
        .iter()
        .map(|row| row["id"].as_str().expect("asset id").to_owned())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

fn all_filter_ids() -> Vec<String> {
    vec![
        "flt-codekey".to_owned(),
        "flt-fill-1".to_owned(),
        "flt-fill-2".to_owned(),
        "flt-fill-3".to_owned(),
        "flt-fill-4".to_owned(),
        "flt-fill-5".to_owned(),
        "flt-maint".to_owned(),
        "flt-needle".to_owned(),
        "flt-retired".to_owned(),
    ]
}

#[tokio::test]
async fn assets_live_register_server_filters_scope_and_fail_closed() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.write",
                "records.read",
                "records.write",
                "module.assets.read",
                "module.finance.read",
            ],
            4,
        )
        .await;
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let addr = serve(router(&p)).await;
        sqlx::raw_sql(
            "INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,acquired_date,condition,lifecycle_status,placement,custodian_id,retirement_reason,created_by,created_at,updated_at) VALUES\
             ('flt-needle','company','branch','department','FLT-NEEDLE','Needle Pump','needlecat','THB',0,'2026-01-01','good','in_service','Needle shelf','fixture-a',NULL,'fixture-a',1,10),\
             ('flt-retired','company','branch','department','FLT-OLD','Old Valve','needlecat','THB',0,'2026-01-01','degraded','retired','Store room',NULL,'End of life','fixture-a',1,800),\
             ('flt-maint','company','branch',NULL,'FLT-MAINT','Motor Lift','machinery','THB',0,'2026-01-01','unsafe','maintenance','Bay 2','fixture-a',NULL,'fixture-a',1,700),\
             ('flt-codekey','company','branch',NULL,'FLT-CODEKEY','Plain Stool','furniture','THB',0,'2026-01-01','good','registered',NULL,NULL,NULL,'fixture-a',1,900),\
             ('flt-fill-1','company','branch',NULL,'FLT-FILL-1','Filler One','filler','THB',0,'2026-01-01','good','registered',NULL,NULL,NULL,'fixture-a',1,1010),\
             ('flt-fill-2','company','branch',NULL,'FLT-FILL-2','Filler Two','filler','THB',0,'2026-01-01','good','registered',NULL,NULL,NULL,'fixture-a',1,1020),\
             ('flt-fill-3','company','branch',NULL,'FLT-FILL-3','Filler Three','filler','THB',0,'2026-01-01','good','registered',NULL,NULL,NULL,'fixture-a',1,1030),\
             ('flt-fill-4','company','branch',NULL,'FLT-FILL-4','Filler Four','filler','THB',0,'2026-01-01','good','registered',NULL,NULL,NULL,'fixture-a',1,1040),\
             ('flt-fill-5','company','branch',NULL,'FLT-FILL-5','Filler Five','filler','THB',0,'2026-01-01','good','registered',NULL,NULL,NULL,'fixture-a',1,1050),\
             ('flt-foreign-needle','company-b','branch','department','FLT-FOREIGN','Needle Pump Foreign','needlecat','THB',0,'2026-01-01','good','in_service','Foreign shelf',NULL,NULL,'fixture-a',1,5000),\
             ('flt-foreign','company-b','branch',NULL,'FLT-FOREIGN2','Foreign Only','foreigncat','THB',0,'2026-01-01','good','registered',NULL,NULL,NULL,'fixture-a',1,4000)",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();

        let (status, list) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{list}");
        assert_eq!(item_ids(&list), all_filter_ids(), "{list}");
        let ordered: Vec<String> = list["data"]["items"]
            .as_array()
            .expect("asset items")
            .iter()
            .map(|row| row["id"].as_str().expect("asset id").to_owned())
            .collect();
        assert_eq!(
            ordered.first().map(String::as_str),
            Some("flt-fill-5"),
            "{list}"
        );
        assert_eq!(
            ordered.last().map(String::as_str),
            Some("flt-needle"),
            "{list}"
        );
        assert!(list["data"].get("nextCursor").is_none(), "{list}");
        assert!(list["data"].get("hasMore").is_none(), "{list}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?search=needle",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), vec!["flt-needle".to_owned()], "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?search=NEEDLE%20SHELF",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), Vec::<String>::new(), "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?search=live%20maker",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), Vec::<String>::new(), "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?search=NEEDLE%20PUMP",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), vec!["flt-needle".to_owned()], "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?search=codekey",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), vec!["flt-codekey".to_owned()], "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?search=retired",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), vec!["flt-retired".to_owned()], "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?search=needlecat",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), Vec::<String>::new(), "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?search=degraded",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), Vec::<String>::new(), "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?category=needlecat",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(
            item_ids(&value),
            vec!["flt-needle".to_owned(), "flt-retired".to_owned()],
            "{value}"
        );

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?status=in_service",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), vec!["flt-needle".to_owned()], "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?status=retired",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), vec!["flt-retired".to_owned()], "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?unit=department",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(
            item_ids(&value),
            vec!["flt-needle".to_owned(), "flt-retired".to_owned()],
            "{value}"
        );

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?unit=branch",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), all_filter_ids(), "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?search=pump&category=needlecat&status=in_service&unit=department",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), vec!["flt-needle".to_owned()], "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?category=foreigncat",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), Vec::<String>::new(), "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?category=needlecat&cursor=cur-1",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(
            item_ids(&value),
            vec!["flt-needle".to_owned(), "flt-retired".to_owned()],
            "{value}"
        );

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?id=flt-foreign-needle",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{value}");
        assert_eq!(value["error"]["code"], "ASSET_NOT_FOUND", "{value}");
        assert!(value.get("data").is_none(), "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?id=flt-foreign-needle&category=needlecat",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{value}");
        assert_eq!(value["error"]["code"], "ASSET_NOT_FOUND", "{value}");
        assert!(value.get("data").is_none(), "{value}");

        for param in ["search", "category", "status", "unit"] {
            let long = "a".repeat(201);
            let (status, value) = call(
                addr,
                "GET",
                &format!("/api/v1/holdings/acme/assets?{param}={long}"),
                hdrs(&p, "4", None),
                None,
            )
            .await;
            assert_eq!(status, 422, "{value}");
            assert_eq!(
                value["error"]["code"], "ASSET_REGISTER_FILTER_INVALID",
                "{value}"
            );
            assert!(value.get("data").is_none(), "{value}");
        }

        let long = "a".repeat(201);
        let (status, value) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?category=needlecat&search={long}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 422, "{value}");
        assert_eq!(
            value["error"]["code"], "ASSET_REGISTER_FILTER_INVALID",
            "{value}"
        );
        assert!(value.get("data").is_none(), "{value}");

        let exact = "x".repeat(200);
        let (status, value) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?search={exact}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), Vec::<String>::new(), "{value}");

        let denied_fixtures = deny_fixtures();
        grant(
            &p,
            3,
            &["finance.read", "module.assets.read", "module.finance.read"],
            5,
        )
        .await;
        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?category=needlecat",
            hdrs(&p, "5", None),
            None,
        )
        .await;
        deny_expect(&denied_fixtures, "no_records_read_assets", status, &value);
        assert!(value.get("data").is_none(), "{value}");

        grant(
            &p,
            4,
            &[
                "finance.read",
                "finance.write",
                "records.read",
                "records.write",
                "module.assets.read",
                "module.finance.read",
            ],
            6,
        )
        .await;
        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?search=needle",
            hdrs(&p, "6", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(item_ids(&value), vec!["flt-needle".to_owned()], "{value}");
    })
    .await;
}

#[tokio::test]
async fn assets_live_register_filtered_match_beyond_workspace_bound() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.write",
                "records.read",
                "records.write",
                "module.assets.read",
                "module.finance.read",
            ],
            4,
        )
        .await;
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let addr = serve(router(&p)).await;
        sqlx::raw_sql(
            "INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,acquired_date,condition,lifecycle_status,placement,custodian_id,retirement_reason,created_by,created_at,updated_at) \
             SELECT 'flt-bulk-'||g,'company','branch',NULL,'BULK-'||g,'Bulk Filler '||g,'bulkfiller','THB',0,'2026-01-01','good','registered',NULL,NULL,NULL,'fixture-a',10000+g,10000+g FROM generate_series(1,2005) g;\
             INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,acquired_date,condition,lifecycle_status,placement,custodian_id,retirement_reason,created_by,created_at,updated_at) VALUES\
             ('flt-beyond-bound','company','branch','department','FLT-BEYOND','Beyond Bound Needle','needlebound','THB',0,'2026-01-01','good','in_service','Deep shelf','fixture-a',NULL,'fixture-a',1,1)",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 503, "{value}");
        assert_eq!(value["error"]["code"], "ASSET_READ_LIMIT", "{value}");
        assert!(value.get("data").is_none(), "{value}");

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?category=needlebound",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(
            item_ids(&value),
            vec!["flt-beyond-bound".to_owned()],
            "{value}"
        );

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?search=beyond%20bound",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(
            item_ids(&value),
            vec!["flt-beyond-bound".to_owned()],
            "{value}"
        );

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?category=bulkfiller",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 503, "{value}");
        assert_eq!(value["error"]["code"], "ASSET_READ_LIMIT", "{value}");
        assert!(value.get("data").is_none(), "{value}");
    })
    .await;
}

#[tokio::test]
async fn assets_live_register_legacy_descendant_narrowing() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.write",
                "records.read",
                "records.write",
                "module.assets.read",
                "module.finance.read",
            ],
            4,
        )
        .await;
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let addr = serve(router(&p)).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES\
             ('branch-b','branch','branch-b','Branch B','company','company','branch-b','active'),\
             ('department-b','department','department-b','Department B','branch-b','company','branch-b','active'),\
             ('department-b-sub','department','department-b-sub','Department B Sub','department-b','company','department-b','active');\
             INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,acquired_date,condition,lifecycle_status,placement,custodian_id,retirement_reason,created_by,created_at,updated_at) VALUES\
             ('par-dept','company','branch','department','PAR-DEPT','Descendant Pump','parcat','THB',0,'2026-01-01','good','in_service','Descendant shelf','fixture-a',NULL,'fixture-a',1,10),\
             ('par-branch','company','branch',NULL,'PAR-BRANCH','Branch Pump','parcat','THB',0,'2026-01-01','good','in_service','Branch shelf','fixture-a',NULL,'fixture-a',1,20),\
             ('par-b-dept','company','branch-b','department-b','PAR-B-DEPT','Other Branch Pump','parcat','THB',0,'2026-01-01','good','in_service','Other branch shelf','fixture-a',NULL,'fixture-a',1,30),\
             ('par-b-sub','company','branch-b','department-b-sub','PAR-B-SUB','Sub Pump','parcat','THB',0,'2026-01-01','good','in_service','Sub shelf','fixture-a',NULL,'fixture-a',1,40),\
             ('par-corner','company','branch','department-b','PAR-CORNER','Corner Pump','parcat','THB',0,'2026-01-01','good','in_service','Corner shelf','fixture-a',NULL,'fixture-a',1,50)",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();

        for (query, expected) in [
            (
                "unit=branch",
                vec![
                    "par-branch".to_owned(),
                    "par-corner".to_owned(),
                    "par-dept".to_owned(),
                ],
            ),
            ("unit=department", vec!["par-dept".to_owned()]),
            (
                "unit=branch-b",
                vec![
                    "par-b-dept".to_owned(),
                    "par-b-sub".to_owned(),
                    "par-corner".to_owned(),
                ],
            ),
            (
                "unit=department-b",
                vec![
                    "par-b-dept".to_owned(),
                    "par-b-sub".to_owned(),
                    "par-corner".to_owned(),
                ],
            ),
            (
                "unit=department-b-sub",
                vec!["par-b-sub".to_owned()],
            ),
        ] {
            let (status, value) = call(
                addr,
                "GET",
                &format!("/api/v1/holdings/acme/assets?{query}"),
                hdrs(&p, "4", None),
                None,
            )
            .await;
            assert_eq!(status, 200, "{value}");
            assert_eq!(item_ids(&value), expected, "{value}");
        }
    })
    .await;
}

#[tokio::test]
async fn assets_live_register_excludes_outside_selected_scope() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.write",
                "records.read",
                "records.write",
                "module.assets.read",
                "module.finance.read",
            ],
            4,
        )
        .await;
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let addr = serve(router(&p)).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES\
             ('branch-b','branch','branch-b','Branch B','company','company','branch-b','active'),\
             ('department-b','department','department-b','Department B','branch-b','company','branch-b','active');\
             INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,acquired_date,condition,lifecycle_status,placement,custodian_id,retirement_reason,created_by,created_at,updated_at) VALUES\
             ('par-in','company','branch','department','PAR-IN','Inside Pump','parcat','THB',0,'2026-01-01','good','in_service','Inside shelf','fixture-a',NULL,'fixture-a',1,10),\
             ('par-other-branch','company','branch-b','department-b','PAR-OTHER','Outside Pump','parcat','THB',0,'2026-01-01','good','in_service','Outside shelf','fixture-a',NULL,'fixture-a',1,20),\
             ('par-foreign','company-b','branch-b','department-b','PAR-FOREIGN','Foreign Pump','parcat','THB',0,'2026-01-01','good','in_service','Foreign par shelf','fixture-a',NULL,'fixture-a',1,30)",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(
            item_ids(&value),
            vec!["par-in".to_owned(), "par-other-branch".to_owned()],
            "{value}"
        );

        for (query, expected) in [
            ("unit=branch", vec!["par-in".to_owned()]),
            ("unit=department", vec!["par-in".to_owned()]),
            ("unit=branch-b", vec!["par-other-branch".to_owned()]),
            (
                "unit=branch&category=parcat",
                vec!["par-in".to_owned()],
            ),
            ("search=pump&unit=branch", vec!["par-in".to_owned()]),
            ("unit=par-missing", vec![]),
        ] {
            let (status, value) = call(
                addr,
                "GET",
                &format!("/api/v1/holdings/acme/assets?{query}"),
                hdrs(&p, "4", None),
                None,
            )
            .await;
            assert_eq!(status, 200, "{value}");
            assert_eq!(item_ids(&value), expected, "{value}");
        }

        let (status, value) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/assets?id=par-foreign&unit=branch",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{value}");
        assert_eq!(value["error"]["code"], "ASSET_NOT_FOUND", "{value}");
        assert!(value.get("data").is_none(), "{value}");
    })
    .await;
}

#[tokio::test]
async fn assets_live_register_search_uses_legacy_fields_only() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.write",
                "records.read",
                "records.write",
                "module.assets.read",
                "module.finance.read",
            ],
            4,
        )
        .await;
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let addr = serve(router(&p)).await;
        sqlx::raw_sql(
            "INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,acquired_date,condition,lifecycle_status,placement,custodian_id,retirement_reason,created_by,created_at,updated_at) VALUES\
             ('par-one','company','branch','department','PAR-CODETOK','Plain Pump','cattokcat','THB',0,'2026-01-01','unsafe','maintenance','placetok-corner','fixture-a',NULL,'fixture-a',1,10)",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();

        for (query, expected) in [
            ("search=codetok", vec!["par-one".to_owned()]),
            ("search=plain%20pump", vec!["par-one".to_owned()]),
            ("search=maintenance", vec!["par-one".to_owned()]),
            ("search=cattokcat", vec![]),
            ("search=unsafe", vec![]),
            ("search=placetok", vec![]),
            ("search=live%20maker", vec![]),
        ] {
            let (status, value) = call(
                addr,
                "GET",
                &format!("/api/v1/holdings/acme/assets?{query}"),
                hdrs(&p, "4", None),
                None,
            )
            .await;
            assert_eq!(status, 200, "{value}");
            assert_eq!(item_ids(&value), expected, "{value}");
        }
    })
    .await;
}

const PLAN_NOW: i64 = 1_800_000_000_000;
const PLAN_EXPIRES: i64 = PLAN_NOW + 3_600_000;

struct PlanClock;
impl Clock for PlanClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(PLAN_NOW)
    }
}

struct PlanIds {
    prefix: String,
    count: u64,
}
impl IdentifierSource for PlanIds {
    fn next(&mut self) -> RecordId {
        self.count += 1;
        RecordId::new(format!("{}-{}", self.prefix, self.count)).unwrap()
    }
}

struct PlanAuthority {
    actor: CommandActor,
}
impl PgCommandAuthority for PlanAuthority {
    async fn lock_sources(
        &mut self,
        _: &mut sqlx::PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        Ok(())
    }
    async fn authorize(
        &mut self,
        _: &mut sqlx::PgConnection,
        _: &WorkflowRequest,
    ) -> Result<CommandActor, PgTransactionError<BusinessError>> {
        Ok(self.actor.clone())
    }
    async fn verify_command(
        &mut self,
        _: &mut sqlx::PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
        _: CommandDisposition,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        if actor != &self.actor {
            return Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Conflict,
                "PREVENTIVE_TEST_AUTHORITY_CHANGED",
                "The test authority changed.",
            )
            .into());
        }
        Ok(())
    }
}

fn plan_actor(user: &str, branch: &str) -> CommandActor {
    CommandActor {
        user_id: UserId::new(user).unwrap(),
        assignment_id: AssignmentId::new("assets-plan-assignment").unwrap(),
        role: "custom_maintenance".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: CommandField::Value(branch.into()),
        department_id: CommandField::Null,
        authority: CommandField::Omitted,
        iam: CommandField::Omitted,
        assignment_scope_kind: "branch".into(),
        assignment_scope_node_id: Some(branch.into()),
    }
}

fn plan_receipt(value: serde_json::Value) -> MaintenanceCommandInputJson {
    MaintenanceCommandInputJson::from_owned(value.to_string())
}

fn plan_definition(owner: &str, first_due_at: i64) -> PreventivePlanDefinition {
    PreventivePlanDefinition {
        asset_id: "plan-asset".into(),
        asset_version: 1,
        title: "Daily safety inspection".into(),
        priority: "normal".into(),
        owner_id: owner.into(),
        interval_days: 1,
        first_due_at,
        time_zone: "America/New_York".into(),
        lead_days: 0,
        expected_version: None,
        reason: "Recurring preventive safety inspection".into(),
    }
}

fn plan_command_parts(definition: &PreventivePlanDefinition) -> serde_json::Value {
    serde_json::json!({
        "assetId": definition.asset_id,
        "assetVersion": definition.asset_version,
        "title": definition.title,
        "priority": definition.priority,
        "ownerId": definition.owner_id,
        "intervalDays": definition.interval_days,
        "firstDueAt": definition.first_due_at,
        "timeZone": definition.time_zone,
        "leadDays": definition.lead_days,
        "reason": definition.reason,
    })
}

fn plan_action_command(
    key: &str,
    plan_id: &str,
    action: MaintenancePreventiveAction,
    expected: i64,
) -> PreventivePlanCommand {
    PreventivePlanCommand::action(
        CommandKey::new(key).unwrap(),
        RecordId::new(plan_id).unwrap(),
        MaintenancePreventiveActionInput {
            expected_version: expected,
            reason: "Reviewed current preventive definition and due work".into(),
            action,
        },
        plan_receipt(serde_json::json!({
            "action": action.action(),
            "expectedVersion": expected,
            "reason": "Reviewed current preventive definition and due work",
        })),
    )
}

async fn plan_run(
    holding: &DatabasePool,
    user: &str,
    branch: &str,
    can_review: bool,
    command: &PreventivePlanCommand,
) -> Result<CommandOutcome, PgTransactionError<BusinessError>> {
    let mut transaction = holding.raw().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *transaction)
        .await
        .unwrap();
    let access = PreventivePlanAccess {
        holding_id: HoldingId::new("h001").unwrap(),
        actor_id: user.into(),
        can_review,
        expires_at: PLAN_EXPIRES,
    };
    let mut authority = PlanAuthority {
        actor: plan_actor(user, branch),
    };
    let mut identifiers = PlanIds {
        prefix: format!("assets-plan-aux-{}", command.key().as_str()),
        count: 0,
    };
    let outcome = execute_preventive_plan_command(
        CompanyId::new("company").unwrap(),
        &mut transaction,
        &access,
        &mut authority,
        &PlanClock,
        &mut identifiers,
        command,
    )
    .await;
    match outcome {
        Ok(outcome) => {
            transaction.commit().await.unwrap();
            Ok(outcome)
        }
        Err(error) => {
            transaction.rollback().await.unwrap();
            Err(error)
        }
    }
}

fn plan_expect_error(
    result: Result<CommandOutcome, PgTransactionError<BusinessError>>,
) -> PgTransactionError<BusinessError> {
    match result {
        Ok(_) => panic!("expected a refused preventive command"),
        Err(error) => error,
    }
}

fn plan_business(error: &PgTransactionError<BusinessError>) -> &BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected business error, got {other:?}"),
    }
}

async fn seed_plan(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('company','company','acme','Acme',NULL,'company',NULL,'active'),\
               ('branch','branch','branch','Branch','company','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) \
         VALUES('*','custom_maintenance','Maintenance',false,1,'active') ON CONFLICT DO NOTHING;\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_maintenance',1,'[\"records.read\",\"records.write\",\"records.review\"]','[]','[\"branch\"]','fixture',0) ON CONFLICT DO NOTHING;\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind,scope_node_id) \
         VALUES('plan-requester-assignment','requester','custom_maintenance','[\"maintenance\"]','company',1799999000000,1800003600000,1,'branch','branch'),\
               ('plan-reviewer-assignment','reviewer','custom_maintenance','[\"maintenance\"]','company',1799999000000,1800003600000,1,'branch','branch'),\
               ('plan-owner-assignment','plan-owner','custom_maintenance','[\"maintenance\"]','company',1799999000000,1800003600000,1,'branch','branch');\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) \
         VALUES('plan-owner-person','plan-owner','company','Synthetic Owner','TH','fixture',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) \
         VALUES('plan-owner-engagement','plan-owner-person','company','employee','salaried','active','2026-01-01','Technician','THB','fixture',0,0);\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy) \
         VALUES('company','plan-owner','local:plan-owner','plan-owner-person','active','local');\
         INSERT INTO operational_assets(id,company_id,branch_id,code,name,category,currency,created_by,created_at,updated_at) \
         VALUES('plan-asset','company','branch','PLAN-SYNTHETIC','Synthetic asset','synthetic','THB','fixture',0,0)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn assets_live_preventive_plan_dst_generation_round_trip() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        panic!("ASSETS_PLAN_PG_REQUIRED: ERPX_TEST_ADMIN_URL absent; refusing silent skip");
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let holding = p.system.holdings[0].clone();
        seed_plan(&holding).await;
        let definition = plan_definition("plan-owner", 1_772_868_659_000);
        let created = PreventivePlanCommand::create(
            CommandKey::new("assets-plan-create").unwrap(),
            definition.clone(),
            plan_receipt(plan_command_parts(&definition)),
        )
        .unwrap();
        let plan_id = created.id().as_str().to_owned();
        assert_eq!(plan_id, "maintenance-plan-assets-plan-create");
        let outcome = plan_run(&holding, "requester", "branch", false, &created)
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(outcome.result.as_str()).unwrap(),
            serde_json::from_str::<serde_json::Value>(
                r#"{"id":"maintenance-plan-assets-plan-create","status":"draft","version":1}"#
            )
            .unwrap()
        );
        let activate = plan_action_command(
            "assets-plan-activate",
            &plan_id,
            MaintenancePreventiveAction::Activate,
            1,
        );
        let denied = plan_expect_error(
            plan_run(&holding, "requester", "branch", true, &activate).await,
        );
        assert_eq!(
            plan_business(&denied).code,
            "INDEPENDENT_PLAN_REVIEW_REQUIRED"
        );
        let activated = plan_run(&holding, "reviewer", "branch", true, &activate)
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(activated.result.as_str()).unwrap(),
            serde_json::from_str::<serde_json::Value>(
                r#"{"id":"maintenance-plan-assets-plan-create","status":"active","version":2}"#
            )
            .unwrap()
        );
        let generate = plan_action_command(
            "assets-plan-generate-one",
            &plan_id,
            MaintenancePreventiveAction::Generate,
            2,
        );
        let generated = plan_run(&holding, "plan-owner", "branch", false, &generate)
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(generated.result.as_str()).unwrap(),
            serde_json::from_str::<serde_json::Value>(
                r#"{"id":"maintenance-plan-assets-plan-create","nextDueAt":1772953200000,"nextDueLocal":"2026-03-08T02:30","status":"active","version":3,"workOrderId":"maintenance-assets-plan-generate-one:work"}"#
            )
            .unwrap()
        );
        let replayed = plan_run(&holding, "plan-owner", "branch", false, &generate)
            .await
            .unwrap();
        assert_eq!(replayed.result, generated.result);
        let (status, next_local, next_at, version): (String, String, i64, i64) = sqlx::query_as(
            "SELECT status,next_due_local,next_due_at,version FROM maintenance_preventive_plans WHERE id=$1",
        )
        .bind(&plan_id)
        .fetch_one(holding.raw())
        .await
        .unwrap();
        assert_eq!(
            (status.as_str(), next_local.as_str(), next_at, version),
            ("active", "2026-03-08T02:30", 1_772_953_200_000, 3)
        );
        let work_id = "maintenance-assets-plan-generate-one:work";
        let (found_work, due_local, due_at, plan_version, next_resolved, asset_version): (
            String,
            String,
            i64,
            i64,
            String,
            i64,
        ) = sqlx::query_as(
            "SELECT o.work_order_id,o.due_local,o.due_at,o.plan_version,o.definition_json->>'nextResolvedLocal',o.source_asset_version \
             FROM maintenance_preventive_occurrences o WHERE o.plan_id=$1",
        )
        .bind(&plan_id)
        .fetch_one(holding.raw())
        .await
        .unwrap();
        assert_eq!(found_work, work_id);
        assert_eq!(
            (
                due_local.as_str(),
                due_at,
                plan_version,
                next_resolved.as_str(),
                asset_version
            ),
            ("2026-03-07T02:30", 1_772_868_600_000, 2, "2026-03-08T03:00", 1)
        );
        let (title, work_status, scheduled_at, work_version, created_by): (
            String,
            String,
            i64,
            i64,
            String,
        ) = sqlx::query_as(
            "SELECT title,status,scheduled_at,version,created_by FROM maintenance_work_orders WHERE id=$1",
        )
        .bind(work_id)
        .fetch_one(holding.raw())
        .await
        .unwrap();
        assert_eq!(
            (
                title.as_str(),
                work_status.as_str(),
                scheduled_at,
                work_version,
                created_by.as_str()
            ),
            (
                "Daily safety inspection",
                "scheduled",
                1_772_868_600_000,
                1,
                "plan-owner"
            )
        );
        sqlx::query(
            "UPDATE maintenance_work_orders SET status='completed',completion_evidence='Synthetic completed inspection',resulting_condition='good' WHERE id=$1",
        )
        .bind(work_id)
        .execute(holding.raw())
        .await
        .unwrap();
        let second = plan_action_command(
            "assets-plan-generate-two",
            &plan_id,
            MaintenancePreventiveAction::Generate,
            3,
        );
        let second = plan_run(&holding, "plan-owner", "branch", false, &second)
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(second.result.as_str()).unwrap(),
            serde_json::from_str::<serde_json::Value>(
                r#"{"id":"maintenance-plan-assets-plan-create","nextDueAt":1773037800000,"nextDueLocal":"2026-03-09T02:30","status":"active","version":4,"workOrderId":"maintenance-assets-plan-generate-two:work"}"#
            )
            .unwrap()
        );
        let pause = plan_action_command(
            "assets-plan-pause",
            &plan_id,
            MaintenancePreventiveAction::Pause,
            4,
        );
        let paused = plan_run(&holding, "reviewer", "branch", true, &pause)
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(paused.result.as_str()).unwrap(),
            serde_json::from_str::<serde_json::Value>(
                r#"{"id":"maintenance-plan-assets-plan-create","status":"paused","version":5}"#
            )
            .unwrap()
        );
        let inactive = plan_action_command(
            "assets-plan-generate-paused",
            &plan_id,
            MaintenancePreventiveAction::Generate,
            5,
        );
        let inactive = plan_expect_error(
            plan_run(&holding, "plan-owner", "branch", false, &inactive).await,
        );
        assert_eq!(plan_business(&inactive).code, "MAINTENANCE_PLAN_INACTIVE");
        let cancel = plan_action_command(
            "assets-plan-cancel",
            &plan_id,
            MaintenancePreventiveAction::Cancel,
            5,
        );
        plan_run(&holding, "reviewer", "branch", true, &cancel)
            .await
            .unwrap();
        let (final_status, final_version, occurrences): (String, i64, i64) = sqlx::query_as(
            "SELECT p.status,p.version,(SELECT count(*) FROM maintenance_preventive_occurrences o WHERE o.plan_id=p.id) FROM maintenance_preventive_plans p WHERE p.id=$1",
        )
        .bind(&plan_id)
        .fetch_one(holding.raw())
        .await
        .unwrap();
        assert_eq!(
            (final_status.as_str(), final_version, occurrences),
            ("cancelled", 6, 2)
        );
        let history: Vec<String> = sqlx::query_scalar(
            "SELECT action FROM maintenance_preventive_events WHERE plan_id=$1 ORDER BY version",
        )
        .bind(&plan_id)
        .fetch_all(holding.raw())
        .await
        .unwrap();
        assert_eq!(
            history,
            vec!["create", "activate", "generate", "generate", "pause", "cancel"]
        );
    })
    .await;
}


#[allow(dead_code)]
#[path = "../../support/finance/maintenance-parts.rs"]
mod settlement_facts901;
struct M901Ids(u64);
impl erpx_platform_shared_server::public::IdentifierSource for M901Ids {
    fn next(&mut self) -> erpx_platform_shared_server::public::RecordId {
        self.0 += 1;
        erpx_platform_shared_server::public::RecordId::new(format!(
            "assetssettle901-event-{}",
            self.0
        ))
        .unwrap()
    }
}
fn m901_cmd(
    action: &str,
    version: i64,
    key: &str,
) -> erpx_maintenance_server::public::work_commands::MaintenanceWorkCommand {
    let mut value = serde_json::json!({"action":action,"expectedVersion":version,"reason":"Synthetic settlement evidence"});
    if action == "complete" {
        value["resultingCondition"] = "good".into();
        value["evidence"] = "Synthetic completed work evidence".into();
    }
    erpx_maintenance_server::public::work_wire::normalize_maintenance_change(
        &serde_json::to_vec(&value).unwrap(),
    )
    .unwrap()
    .into_command(
        erpx_platform_shared_server::public::CommandKey::new(key).unwrap(),
        erpx_platform_shared_server::public::RecordId::new("work").unwrap(),
    )
}
#[derive(Clone)]
struct M901ReadSources;
impl erpx_identity_access_server::public::effective_authority::HoldingWorkSourcePreparation
    for M901ReadSources
{
    fn prepare<'c>(
        &'c self,
        _: &'c mut sqlx::PgConnection,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<
        'c,
        (),
        erpx_platform_shared_server::public::BusinessError,
    > {
        Box::pin(async { Ok(()) })
    }
}
#[tokio::test]
async fn assets_live_maintenance_spare_issue_posted_settlement_and_downtime_evidence() {
    settlement_facts901::account::with_system(|system| async move {
        let p = settlement_facts901::setup_parts(system).await;
        sqlx::query("UPDATE maintenance_work_orders SET status='open' WHERE id='work'")
            .execute(p.pool().raw())
            .await
            .unwrap();
        let clock = p.reviewer.system.scenario.clock.clone();
        p.reviewer
            .authorizer
            .execute_with_sources(
                "acme.example.test",
                p.reviewer.maker.clone(),
                p.issuer_selection.clone(),
                settlement_facts901::issue_request(),
                erpx_platform_composition::maintenance_transitions::MaintenanceTransitionsSourcePreparation,
                move |c, current| {
                    let clock = clock.clone();
                    Box::pin(async move {
                        let result = erpx_platform_composition::maintenance_transitions::execute_maintenance_transition(c, current, &m901_cmd("start", 1, "assetssettle901-start"), erpx_commercial_server::public::purchases::PackageEnforcementMode::Enforced, clock.as_ref(), clock.as_ref(), &mut M901Ids(0)).await?;
                        assert!(!result.replayed);
                        Ok(())
                    })
                },
            )
            .await
            .unwrap();
        let started: Option<i64> = sqlx::query_scalar(
            "SELECT downtime_started_at FROM maintenance_work_orders WHERE id='work'",
        )
        .fetch_one(p.pool().raw())
        .await
        .unwrap();
        let started = started.expect("start records downtime");
        let journal = p.issue("assetssettle901-issue", 2).await;
        let stock: (i64, i64) = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM commerce_stock WHERE warehouse_id='warehouse' AND product_id='product'",
        )
        .fetch_one(p.pool().raw())
        .await
        .unwrap();
        assert_eq!(stock, (4000, 800));
        let journal_status: String =
            sqlx::query_scalar("SELECT status FROM finance_journals WHERE id=$1")
                .bind(&journal)
                .fetch_one(p.pool().raw())
                .await
                .unwrap();
        assert_eq!(journal_status, "draft");
        let clock = p.reviewer.system.scenario.clock.clone();
        let blocked = p
            .reviewer
            .authorizer
            .execute_with_sources(
                "acme.example.test",
                p.reviewer.maker.clone(),
                p.issuer_selection.clone(),
                settlement_facts901::issue_request(),
                erpx_platform_composition::maintenance_transitions::MaintenanceTransitionsSourcePreparation,
                move |c, current| {
                    let clock = clock.clone();
                    Box::pin(async move {
                        erpx_platform_composition::maintenance_transitions::execute_maintenance_transition(c, current, &m901_cmd("complete", 3, "assetssettle901-complete-draft"), erpx_commercial_server::public::purchases::PackageEnforcementMode::Enforced, clock.as_ref(), clock.as_ref(), &mut M901Ids(100)).await?;
                        Ok(())
                    })
                },
            )
            .await;
        assert!(blocked.is_err());
        let still: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM maintenance_work_orders WHERE id='work'",
        )
        .fetch_one(p.pool().raw())
        .await
        .unwrap();
        assert_eq!(still, ("in_progress".to_owned(), 3));
        p.post(&journal, "assetssettle901-post").await.unwrap();
        let journal_status: String =
            sqlx::query_scalar("SELECT status FROM finance_journals WHERE id=$1")
                .bind(&journal)
                .fetch_one(p.pool().raw())
                .await
                .unwrap();
        assert_eq!(journal_status, "posted");
        p.reviewer.system.scenario.clock.advance(60_000);
        let clock = p.reviewer.system.scenario.clock.clone();
        p.reviewer
            .authorizer
            .execute_with_sources(
                "acme.example.test",
                p.reviewer.maker.clone(),
                p.issuer_selection.clone(),
                settlement_facts901::issue_request(),
                erpx_platform_composition::maintenance_transitions::MaintenanceTransitionsSourcePreparation,
                move |c, current| {
                    let clock = clock.clone();
                    Box::pin(async move {
                        let result = erpx_platform_composition::maintenance_transitions::execute_maintenance_transition(c, current, &m901_cmd("complete", 3, "assetssettle901-complete"), erpx_commercial_server::public::purchases::PackageEnforcementMode::Enforced, clock.as_ref(), clock.as_ref(), &mut M901Ids(200)).await?;
                        assert!(!result.replayed);
                        Ok(())
                    })
                },
            )
            .await
            .unwrap();
        let work: (String, Option<i64>, Option<i64>, String) = sqlx::query_as(
            "SELECT status,downtime_started_at,downtime_ended_at,resulting_condition FROM maintenance_work_orders WHERE id='work'",
        )
        .fetch_one(p.pool().raw())
        .await
        .unwrap();
        assert_eq!(
            work,
            (
                "completed".to_owned(),
                Some(started),
                Some(started + 60_000),
                "good".to_owned()
            )
        );
        sqlx::raw_sql("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_parts_issuer',2,'[\"records.write\",\"records.read\",\"module.maintenance.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic',0);UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_parts_issuer'")
            .execute(p.pool().raw())
            .await
            .unwrap();
        let query = erpx_maintenance_server::public::read::MaintenanceDowntimeQuery {
            from: 0,
            to: started + 120_000,
            query: String::new(),
            limit: 50,
            cursor: None,
            record_id: Some("work".into()),
        };
        let clock = p.reviewer.system.scenario.clock.clone();
        let now = erpx_platform_shared_server::public::Clock::now(clock.as_ref());
        let rows = p
            .reviewer
            .authorizer
            .execute_with_sources(
                "acme.example.test",
                p.reviewer.maker.clone(),
                p.issuer_selection.clone(),
                erpx_identity_access_server::public::effective_authority::WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("maintenance".into()),
                    destination: "assets/maintenance".into(),
                    api: false,
                },
                M901ReadSources,
                move |c, current| {
                    let query = query.clone();
                    Box::pin(async move {
                        erpx_maintenance_server::public::read::read_maintenance_downtime_evidence(
                            c, current, &query, now,
                        )
                        .await
                    })
                },
            )
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id.as_str(), "work");
        assert_eq!(rows[0].status, "completed");
        assert_eq!(rows[0].asset_code, "SYNTHETIC");
        assert_eq!(rows[0].downtime_started_at, started.to_string());
        assert_eq!(rows[0].downtime_ended_at, (started + 60_000).to_string());
    })
    .await;
}

async fn maint874_snapshot(pool: &sqlx::PgPool, asset_id: &str) -> (i64, String, String, i64) {
    use sqlx::Row;
    let row = sqlx::query(
        "SELECT version,condition,lifecycle_status FROM operational_assets WHERE id=$1 AND company_id='company'",
    )
    .bind(asset_id)
    .fetch_one(pool)
    .await
    .unwrap_or_else(|_| panic!("maint874 snapshot row"));
    let events: i64 =
        sqlx::query_scalar("SELECT count(*) FROM operational_asset_events WHERE asset_id=$1")
            .bind(asset_id)
            .fetch_one(pool)
            .await
            .unwrap_or_else(|_| panic!("maint874 snapshot events"));
    (
        row.try_get("version")
            .unwrap_or_else(|_| panic!("maint874 version")),
        row.try_get("condition")
            .unwrap_or_else(|_| panic!("maint874 condition")),
        row.try_get("lifecycle_status")
            .unwrap_or_else(|_| panic!("maint874 lifecycle")),
        events,
    )
}

fn maint874_change(
    action: erpx_assets_server::public::maintenance::MaintenancePhysicalAction,
    expected_asset_version: i64,
    key: &str,
    at: i64,
) -> erpx_assets_server::public::maintenance::MaintenancePhysicalChange {
    erpx_assets_server::public::maintenance::MaintenancePhysicalChange {
        action,
        expected_asset_version,
        actor_id: erpx_platform_shared_server::public::UserId::new("fixture-a")
            .unwrap_or_else(|_| panic!("maint874 actor")),
        command_key: erpx_platform_shared_server::public::CommandKey::new(key)
            .unwrap_or_else(|_| panic!("maint874 key")),
        reason: "maint874 owner port leg".to_owned(),
        at,
    }
}

#[tokio::test]
async fn assets_live_maintenance_transitions_persist_without_partial_writes() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let pool = p.system.holdings[0].raw();
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        let asset_id = format!("maint874-{run}");
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('branch','branch','branch','Branch','company','company','branch','active'),('department','department','department','Department','branch','company','branch','active') ON CONFLICT DO NOTHING",
        )
        .execute(pool)
        .await
        .unwrap_or_else(|_| panic!("maint874 org nodes"));
        sqlx::query(
            "INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,condition,lifecycle_status,placement,custodian_id,version,created_by,created_at,updated_at) VALUES($1,'company','branch','department',$2,'Maint874 Asset','equipment','THB','good','in_service','Bay 1','fixture-a',1,'fixture-a',0,0)",
        )
        .bind(&asset_id)
        .bind(format!("M874-{run}"))
        .execute(pool)
        .await
        .unwrap_or_else(|_| panic!("maint874 asset seed"));
        let holding = erpx_platform_shared_server::public::HoldingId::new("h001")
            .unwrap_or_else(|_| panic!("maint874 holding"));
        let company = erpx_platform_shared_server::public::CompanyId::new("company")
            .unwrap_or_else(|_| panic!("maint874 company"));
        let asset = erpx_platform_shared_server::public::RecordId::new(&asset_id)
            .unwrap_or_else(|_| panic!("maint874 asset id"));
        let baseline = (1, "good".to_owned(), "in_service".to_owned(), 0);
        assert_eq!(maint874_snapshot(pool, &asset_id).await, baseline);
        use erpx_assets_server::public::maintenance::{
            MaintenanceAssetCondition, MaintenancePhysicalAction,
            lock_maintenance_asset_sources, read_current_maintenance_asset,
        };
        let mut tx = pool
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap_or_else(|_| panic!("maint874 tx a"));
        lock_maintenance_asset_sources(&mut tx)
            .await
            .unwrap_or_else(|_| panic!("maint874 lock a"));
        let source = read_current_maintenance_asset(&mut tx, &holding, &company, &asset)
            .await
            .unwrap_or_else(|_| panic!("maint874 read a"))
            .unwrap_or_else(|| panic!("maint874 source a"));
        let prepared = source
            .prepare_physical_change(
                &mut tx,
                maint874_change(MaintenancePhysicalAction::Start, 99, &format!("m874-bad-{run}"), 1700000000000),
            )
            .await
            .unwrap_or_else(|_| panic!("maint874 prepare a"));
        assert!(prepared.apply(&mut tx, &source).await.is_err());
        tx.rollback().await.unwrap_or_else(|_| panic!("maint874 rollback a"));
        assert_eq!(maint874_snapshot(pool, &asset_id).await, baseline);
        let mut tx = pool
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap_or_else(|_| panic!("maint874 tx b"));
        lock_maintenance_asset_sources(&mut tx)
            .await
            .unwrap_or_else(|_| panic!("maint874 lock b"));
        let source = read_current_maintenance_asset(&mut tx, &holding, &company, &asset)
            .await
            .unwrap_or_else(|_| panic!("maint874 read b"))
            .unwrap_or_else(|| panic!("maint874 source b"));
        let change = maint874_change(
            MaintenancePhysicalAction::Start,
            1,
            &format!("m874-start-{run}"),
            1700000001000,
        );
        let prepared = source
            .prepare_physical_change(&mut tx, change.clone())
            .await
            .unwrap_or_else(|_| panic!("maint874 prepare b"));
        let receipt = prepared
            .apply(&mut tx, &source)
            .await
            .unwrap_or_else(|_| panic!("maint874 apply b"));
        receipt
            .require_started_from(&mut tx, &source, &change)
            .await
            .unwrap_or_else(|_| panic!("maint874 started b"));
        tx.commit().await.unwrap_or_else(|_| panic!("maint874 commit b"));
        assert_eq!(
            maint874_snapshot(pool, &asset_id).await,
            (2, "good".to_owned(), "maintenance".to_owned(), 1)
        );
        let legs = [
            (
                MaintenancePhysicalAction::Complete {
                    condition: MaintenanceAssetCondition::Unsafe,
                },
                2_i64,
                3_i64,
                "unsafe",
                "maintenance",
                2_i64,
                1700000002000_i64,
            ),
            (
                MaintenancePhysicalAction::Complete {
                    condition: MaintenanceAssetCondition::Degraded,
                },
                3_i64,
                4_i64,
                "degraded",
                "in_service",
                3_i64,
                1700000003000_i64,
            ),
        ];
        for (action, expected, after, condition, lifecycle, events, at) in legs {
            let mut tx = pool
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap_or_else(|_| panic!("maint874 tx leg"));
            lock_maintenance_asset_sources(&mut tx)
                .await
                .unwrap_or_else(|_| panic!("maint874 lock leg"));
            let source = read_current_maintenance_asset(&mut tx, &holding, &company, &asset)
                .await
                .unwrap_or_else(|_| panic!("maint874 read leg"))
                .unwrap_or_else(|| panic!("maint874 source leg"));
            let change = maint874_change(action, expected, &format!("m874-leg-{expected}-{run}"), at);
            let prepared = source
                .prepare_physical_change(&mut tx, change.clone())
                .await
                .unwrap_or_else(|_| panic!("maint874 prepare leg"));
            let receipt = prepared
                .apply(&mut tx, &source)
                .await
                .unwrap_or_else(|_| panic!("maint874 apply leg"));
            receipt
                .require_applied_from(&mut tx, &source, &change)
                .await
                .unwrap_or_else(|_| panic!("maint874 applied leg"));
            tx.commit().await.unwrap_or_else(|_| panic!("maint874 commit leg"));
            assert_eq!(
                maint874_snapshot(pool, &asset_id).await,
                (after, condition.to_owned(), lifecycle.to_owned(), events)
            );
        }
        let mut tx = pool
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap_or_else(|_| panic!("maint874 tx e"));
        lock_maintenance_asset_sources(&mut tx)
            .await
            .unwrap_or_else(|_| panic!("maint874 lock e"));
        let source = read_current_maintenance_asset(&mut tx, &holding, &company, &asset)
            .await
            .unwrap_or_else(|_| panic!("maint874 read e"))
            .unwrap_or_else(|| panic!("maint874 source e"));
        let change = maint874_change(
            MaintenancePhysicalAction::Cancel {
                downtime_started_at: None,
            },
            4,
            &format!("m874-cancel-{run}"),
            1700000004000,
        );
        let prepared = source
            .prepare_physical_change(&mut tx, change.clone())
            .await
            .unwrap_or_else(|_| panic!("maint874 prepare e"));
        let receipt = prepared
            .apply(&mut tx, &source)
            .await
            .unwrap_or_else(|_| panic!("maint874 apply e"));
        receipt
            .require_applied_from(&mut tx, &source, &change)
            .await
            .unwrap_or_else(|_| panic!("maint874 applied e"));
        tx.commit().await.unwrap_or_else(|_| panic!("maint874 commit e"));
        assert_eq!(
            maint874_snapshot(pool, &asset_id).await,
            (4, "degraded".to_owned(), "in_service".to_owned(), 3)
        );
        let mut tx = pool
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap_or_else(|_| panic!("maint874 tx f"));
        lock_maintenance_asset_sources(&mut tx)
            .await
            .unwrap_or_else(|_| panic!("maint874 lock f"));
        let source = read_current_maintenance_asset(&mut tx, &holding, &company, &asset)
            .await
            .unwrap_or_else(|_| panic!("maint874 read f"))
            .unwrap_or_else(|| panic!("maint874 source f"));
        let prepared = source
            .prepare_physical_change(
                &mut tx,
                maint874_change(
                    MaintenancePhysicalAction::Complete {
                        condition: MaintenanceAssetCondition::Good,
                    },
                    4,
                    &format!("m874-stale-{run}"),
                    1700000005000,
                ),
            )
            .await
            .unwrap_or_else(|_| panic!("maint874 prepare f"));
        sqlx::query("UPDATE operational_assets SET version=version+1,updated_at=1700000006000 WHERE id=$1 AND company_id='company'")
            .bind(&asset_id)
            .execute(&mut *tx)
            .await
            .unwrap_or_else(|_| panic!("maint874 raw f"));
        assert!(prepared.apply(&mut tx, &source).await.is_err());
        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM operational_asset_events WHERE asset_id=$1",
        )
        .bind(&asset_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap_or_else(|_| panic!("maint874 events f"));
        assert_eq!(events, 3);
        tx.rollback().await.unwrap_or_else(|_| panic!("maint874 rollback f"));
        assert_eq!(
            maint874_snapshot(pool, &asset_id).await,
            (4, "degraded".to_owned(), "in_service".to_owned(), 3)
        );
    })
    .await;
}

async fn deny_grant(
    p: &review::Prepared,
    revision: i64,
    permissions: &[&str],
    modules_json: &str,
    version: i64,
) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',$2,$1::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)",
    )
    .bind(serde_json::to_string(&permissions).unwrap())
    .bind(revision)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE iam_roles SET published_revision=$1 WHERE company_id='*' AND id='custom_finance_review'",
    )
    .bind(revision)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE assignments SET modules_json=$1::jsonb,version=$2 WHERE id='finance-fixture-a'",
    )
    .bind(modules_json)
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE assignments SET modules_json=$1::jsonb WHERE id='finance-fixture-b'",
    )
    .bind(modules_json)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE active_work_contexts SET assignment_version=$1 WHERE assignment_id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
}

async fn deny_seed_purchase(p: &review::Prepared, run: &str) {
    let now = p.system.scenario.clock.now().get();
    deny_seed_purchase_from(p, run, now - 1000).await;
}

async fn deny_seed_purchase_from(p: &review::Prepared, run: &str, starts: i64) {
    let now = p.system.scenario.clock.now().get();
    let ends = now + 315576000000;
    let mut tx = p.system.holdings[0].raw().begin().await.unwrap();
    for package in ["assets", "assets-preventive"] {
        let before: Option<serde_json::Value> = sqlx::query_scalar(
            "SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence) FROM company_package_grants WHERE company_id='company' AND package_id=$1",
        )
        .bind(package)
        .fetch_optional(&mut *tx)
        .await
        .unwrap();
        let Some(before) = before else {
            sqlx::query(
                "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company',$1,1,'active',$2,$3,1,'Deny matrix purchase fixture','synthetic evidence',0)",
            )
            .bind(package)
            .bind(starts)
            .bind(ends)
            .execute(&mut *tx)
            .await
            .unwrap();
            let event = if package == "assets" {
                format!("deny-grant-{run}")
            } else {
                format!("deny-grant-{run}-{package}")
            };
            sqlx::query(
                "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT $1,company_id,package_id,'fixture-a','deny-matrix-fixture',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='company' AND package_id=$2 ON CONFLICT(id) DO NOTHING",
            )
            .bind(event)
            .bind(package)
            .execute(&mut *tx)
            .await
            .unwrap();
            continue;
        };
        let active = before["state"] == "active"
            && before["packageVersion"].as_i64() == Some(1)
            && before["startsAt"].as_i64() == Some(starts)
            && before["endsAt"].as_i64() == Some(ends)
            && before["reason"] == "Deny matrix purchase fixture"
            && before["evidence"] == "synthetic evidence";
        if active {
            continue;
        }
        let version = before["version"].as_i64().unwrap_or(1) + 1;
        sqlx::query(
            "UPDATE company_package_grants SET state='active',starts_at=$2,ends_at=$3,version=version+1,reason='Deny matrix purchase fixture',evidence='synthetic evidence',updated_at=0 WHERE company_id='company' AND package_id=$1",
        )
        .bind(package)
        .bind(starts)
        .bind(ends)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT $1,company_id,package_id,'fixture-a','deny-matrix-fixture',$2,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='company' AND package_id=$3",
        )
        .bind(format!("deny-grant-{run}-{package}-v{version}"))
        .bind(before)
        .bind(package)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

async fn deny_clear_purchase(p: &review::Prepared, run: &str) {
    deny_inactivate(p, run, "clear").await;
}

async fn deny_inactivate(p: &review::Prepared, run: &str, tag: &str) {
    let mut tx = p.system.holdings[0].raw().begin().await.unwrap();
    for package in ["assets", "assets-preventive"] {
        let before: Option<serde_json::Value> = sqlx::query_scalar(
            "SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence) FROM company_package_grants WHERE company_id='company' AND package_id=$1",
        )
        .bind(package)
        .fetch_optional(&mut *tx)
        .await
        .unwrap();
        let Some(before) = before else {
            continue;
        };
        let version = before["version"].as_i64().unwrap_or(1) + 1;
        sqlx::query(
            "UPDATE company_package_grants SET state='inactive',version=version+1,updated_at=0 WHERE company_id='company' AND package_id=$1",
        )
        .bind(package)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT $1,company_id,package_id,'fixture-a','deny-matrix-fixture',$2,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='company' AND package_id=$3",
        )
        .bind(format!("deny-{tag}-{run}-{package}-v{version}"))
        .bind(before)
        .bind(package)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

async fn deny_counts(
    pool: &sqlx::PgPool,
    purchase_key: &str,
) -> (i64, i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT \
         (SELECT count(*)::bigint FROM operational_assets WHERE company_id='company'),\
         (SELECT count(*)::bigint FROM maintenance_work_orders WHERE company_id='company'),\
         (SELECT count(*)::bigint FROM maintenance_preventive_plans WHERE company_id='company'),\
         (SELECT count(*)::bigint FROM finance_assets WHERE company_id='company'),\
         (SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1)",
    )
    .bind(purchase_key)
    .fetch_one(pool)
    .await
    .unwrap()
}

fn deny_assert_no_tokens(value: &serde_json::Value, tokens: &[&str]) {
    let body = value.to_string();
    for token in tokens {
        assert!(!body.contains(token), "token leaked: {token} in {body}");
    }
    assert!(value.get("data").is_none(), "{value}");
}

fn deny_fixtures() -> serde_json::Value {
    serde_json::from_str(include_str!("fixtures/live-denied.json"))
        .expect("live denied fixtures parse")
}

fn deny_expect(
    fixtures: &serde_json::Value,
    key: &str,
    status: u16,
    value: &serde_json::Value,
) {
    let entry = fixtures
        .get(key)
        .unwrap_or_else(|| panic!("live denied fixture missing: {key}"));
    let object = entry.as_object().expect("live denied fixture object");
    assert_eq!(object.len(), 2, "{key}");
    assert_eq!(
        u64::from(status),
        entry["status"]
            .as_u64()
            .expect("live denied fixture status"),
        "{key} {value}"
    );
    assert!(entry["body"].is_object(), "{key}");
    assert_eq!(*value, entry["body"], "{key} {value}");
}

fn deny_resolved_mode(
) -> Result<erpx_commercial_server::public::purchases::PackageEnforcementMode, BusinessError> {
    let mode = std::env::var_os("ERPX_ASSETS_PACKAGE_ENFORCEMENT");
    erpx_commercial_server::public::asset_package_mode::resolve_assets_package_mode(
        mode.as_deref().map(|value| value.to_str().unwrap_or("")),
        || {
            Ok(
                erpx_commercial_server::public::asset_package_mode::ResolvedPackageEnvironment::from_trusted_runtime(
                    std::env::var("ERPX_ENVIRONMENT").unwrap_or_default(),
                ),
            )
        },
    )
}

fn deny_assert_mode_resolution() {
    use erpx_commercial_server::public::asset_package_mode::{
        ResolvedPackageEnvironment, resolve_assets_package_mode,
    };
    use erpx_commercial_server::public::purchases::PackageEnforcementMode;
    let resolved = |value: &str| ResolvedPackageEnvironment::from_trusted_runtime(value);
    let failed = |error: BusinessError| panic!("ASSETS_DENIED_MATRIX_MODE_RESOLUTION: {}", error.code);
    assert_eq!(
        resolve_assets_package_mode(None, || {
            panic!("ASSETS_DENIED_MATRIX_MODE_ENVIRONMENT_UNEXPECTED")
        })
        .unwrap_or_else(failed),
        PackageEnforcementMode::Disabled
    );
    assert_eq!(
        resolve_assets_package_mode(Some("disabled"), || {
            panic!("ASSETS_DENIED_MATRIX_MODE_ENVIRONMENT_UNEXPECTED")
        })
        .unwrap_or_else(failed),
        PackageEnforcementMode::Disabled
    );
    assert_eq!(
        resolve_assets_package_mode(Some("shadow"), || Ok(resolved("local")))
            .unwrap_or_else(failed),
        PackageEnforcementMode::Shadow
    );
    assert_eq!(
        resolve_assets_package_mode(Some("enforced"), || Ok(resolved("local")))
            .unwrap_or_else(failed),
        PackageEnforcementMode::Enforced
    );
    match resolve_assets_package_mode(Some("enforced"), || Ok(resolved("production"))) {
        Ok(_) => panic!("ASSETS_DENIED_MATRIX_MODE_ENVIRONMENT_ACCEPTED"),
        Err(error) => assert_eq!(error.code, "PACKAGE_ENFORCEMENT_ENVIRONMENT"),
    }
    match resolve_assets_package_mode(Some("shadow"), || Ok(resolved("production"))) {
        Ok(_) => panic!("ASSETS_DENIED_MATRIX_MODE_SHADOW_ENVIRONMENT_ACCEPTED"),
        Err(error) => assert_eq!(error.code, "PACKAGE_ENFORCEMENT_ENVIRONMENT"),
    }
    match resolve_assets_package_mode(Some("bogus"), || Ok(resolved("local"))) {
        Ok(_) => panic!("ASSETS_DENIED_MATRIX_MODE_CONFIGURATION_ACCEPTED"),
        Err(error) => assert_eq!(error.code, "PACKAGE_ENFORCEMENT_CONFIGURATION"),
    }
}

async fn deny_inspect_history(
    p: &review::Prepared,
    mode: erpx_commercial_server::public::purchases::PackageEnforcementMode,
) -> (bool, &'static str, bool) {
    let catalogue = erpx_commercial_server::public::purchases::current_package_catalogue()
        .unwrap_or_else(|_| panic!("ASSETS_DENIED_MATRIX_CATALOGUE_UNAVAILABLE"));
    let pool = p.system.holdings[0].clone();
    let mut transaction = pool
        .raw()
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap_or_else(|_| panic!("ASSETS_DENIED_MATRIX_INSPECT_BEGIN_FAILED"));
    let mut reader = erpx_commercial_server::public::purchases::PgCompanyPurchaseReader::new(
        HoldingId::new("h001").unwrap(),
        CompanyId::new("company").unwrap(),
        &mut *transaction,
        &catalogue,
    );
    let now = p.system.scenario.clock.now();
    let inspection = reader
        .inspect(
            &erpx_commercial_server::public::purchases::PurchaseRequest {
                capabilities: vec!["assets.register".to_owned()],
                purpose: erpx_commercial_server::public::purchases::CapabilityPurpose::History,
                mode,
            },
            now,
        )
        .await
        .unwrap_or_else(|_| panic!("ASSETS_DENIED_MATRIX_INSPECT_FAILED"));
    let access = inspection
        .access
        .iter()
        .find(|access| access.capability == "assets.register")
        .unwrap_or_else(|| panic!("ASSETS_DENIED_MATRIX_INSPECT_CAPABILITY_ABSENT"));
    let result = (
        access.decision.allowed,
        access.decision.code.as_code(),
        access.allowed_by_mode,
    );
    transaction
        .commit()
        .await
        .unwrap_or_else(|_| panic!("ASSETS_DENIED_MATRIX_INSPECT_COMMIT_FAILED"));
    result
}

async fn deny_seed_history_right(p: &review::Prepared, run: &str) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO company_package_history_rights(company_id,package_id,package_version,source_event_id,source_image,source_grant_version,retained_at) \
         VALUES('company','assets',1,$1,'after',1,0) ON CONFLICT DO NOTHING",
    )
    .bind(format!("deny-grant-{run}"))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_package_history_rights(company_id,package_id,package_version,source_event_id,source_image,source_grant_version,retained_at) \
         VALUES('company','assets-preventive',1,$1,'after',1,0) ON CONFLICT DO NOTHING",
    )
    .bind(format!("deny-grant-{run}-assets-preventive"))
    .execute(pool)
    .await
    .unwrap();
}

async fn deny_clear_grant(p: &review::Prepared, run: &str) {
    deny_inactivate(p, run, "retain-clear").await;
}

fn deny_native_read_router(p: &review::Prepared) -> axum::Router {
    erpx_assets_server::public::native_asset_read::native_asset_read_router(vec![
        erpx_assets_server::public::native_asset_read::NativeAssetReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            actor: Arc::new(
                erpx_platform_composition::asset_http::NativeAssetReadActorSource::new(
                    Arc::new(review::account::fixture::account::policy()),
                    p.authorizer.clone(),
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("company").unwrap(),
                )
                .with_clock(p.system.scenario.clock.clone()),
            ),
            reader: erpx_assets_server::public::native_asset_read::asset_read_for_pool(
                p.system.holdings[0].clone(),
            ),
        },
    ])
    .unwrap()
}

fn deny_unauthenticated() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

fn deny_unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "ASSETS_FINANCIAL_READ_UNAVAILABLE",
        "The native Assets financial read is unavailable.",
    )
}

fn deny_header_str<'a>(
    headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
    name: &str,
) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn deny_optional_slug(
    headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
    name: &str,
) -> Result<Option<String>, BusinessError> {
    match deny_header_str(headers, name) {
        None => Ok(None),
        Some(value)
            if !value.is_empty()
                && value.len() <= 128
                && value.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'-' | b'_')
                }) =>
        {
            Ok(Some(value.to_owned()))
        }
        Some(_) => Err(deny_unavailable()),
    }
}

fn deny_read_workspace(
    company: &str,
    headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
) -> Result<
    erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest,
    BusinessError,
> {
    if deny_header_str(headers, "x-erpx-context-company").is_none()
        && deny_header_str(headers, "x-erpx-context-assignment").is_none()
        && deny_header_str(headers, "x-erpx-context-revision").is_none()
        && deny_header_str(headers, "x-erpx-context-assignment-version").is_none()
    {
        return Err(deny_unauthenticated());
    }
    let branch_slug = deny_optional_slug(headers, "x-erpx-workspace-branch")?;
    let department_slug = deny_optional_slug(headers, "x-erpx-workspace-department")?;
    let target =
        CompanyId::new(company.to_owned()).map_err(|_| deny_unauthenticated())?;
    erpx_identity_access_server::public::account_inbound_http::CapturedHoldingMutation::capture(
        headers,
        branch_slug,
        department_slug,
    )
    .resolve_read(target)
}

struct DenyFinancialSession {
    authorizer:
        Arc<erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer>,
    policy: Arc<erpx_identity_access_server::public::AccountPolicy>,
}

impl DenyFinancialSession {
    async fn mint(
        &self,
        company: &str,
        headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
        command: bool,
    ) -> Result<
        erpx_assets_server::public::financial_assets_authority::FinancialAssetsSessionActor,
        BusinessError,
    > {
        use erpx_assets_server::public::financial_assets_authority::FinancialAssetsSessionActor;
        use erpx_identity_access_server::public::effective_authority::{
            WorkAuthorizationRequest, WorkPermissionRequirement,
        };
        let host = deny_header_str(headers, "host")
            .ok_or_else(deny_unauthenticated)?
            .to_owned();
        let inbound = erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request(
            &self.policy,
            headers,
        )?;
        if !matches!(
            inbound.audience(),
            erpx_identity_access_server::public::RequestAudience::Holding { .. }
        ) {
            return Err(deny_unauthenticated());
        }
        let workspace = if command
            && deny_header_str(headers, "x-erpx-context-assignment").is_none()
            && deny_header_str(headers, "x-erpx-context-revision").is_none()
            && deny_header_str(headers, "x-erpx-context-assignment-version").is_none()
        {
            let header_company = deny_header_str(headers, "x-erpx-context-company")
                .ok_or_else(deny_unauthenticated)?;
            if header_company != company {
                return Err(deny_unauthenticated());
            }
            erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest {
                company_id: CompanyId::new(header_company.to_owned())
                    .map_err(|_| deny_unauthenticated())?,
                branch_slug: deny_optional_slug(headers, "x-erpx-workspace-branch")?,
                department_slug: deny_optional_slug(headers, "x-erpx-workspace-department")?,
                expected: None,
                mutation: false,
            }
        } else {
            let mut workspace = deny_read_workspace(company, headers)?;
            workspace.mutation = command;
            workspace
        };
        let target_company = company.to_owned();
        self.authorizer
            .execute(
                &host,
                inbound.into_proof(),
                workspace,
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "assets/financial-assets".to_owned(),
                    api: true,
                },
                move |_connection, current| {
                    let target_company = target_company.clone();
                    Box::pin(async move {
                        let iam = serde_json::to_value(
                            erpx_identity_access_server::public::command_metadata::project_queued_command_iam(
                                current,
                            )
                            .map_err(|_| deny_unavailable())?,
                        )
                        .map_err(|_| deny_unavailable())?;
                        let object = iam.as_object().ok_or_else(deny_unavailable)?;
                        let strings = |key: &str| -> Vec<String> {
                            object
                                .get(key)
                                .and_then(|value| value.as_array())
                                .map(|values| {
                                    values
                                        .iter()
                                        .filter_map(|value| value.as_str().map(str::to_owned))
                                        .collect()
                                })
                                .unwrap_or_default()
                        };
                        let selected = current.selection();
                        let resolved = selected.workspace();
                        if resolved.company_id.as_str() != target_company {
                            return Err(PgTransactionError::Business(deny_unauthenticated()));
                        }
                        Ok(FinancialAssetsSessionActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: resolved.company_id.as_str().to_owned(),
                            person_user_ids: strings("personUserIds"),
                            beta: current.beta(),
                            holding_scoped: true,
                            branch_id: resolved
                                .branch_id
                                .clone()
                                .map(|id| id.as_str().to_owned()),
                            department_id: resolved
                                .department_id
                                .clone()
                                .map(|id| id.as_str().to_owned()),
                            permissions: strings("permissions"),
                            modules: current.modules().to_vec(),
                        })
                    })
                },
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => deny_unauthenticated(),
            })
    }
}

impl erpx_assets_server::public::financial_assets_authority::FinancialAssetsSessionPort
    for DenyFinancialSession
{
    fn session_actor<'a>(
        &'a self,
        company: &'a str,
        headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
    ) -> erpx_assets_server::public::financial_assets_http::FinancialAssetsFuture<
        'a,
        erpx_assets_server::public::financial_assets_authority::FinancialAssetsSessionActor,
    > {
        Box::pin(async move { self.mint(company, headers, false).await })
    }
}

impl erpx_finance_server::public::asset_accounting::AssetAccountingAuthorityPort
    for DenyFinancialSession
{
    fn actor<'a>(
        &'a self,
        company: &'a str,
        headers: &'a erpx_platform_runtime_server::public::http_support::HeaderMap,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                Output = Result<
                    erpx_finance_server::public::asset_accounting::AssetAccountingActor,
                    BusinessError,
                >,
            > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            let session = self.mint(company, headers, true).await?;
            let mut actor =
                erpx_finance_server::public::asset_accounting::AssetAccountingActor::new(
                    session.user_id,
                    session.company_id,
                );
            actor.person_user_ids = session.person_user_ids;
            actor.permissions = session.permissions;
            Ok(actor)
        })
    }
}

struct DenyFinancialPurchase {
    holding: HoldingId,
    pool: DatabasePool,
    clock: Arc<review::TestClock>,
}

impl erpx_assets_server::public::financial_assets_authority::FinancialAssetsPurchasePort
    for DenyFinancialPurchase
{
    fn purchased_accesses<'a>(
        &'a self,
        company: &'a str,
    ) -> erpx_assets_server::public::financial_assets_http::FinancialAssetsFuture<
        'a,
        erpx_assets_server::public::financial_assets_authority::FinancialPurchasedAccess,
    > {
        Box::pin(async move {
            use erpx_assets_server::public::financial_assets_authority::{
                FinancialPurchasedAccess, PurchasedCapability,
            };
            const CAPABILITIES: [&str; 3] = [
                "assets.register",
                "finance.asset-recognition",
                "finance.asset-disposal",
            ];
            let catalogue = erpx_commercial_server::public::purchases::current_package_catalogue()
                .map_err(|_| deny_unavailable())?;
            let company_id =
                CompanyId::new(company.to_owned()).map_err(|_| deny_unavailable())?;
            let mut transaction = self
                .pool
                .raw()
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .map_err(|_| deny_unavailable())?;
            let mut reader =
                erpx_commercial_server::public::purchases::PgCompanyPurchaseReader::new(
                    self.holding.clone(),
                    company_id,
                    &mut *transaction,
                    &catalogue,
                );
            let now = self.clock.now();
            let wanted: Vec<String> = CAPABILITIES
                .iter()
                .map(|value| (*value).to_owned())
                .collect();
            let mut flags: std::collections::BTreeMap<(String, &'static str), bool> =
                std::collections::BTreeMap::new();
            for (purpose, axis) in [
                (
                    erpx_commercial_server::public::purchases::CapabilityPurpose::History,
                    "history",
                ),
                (
                    erpx_commercial_server::public::purchases::CapabilityPurpose::NewWork,
                    "new_work",
                ),
                (
                    erpx_commercial_server::public::purchases::CapabilityPurpose::SettleExisting,
                    "settle_existing",
                ),
            ] {
                let inspection = reader
                    .inspect(
                        &erpx_commercial_server::public::purchases::PurchaseRequest {
                            capabilities: wanted.clone(),
                            purpose,
                            mode: erpx_commercial_server::public::purchases::PackageEnforcementMode::Enforced,
                        },
                        now,
                    )
                    .await
                    .map_err(|_| deny_unavailable())?;
                for access in &inspection.access {
                    flags.insert((access.capability.clone(), axis), access.allowed_by_mode);
                }
            }
            let capability = |name: &str| -> Result<PurchasedCapability, BusinessError> {
                let get = |axis: &'static str| {
                    flags
                        .get(&(name.to_owned(), axis))
                        .copied()
                        .ok_or_else(deny_unavailable)
                };
                Ok(PurchasedCapability {
                    new_work: get("new_work")?,
                    settle_existing: get("settle_existing")?,
                    history: get("history")?,
                })
            };
            let purchased = FinancialPurchasedAccess {
                register: capability("assets.register")?,
                recognition: capability("finance.asset-recognition")?,
                disposal: capability("finance.asset-disposal")?,
            };
            transaction
                .commit()
                .await
                .map_err(|_| deny_unavailable())?;
            Ok(purchased)
        })
    }
}

fn deny_maint_hdrs(p: &review::Prepared, version: &str) -> Vec<(String, String)> {
    let mut headers = hdrs(p, version, None);
    headers.push((
        "x-erpx-maintenance-presentation".to_owned(),
        "owned".to_owned(),
    ));
    headers
}

fn deny_maintenance_router(p: &review::Prepared) -> axum::Router {
    let service = erpx_platform_composition::maintenance::MaintenanceService::new(
        p.authorizer.clone(),
        erpx_platform_composition::maintenance::MaintenanceConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let backend = erpx_platform_composition::maintenance::MaintenanceBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(
            erpx_platform_composition::field_service_reservation_read_http::FieldServiceReadScopeHeaders,
        ),
        Arc::new(service),
    );
    erpx_maintenance_server::public::http::maintenance_router(vec![
        erpx_maintenance_server::public::http::MaintenanceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(backend),
        },
    ])
    .unwrap()
}

fn deny_financial_router(p: &review::Prepared) -> axum::Router {
    let session = Arc::new(DenyFinancialSession {
        authorizer: p.authorizer.clone(),
        policy: Arc::new(review::account::fixture::account::policy()),
    });
    let authority: Arc<
        dyn erpx_assets_server::public::financial_assets_authority::FinancialAssetsAuthorityPort,
    > = Arc::new(
        erpx_assets_server::public::financial_assets_authority::PgFinancialAssetsAuthority::new(
            session,
            Arc::new(DenyFinancialPurchase {
                holding: HoldingId::new("h001").unwrap(),
                pool: p.system.holdings[0].clone(),
                clock: p.system.scenario.clock.clone(),
            }),
        ),
    );
    let backend = Arc::new(
        erpx_assets_server::public::financial_assets_authority::AuthorizingFinancialAssetsBackend::new(
            authority,
            p.system.holdings[0].clone(),
        ),
    );
    erpx_assets_server::public::financial_assets_http::financial_assets_router(vec![
        erpx_assets_server::public::financial_assets_http::FinancialAssetsTarget::new(
            "acme.example.test",
            "acme",
            "company",
            backend,
        ),
    ])
    .unwrap()
}

fn deny_financial_command_router(p: &review::Prepared) -> axum::Router {
    let session = Arc::new(DenyFinancialSession {
        authorizer: p.authorizer.clone(),
        policy: Arc::new(review::account::fixture::account::policy()),
    });
    let asset_ports = Arc::new(
        erpx_platform_composition::financial_asset_ports::FinancialAssetPorts::new(
            HoldingId::new("h001").unwrap(),
            p.system.scenario.clock.clone(),
            p.system.holdings[0].raw().clone(),
        ),
    );
    let backend: Arc<dyn erpx_assets_server::public::asset_accounting_http::AssetAccountingBackend> =
        Arc::new(
            erpx_finance_server::public::asset_accounting::FinanceAssetAccountingBackend::new(
                session,
                Arc::new(
                    erpx_finance_server::public::asset_accounting::PgAssetAccountingPorts::new(
                        p.system.holdings[0].raw().clone(),
                        erpx_finance_server::public::asset_accounting::PgAssetAccountingPortsOptions {
                            authorization: Some(asset_ports.clone()),
                            journal: Some(asset_ports.clone()),
                            money: Some(asset_ports.clone()),
                            policy: Some(asset_ports.clone()),
                            decision: Some(asset_ports.clone()),
                            fixed_now: None,
                        },
                    ),
                ),
                asset_ports,
            ),
        );
    erpx_assets_server::public::asset_accounting_http::asset_accounting_router(vec![
        erpx_assets_server::public::asset_accounting_http::AssetAccountingTarget::new(
            "acme.example.test",
            "acme",
            "company",
            "https://acme.example.test",
            backend,
        ),
    ])
    .unwrap()
}

#[tokio::test]
async fn assets_live_denied_matrix_no_records_read_assets_without_maintenance_and_purchase_required() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        panic!("ASSETS_DENIED_MATRIX_PG_REQUIRED: ERPX_TEST_ADMIN_URL absent; refusing silent skip");
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let pool = p.system.holdings[0].raw();
        let denied_fixtures = deny_fixtures();
        let mut denied_keys: Vec<String> = denied_fixtures
            .as_object()
            .expect("live denied fixtures object")
            .keys()
            .cloned()
            .collect();
        denied_keys.sort();
        assert_eq!(
            denied_keys,
            vec![
                "no_maintenance_maintenance".to_owned(),
                "no_records_read_assets".to_owned(),
                "no_records_read_maintenance".to_owned(),
                "no_records_read_native".to_owned(),
                "purchase_required_enforced_assets".to_owned(),
                "purchase_required_enforced_create".to_owned(),
                "purchase_required_enforced_maintenance".to_owned(),
                "purchase_required_enforced_native".to_owned(),
            ]
        );
        let full_perms: [&str; 7] = [
            "finance.read",
            "finance.write",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        let all_modules = "[\"finance\",\"assets\",\"maintenance\"]";
        deny_grant(&p, 2, &full_perms, all_modules, 4).await;
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        let finance_id = format!("finance-live-{run}");
        let finance_number = format!("FA-LIVE-{run}");
        let code = format!("DENY-{run}");
        let op_name = "Denied Matrix Asset";
        seed(&p, &run).await;
        deny_seed_purchase(&p, &run).await;
        let asset_addr = serve(router(&p)).await;
        let maint_addr = serve(deny_maintenance_router(&p)).await;
        let fin_addr = serve(deny_financial_router(&p)).await;
        let native_addr = serve(deny_native_read_router(&p)).await;
        let create_key = format!("deny-create-{run}");
        let mut ch = hdrs(&p, "4", Some(&create_key));
        ch.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, created) = call(
            asset_addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            ch,
            Some(
                serde_json::json!({
                    "branchId": "branch",
                    "departmentId": "department",
                    "code": code,
                    "name": op_name,
                    "category": "equipment",
                    "currency": "THB",
                    "costMinor": 1000,
                    "acquiredDate": "2026-01-15",
                    "financeAssetId": finance_id,
                    "financeAssetVersion": 1
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let op_id = created["data"]["id"].as_str().expect("asset id").to_owned();
        let work_id = format!("deny-work-{run}");
        let plan_id = format!("deny-plan-{run}");
        sqlx::query(
            "INSERT INTO maintenance_work_orders(id,company_id,branch_id,department_id,asset_id,title,priority,status,owner_id,created_by,created_at,updated_at,version) \
             VALUES($1,'company','branch','department',$2,'Denied Matrix Work','normal','open','fixture-a','fixture-a',0,0,1)",
        )
        .bind(&work_id)
        .bind(&op_id)
        .execute(pool)
        .await
        .unwrap();
        let due = p.system.scenario.clock.now().get() + 2592000000;
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO maintenance_preventive_plans(id,company_id,branch_id,department_id,asset_id,title,priority,owner_id,interval_days,time_zone,first_due_local,next_due_local,next_due_at,lead_days,created_by,edited_by,created_at,updated_at) \
             VALUES($1,'company','branch',NULL,$2,'Denied Matrix Plan','normal','fixture-a',30,'Asia/Bangkok','2026-11-10T09:00','2026-11-10T09:00',$3,7,'fixture-a','fixture-a',0,0)",
        )
        .bind(&plan_id)
        .bind(&op_id)
        .bind(due)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO maintenance_preventive_events(id,plan_id,version,action,actor_id,reason,snapshot_json,created_at) \
             SELECT $1,id,version,'create','fixture-a','Deny matrix fixture',to_jsonb(p),0 \
             FROM maintenance_preventive_plans p WHERE id=$2",
        )
        .bind(format!("deny-plan-event-{run}"))
        .bind(&plan_id)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let purchase_key = format!("deny-purchase-create-{run}");
        let baseline = deny_counts(pool, &purchase_key).await;

        let (status, value) = call(
            asset_addr,
            "GET",
            "/api/v1/holdings/acme/assets",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(code.as_str()), "{value}");
        let (status, value) = call(
            asset_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={op_id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["asset"]["code"], code.as_str(), "{value}");
        let (status, value) = call(
            maint_addr,
            "GET",
            "/api/v1/holdings/acme/maintenance",
            deny_maint_hdrs(&p, "4"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(work_id.as_str()), "{value}");
        let (status, value) = call(
            maint_addr,
            "GET",
            &format!("/api/v1/holdings/acme/maintenance?id={work_id}"),
            deny_maint_hdrs(&p, "4"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(work_id.as_str()), "{value}");
        let (status, value) = call(
            maint_addr,
            "GET",
            "/api/v1/holdings/acme/maintenance/plans",
            deny_maint_hdrs(&p, "4"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(plan_id.as_str()), "{value}");
        let (status, value) = call(
            maint_addr,
            "GET",
            &format!("/api/v1/holdings/acme/maintenance/plans?id={plan_id}"),
            deny_maint_hdrs(&p, "4"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(plan_id.as_str()), "{value}");
        let (status, value) = call(
            fin_addr,
            "GET",
            "/api/v1/holdings/acme/assets/financial-assets",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["workspace"]["available"], true, "{value}");
        assert!(value.to_string().contains(finance_id.as_str()), "{value}");
        let (status, value) = call(
            fin_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets/financial-assets/{finance_id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["workspace"]["available"], true, "{value}");
        assert!(value.to_string().contains(finance_number.as_str()), "{value}");
        let (status, value) = call(
            fin_addr,
            "GET",
            "/api/v1/holdings/acme/assets/financial-assets/prerequisites",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["available"], true, "{value}");
        let (status, value) = call(
            native_addr,
            "GET",
            "/api/v1/holdings/acme/assets/native-read",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(code.as_str()), "{value}");
        assert!(value.to_string().contains(op_id.as_str()), "{value}");
        let (status, value) = call(
            native_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets/native-read?id={op_id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(code.as_str()), "{value}");
        assert!(value.to_string().contains(op_id.as_str()), "{value}");

        let all_tokens: [&str; 10] = [
            op_id.as_str(),
            code.as_str(),
            op_name,
            work_id.as_str(),
            "Denied Matrix Work",
            plan_id.as_str(),
            "Denied Matrix Plan",
            finance_id.as_str(),
            finance_number.as_str(),
            "Live Finance Asset",
        ];
        let op_tokens: [&str; 3] = [op_id.as_str(), code.as_str(), op_name];

        let no_records_read: [&str; 6] = [
            "finance.read",
            "finance.write",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 3, &no_records_read, all_modules, 5).await;
        let (status, value) = call(
            asset_addr,
            "GET",
            "/api/v1/holdings/acme/assets",
            hdrs(&p, "5", None),
            None,
        )
        .await;
        deny_expect(&denied_fixtures, "no_records_read_assets", status, &value);
        deny_assert_no_tokens(&value, &all_tokens);
        let (status, value) = call(
            asset_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={op_id}"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        deny_expect(&denied_fixtures, "no_records_read_assets", status, &value);
        deny_assert_no_tokens(&value, &all_tokens);
        let (status, value) = call(
            maint_addr,
            "GET",
            "/api/v1/holdings/acme/maintenance",
            deny_maint_hdrs(&p, "5"),
            None,
        )
        .await;
        deny_expect(
            &denied_fixtures,
            "no_records_read_maintenance",
            status,
            &value,
        );
        deny_assert_no_tokens(&value, &all_tokens);
        let (status, value) = call(
            maint_addr,
            "GET",
            &format!("/api/v1/holdings/acme/maintenance?id={work_id}"),
            deny_maint_hdrs(&p, "5"),
            None,
        )
        .await;
        deny_expect(
            &denied_fixtures,
            "no_records_read_maintenance",
            status,
            &value,
        );
        deny_assert_no_tokens(&value, &all_tokens);
        let (status, value) = call(
            maint_addr,
            "GET",
            "/api/v1/holdings/acme/maintenance/plans",
            deny_maint_hdrs(&p, "5"),
            None,
        )
        .await;
        deny_expect(
            &denied_fixtures,
            "no_records_read_maintenance",
            status,
            &value,
        );
        deny_assert_no_tokens(&value, &all_tokens);
        let (status, value) = call(
            maint_addr,
            "GET",
            &format!("/api/v1/holdings/acme/maintenance/plans?id={plan_id}"),
            deny_maint_hdrs(&p, "5"),
            None,
        )
        .await;
        deny_expect(
            &denied_fixtures,
            "no_records_read_maintenance",
            status,
            &value,
        );
        deny_assert_no_tokens(&value, &all_tokens);
        let (status, value) = call(
            fin_addr,
            "GET",
            "/api/v1/holdings/acme/assets/financial-assets",
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(
            value["data"]["workspace"]["canReadPhysicalRegister"], false,
            "{value}"
        );
        for token in op_tokens {
            assert!(!value.to_string().contains(token), "{value}");
        }
        let (status, value) = call(
            fin_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets/financial-assets/{finance_id}"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(
            value["data"]["workspace"]["canReadPhysicalRegister"], false,
            "{value}"
        );
        for token in op_tokens {
            assert!(!value.to_string().contains(token), "{value}");
        }
        let (status, value) = call(
            native_addr,
            "GET",
            "/api/v1/holdings/acme/assets/native-read",
            hdrs(&p, "5", None),
            None,
        )
        .await;
        deny_expect(&denied_fixtures, "no_records_read_native", status, &value);
        deny_assert_no_tokens(&value, &all_tokens);
        let (status, value) = call(
            native_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets/native-read?id={op_id}"),
            hdrs(&p, "5", None),
            None,
        )
        .await;
        deny_expect(&denied_fixtures, "no_records_read_native", status, &value);
        deny_assert_no_tokens(&value, &all_tokens);
        assert_eq!(deny_counts(pool, &purchase_key).await, baseline);

        deny_grant(&p, 4, &full_perms, all_modules, 6).await;
        let (status, value) = call(
            asset_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={op_id}"),
            hdrs(&p, "6", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["asset"]["code"], code.as_str(), "{value}");
        let (status, value) = call(
            maint_addr,
            "GET",
            "/api/v1/holdings/acme/maintenance",
            deny_maint_hdrs(&p, "6"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(work_id.as_str()), "{value}");

        let no_maintenance_perms: [&str; 6] = [
            "finance.read",
            "finance.write",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
        ];
        deny_grant(&p, 5, &no_maintenance_perms, "[\"finance\",\"assets\"]", 7).await;
        let (status, value) = call(
            asset_addr,
            "GET",
            "/api/v1/holdings/acme/assets",
            hdrs(&p, "7", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(code.as_str()), "{value}");
        let (status, value) = call(
            asset_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={op_id}"),
            hdrs(&p, "7", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["asset"]["code"], code.as_str(), "{value}");
        let (status, value) = call(
            maint_addr,
            "GET",
            "/api/v1/holdings/acme/maintenance",
            deny_maint_hdrs(&p, "7"),
            None,
        )
        .await;
        deny_expect(
            &denied_fixtures,
            "no_maintenance_maintenance",
            status,
            &value,
        );
        deny_assert_no_tokens(&value, &all_tokens);
        let (status, value) = call(
            maint_addr,
            "GET",
            &format!("/api/v1/holdings/acme/maintenance?id={work_id}"),
            deny_maint_hdrs(&p, "7"),
            None,
        )
        .await;
        deny_expect(
            &denied_fixtures,
            "no_maintenance_maintenance",
            status,
            &value,
        );
        deny_assert_no_tokens(&value, &all_tokens);
        let (status, value) = call(
            maint_addr,
            "GET",
            "/api/v1/holdings/acme/maintenance/plans",
            deny_maint_hdrs(&p, "7"),
            None,
        )
        .await;
        deny_expect(
            &denied_fixtures,
            "no_maintenance_maintenance",
            status,
            &value,
        );
        deny_assert_no_tokens(&value, &all_tokens);
        let (status, value) = call(
            maint_addr,
            "GET",
            &format!("/api/v1/holdings/acme/maintenance/plans?id={plan_id}"),
            deny_maint_hdrs(&p, "7"),
            None,
        )
        .await;
        deny_expect(
            &denied_fixtures,
            "no_maintenance_maintenance",
            status,
            &value,
        );
        deny_assert_no_tokens(&value, &all_tokens);
        let (status, value) = call(
            fin_addr,
            "GET",
            "/api/v1/holdings/acme/assets/financial-assets",
            hdrs(&p, "7", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["workspace"]["available"], true, "{value}");
        assert!(value.to_string().contains(finance_id.as_str()), "{value}");
        let (status, value) = call(
            native_addr,
            "GET",
            "/api/v1/holdings/acme/assets/native-read",
            hdrs(&p, "7", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(code.as_str()), "{value}");
        let (status, value) = call(
            native_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets/native-read?id={op_id}"),
            hdrs(&p, "7", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(code.as_str()), "{value}");
        assert_eq!(deny_counts(pool, &purchase_key).await, baseline);

        deny_grant(&p, 6, &full_perms, all_modules, 8).await;
        let (status, value) = call(
            maint_addr,
            "GET",
            &format!("/api/v1/holdings/acme/maintenance?id={work_id}"),
            deny_maint_hdrs(&p, "8"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(work_id.as_str()), "{value}");
        let (status, value) = call(
            asset_addr,
            "GET",
            "/api/v1/holdings/acme/assets",
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(code.as_str()), "{value}");
        let (status, value) = call(
            asset_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={op_id}"),
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["asset"]["code"], code.as_str(), "{value}");
        let boundary_now = p.system.scenario.clock.now().get();
        deny_seed_purchase_from(&p, &run, boundary_now).await;
        assert_eq!(p.system.scenario.clock.now().get(), boundary_now);
        for package in ["assets", "assets-preventive"] {
            let starts_at: i64 = sqlx::query_scalar(
                "SELECT starts_at FROM company_package_grants WHERE company_id='company' AND package_id=$1",
            )
            .bind(package)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(starts_at, boundary_now, "ASSETS_STARTS_AT_BOUNDARY_SEED:{package}");
        }
        let (status, value) = call(
            asset_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={op_id}"),
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["asset"]["code"], code.as_str(), "{value}");
        let (status, value) = call(
            fin_addr,
            "GET",
            "/api/v1/holdings/acme/assets/financial-assets",
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["workspace"]["available"], true, "{value}");
        eprintln!("ASSETS_STARTS_AT_INCLUSIVE_BOUNDARY_OBSERVED");
        deny_seed_purchase_from(&p, &run, boundary_now + 1).await;
        let future_starts_at: i64 = sqlx::query_scalar(
            "SELECT starts_at FROM company_package_grants WHERE company_id='company' AND package_id='assets'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(future_starts_at, boundary_now + 1, "ASSETS_STARTS_AT_FUTURE_SEED");
        let (status, value) = call(
            fin_addr,
            "GET",
            "/api/v1/holdings/acme/assets/financial-assets",
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["workspace"]["available"], false, "{value}");
        assert_eq!(
            value["data"]["workspace"]["unavailableReason"], "purchase-required",
            "{value}"
        );
        eprintln!("ASSETS_STARTS_AT_FUTURE_EXCLUDED_OBSERVED");
        deny_seed_purchase(&p, &run).await;

        deny_clear_purchase(&p, &run).await;
        let other_work_id = format!("deny-work-foreign-{run}");
        sqlx::query(
            "UPDATE maintenance_work_orders SET status='completed',downtime_started_at=3000,downtime_ended_at=4000,completion_evidence='Synthetic completed inspection',resulting_condition='good' WHERE id=$1",
        )
        .bind(&work_id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO maintenance_work_orders(id,company_id,branch_id,department_id,asset_id,title,priority,status,owner_id,created_by,created_at,updated_at,version,downtime_started_at,downtime_ended_at,completion_evidence,resulting_condition) VALUES($1,'foreign','branch','department',$2,'Foreign Downtime Work','normal','completed','fixture-a','fixture-a',0,0,1,1000,9000,'Synthetic completed inspection','good')",
        )
        .bind(&other_work_id)
        .bind(&op_id)
        .execute(pool)
        .await
        .unwrap();
        let (status, value) = call(
            fin_addr,
            "GET",
            "/api/v1/holdings/acme/assets/financial-assets",
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["workspace"]["available"], false, "{value}");
        assert_eq!(
            value["data"]["workspace"]["unavailableReason"], "purchase-required",
            "{value}"
        );
        assert_eq!(value["data"]["workspace"]["canCreate"], false, "{value}");
        assert_eq!(
            value["data"]["workspace"]["canReadPhysicalRegister"], false,
            "{value}"
        );
        assert_eq!(
            value["data"]["workspace"]["canRegisterPhysical"], false,
            "{value}"
        );
        assert_eq!(
            value["data"]["workspace"]["assets"].as_array().unwrap().len(),
            0,
            "{value}"
        );
        assert!(value["data"]["workspace"]["detail"].is_null(), "{value}");
        for token in all_tokens {
            assert!(!value.to_string().contains(token), "{value}");
        }
        let (status, value) = call(
            fin_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets/financial-assets/{finance_id}"),
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["workspace"]["available"], false, "{value}");
        assert_eq!(
            value["data"]["workspace"]["unavailableReason"], "purchase-required",
            "{value}"
        );
        assert!(value["data"]["workspace"]["detail"].is_null(), "{value}");
        for token in all_tokens {
            assert!(!value.to_string().contains(token), "{value}");
        }
        let (status, value) = call(
            fin_addr,
            "GET",
            "/api/v1/holdings/acme/assets/financial-assets/prerequisites",
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["available"], false, "{value}");
        assert_eq!(value["data"]["unavailableReason"], "purchase-required", "{value}");
        for field in ["charts", "accounts", "periods", "rates"] {
            assert_eq!(value["data"][field].as_array().unwrap().len(), 0, "{value}");
        }
        for token in all_tokens {
            assert!(!value.to_string().contains(token), "{value}");
        }
        use erpx_commercial_server::public::purchases::PackageEnforcementMode;
        deny_assert_mode_resolution();
        let resolved = deny_resolved_mode().unwrap_or_else(|error| {
            panic!("ASSETS_DENIED_MATRIX_MODE_MISCONFIGURED: {}", error.code)
        });
        if matches!(
            std::env::var("ERPX_ASSETS_DENIED_MATRIX_REQUIRE_ENFORCED").as_deref(),
            Ok("1" | "true")
        ) && resolved != PackageEnforcementMode::Enforced
        {
            panic!("ASSETS_DENIED_MATRIX_ENFORCED_REQUIRED");
        }
        match resolved {
            PackageEnforcementMode::Enforced => {
                if std::env::var("ERPX_ASSETS_PACKAGE_ENFORCEMENT").as_deref() != Ok("enforced") {
                    panic!("ASSETS_DENIED_MATRIX_ENFORCED_EXPLICIT_REQUIRED");
                }
                if std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local") {
                    panic!("ASSETS_DENIED_MATRIX_ENFORCED_LOCAL_REQUIRED");
                }
                eprintln!("ASSETS_DENIED_MATRIX_ENFORCED_OBSERVED");
                assert_eq!(
                    deny_inspect_history(&p, PackageEnforcementMode::Enforced).await,
                    (false, "PACKAGE_REQUIRED", false)
                );
            let (status, value) = call(
                asset_addr,
                "GET",
                "/api/v1/holdings/acme/assets",
                hdrs(&p, "8", None),
                None,
            )
            .await;
            deny_expect(
                &denied_fixtures,
                "purchase_required_enforced_assets",
                status,
                &value,
            );
            deny_assert_no_tokens(&value, &all_tokens);
            let (status, value) = call(
                asset_addr,
                "GET",
                &format!("/api/v1/holdings/acme/assets?id={op_id}"),
                hdrs(&p, "8", None),
                None,
            )
            .await;
            deny_expect(
                &denied_fixtures,
                "purchase_required_enforced_assets",
                status,
                &value,
            );
            deny_assert_no_tokens(&value, &all_tokens);
            let (status, value) = call(
                maint_addr,
                "GET",
                "/api/v1/holdings/acme/maintenance",
                deny_maint_hdrs(&p, "8"),
                None,
            )
            .await;
            deny_expect(
                &denied_fixtures,
                "purchase_required_enforced_maintenance",
                status,
                &value,
            );
            deny_assert_no_tokens(&value, &all_tokens);
            let (status, value) = call(
                maint_addr,
                "GET",
                &format!("/api/v1/holdings/acme/maintenance?id={work_id}"),
                deny_maint_hdrs(&p, "8"),
                None,
            )
            .await;
            deny_expect(
                &denied_fixtures,
                "purchase_required_enforced_maintenance",
                status,
                &value,
            );
            deny_assert_no_tokens(&value, &all_tokens);
            let (status, value) = call(
                maint_addr,
                "GET",
                "/api/v1/holdings/acme/maintenance/plans",
                deny_maint_hdrs(&p, "8"),
                None,
            )
            .await;
            deny_expect(
                &denied_fixtures,
                "purchase_required_enforced_maintenance",
                status,
                &value,
            );
            deny_assert_no_tokens(&value, &all_tokens);
            let (status, value) = call(
                maint_addr,
                "GET",
                &format!("/api/v1/holdings/acme/maintenance/plans?id={plan_id}"),
                deny_maint_hdrs(&p, "8"),
                None,
            )
            .await;
            deny_expect(
                &denied_fixtures,
                "purchase_required_enforced_maintenance",
                status,
                &value,
            );
            deny_assert_no_tokens(&value, &all_tokens);
            let (status, value) = call(
                maint_addr,
                "GET",
                &format!("/api/v1/holdings/acme/maintenance/downtime-evidence?from=0&to=10000&query=&limit=50&recordId={work_id}"),
                deny_maint_hdrs(&p, "8"),
                None,
            )
            .await;
            deny_expect(
                &denied_fixtures,
                "purchase_required_enforced_maintenance",
                status,
                &value,
            );
            deny_assert_no_tokens(&value, &all_tokens);
            assert!(!value.to_string().contains(other_work_id.as_str()), "{value}");
            assert!(!value.to_string().contains("Foreign Downtime Work"), "{value}");
            let (status, value) = call(
                native_addr,
                "GET",
                "/api/v1/holdings/acme/assets/native-read",
                hdrs(&p, "8", None),
                None,
            )
            .await;
            deny_expect(
                &denied_fixtures,
                "purchase_required_enforced_native",
                status,
                &value,
            );
            deny_assert_no_tokens(&value, &all_tokens);
            let (status, value) = call(
                native_addr,
                "GET",
                &format!("/api/v1/holdings/acme/assets/native-read?id={op_id}"),
                hdrs(&p, "8", None),
                None,
            )
            .await;
            deny_expect(
                &denied_fixtures,
                "purchase_required_enforced_native",
                status,
                &value,
            );
            deny_assert_no_tokens(&value, &all_tokens);
            let purchase_code = format!("PUR-{run}");
            let mut ph = hdrs(&p, "8", Some(&purchase_key));
            ph.push((
                "content-type".to_owned(),
                "application/json".to_owned(),
            ));
            let (status, value) = call(
                asset_addr,
                "POST",
                "/api/v1/holdings/acme/assets",
                ph,
                Some(
                    serde_json::json!({
                        "branchId": "branch",
                        "departmentId": "department",
                        "code": purchase_code,
                        "name": "Denied Purchase Asset",
                        "category": "equipment",
                        "currency": "THB",
                        "costMinor": 1000,
                        "acquiredDate": "2026-01-15"
                    })
                    .to_string(),
                ),
            )
            .await;
            deny_expect(
                &denied_fixtures,
                "purchase_required_enforced_create",
                status,
                &value,
            );
            assert!(!value.to_string().contains("Denied Purchase Asset"), "{value}");
            }
            PackageEnforcementMode::Shadow => {
                if std::env::var("ERPX_ASSETS_PACKAGE_ENFORCEMENT").as_deref() != Ok("shadow") {
                    panic!("ASSETS_DENIED_MATRIX_SHADOW_EXPLICIT_REQUIRED");
                }
                if std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local") {
                    panic!("ASSETS_DENIED_MATRIX_SHADOW_LOCAL_REQUIRED");
                }
                assert_eq!(
                    deny_inspect_history(&p, PackageEnforcementMode::Shadow).await,
                    (false, "PACKAGE_REQUIRED", true)
                );
                eprintln!("ASSETS_DENIED_MATRIX_SHADOW_OBSERVED");
                let (status, value) = call(
                    maint_addr,
                    "GET",
                    "/api/v1/holdings/acme/maintenance",
                    deny_maint_hdrs(&p, "8"),
                    None,
                )
                .await;
                assert_eq!(status, 200, "{value}");
                assert!(value.to_string().contains(work_id.as_str()), "{value}");
                let (status, value) = call(
                    asset_addr,
                    "GET",
                    "/api/v1/holdings/acme/assets",
                    hdrs(&p, "8", None),
                    None,
                )
                .await;
                assert_eq!(status, 200, "{value}");
                assert!(value.to_string().contains(code.as_str()), "{value}");
                let (status, value) = call(
                    asset_addr,
                    "GET",
                    &format!("/api/v1/holdings/acme/assets?id={op_id}"),
                    hdrs(&p, "8", None),
                    None,
                )
                .await;
                assert_eq!(status, 200, "{value}");
                assert_eq!(value["data"]["asset"]["code"], code.as_str(), "{value}");
                let (status, value) = call(
                    native_addr,
                    "GET",
                    "/api/v1/holdings/acme/assets/native-read",
                    hdrs(&p, "8", None),
                    None,
                )
                .await;
                assert_eq!(status, 200, "{value}");
                assert!(value.to_string().contains(code.as_str()), "{value}");
                let (status, value) = call(
                    native_addr,
                    "GET",
                    &format!("/api/v1/holdings/acme/assets/native-read?id={op_id}"),
                    hdrs(&p, "8", None),
                    None,
                )
                .await;
                assert_eq!(status, 200, "{value}");
                assert!(value.to_string().contains(code.as_str()), "{value}");
            }
            PackageEnforcementMode::Disabled => {
                assert_eq!(
                    deny_inspect_history(&p, PackageEnforcementMode::Disabled).await,
                    (false, "PACKAGE_REQUIRED", true)
                );
                eprintln!("ASSETS_DENIED_MATRIX_PURCHASE_ENFORCEMENT_DISABLED");
                let (status, value) = call(
                    maint_addr,
                    "GET",
                    "/api/v1/holdings/acme/maintenance",
                    deny_maint_hdrs(&p, "8"),
                    None,
                )
                .await;
                assert_eq!(status, 200, "{value}");
                assert!(value.to_string().contains(work_id.as_str()), "{value}");
                let (status, value) = call(
                    asset_addr,
                    "GET",
                    "/api/v1/holdings/acme/assets",
                    hdrs(&p, "8", None),
                    None,
                )
                .await;
                assert_eq!(status, 200, "{value}");
                assert!(value.to_string().contains(code.as_str()), "{value}");
                let (status, value) = call(
                    asset_addr,
                    "GET",
                    &format!("/api/v1/holdings/acme/assets?id={op_id}"),
                    hdrs(&p, "8", None),
                    None,
                )
                .await;
                assert_eq!(status, 200, "{value}");
                assert_eq!(value["data"]["asset"]["code"], code.as_str(), "{value}");
                let (status, value) = call(
                    native_addr,
                    "GET",
                    "/api/v1/holdings/acme/assets/native-read",
                    hdrs(&p, "8", None),
                    None,
                )
                .await;
                assert_eq!(status, 200, "{value}");
                assert!(value.to_string().contains(code.as_str()), "{value}");
                let (status, value) = call(
                    native_addr,
                    "GET",
                    &format!("/api/v1/holdings/acme/assets/native-read?id={op_id}"),
                    hdrs(&p, "8", None),
                    None,
                )
                .await;
                assert_eq!(status, 200, "{value}");
                assert!(value.to_string().contains(code.as_str()), "{value}");
            }
        }
        assert_eq!(deny_counts(pool, &purchase_key).await, baseline);

        deny_seed_purchase(&p, &run).await;
        deny_seed_history_right(&p, &run).await;
        deny_clear_grant(&p, &run).await;
        assert_eq!(
            deny_inspect_history(&p, PackageEnforcementMode::Enforced).await,
            (true, "GRANTED", true)
        );
        eprintln!("ASSETS_DENIED_MATRIX_RETAINED_HISTORY_OBSERVED");
        let (status, value) = call(
            asset_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={op_id}"),
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["asset"]["code"], code.as_str(), "{value}");
        let (status, value) = call(
            maint_addr,
            "GET",
            "/api/v1/holdings/acme/maintenance",
            deny_maint_hdrs(&p, "8"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(work_id.as_str()), "{value}");
        let (status, value) = call(
            native_addr,
            "GET",
            "/api/v1/holdings/acme/assets/native-read",
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(code.as_str()), "{value}");
        let (status, value) = call(
            native_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets/native-read?id={op_id}"),
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(code.as_str()), "{value}");
        let (status, value) = call(
            fin_addr,
            "GET",
            "/api/v1/holdings/acme/assets/financial-assets",
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["workspace"]["available"], true, "{value}");
        assert!(value.to_string().contains(finance_id.as_str()), "{value}");
        assert_eq!(deny_counts(pool, &purchase_key).await, baseline);

        deny_seed_purchase(&p, &run).await;
        let (status, value) = call(
            asset_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={op_id}"),
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["asset"]["code"], code.as_str(), "{value}");
        let (status, value) = call(
            maint_addr,
            "GET",
            "/api/v1/holdings/acme/maintenance",
            deny_maint_hdrs(&p, "8"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(work_id.as_str()), "{value}");
        let (status, value) = call(
            maint_addr,
            "GET",
            "/api/v1/holdings/acme/maintenance/plans",
            deny_maint_hdrs(&p, "8"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(plan_id.as_str()), "{value}");
        let (status, value) = call(
            maint_addr,
            "GET",
            &format!("/api/v1/holdings/acme/maintenance/downtime-evidence?from=0&to=10000&query=&limit=50&recordId={work_id}"),
            deny_maint_hdrs(&p, "8"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"].as_array().unwrap().len(), 1, "{value}");
        assert_eq!(value["data"][0]["id"], work_id.as_str(), "{value}");
        assert_eq!(value["data"][0]["status"], "completed", "{value}");
        assert_eq!(value["data"][0]["downtime_started_at"], "3000", "{value}");
        assert_eq!(value["data"][0]["downtime_ended_at"], "4000", "{value}");
        let (status, value) = call(
            maint_addr,
            "GET",
            "/api/v1/holdings/acme/maintenance/downtime-evidence?from=0&to=10000&query=&limit=50",
            deny_maint_hdrs(&p, "8"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(work_id.as_str()), "{value}");
        assert!(!value.to_string().contains(other_work_id.as_str()), "{value}");
        assert!(!value.to_string().contains("Foreign Downtime Work"), "{value}");
        let (status, value) = call(
            maint_addr,
            "GET",
            &format!("/api/v1/holdings/acme/maintenance/downtime-evidence?from=0&to=10000&query=&limit=50&recordId={other_work_id}"),
            deny_maint_hdrs(&p, "8"),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"].as_array().unwrap().len(), 0, "{value}");
        let (status, value) = call(
            fin_addr,
            "GET",
            "/api/v1/holdings/acme/assets/financial-assets",
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["workspace"]["available"], true, "{value}");
        assert!(value.to_string().contains(finance_id.as_str()), "{value}");
        let (status, value) = call(
            fin_addr,
            "GET",
            "/api/v1/holdings/acme/assets/financial-assets/prerequisites",
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert_eq!(value["data"]["available"], true, "{value}");
        let (status, value) = call(
            native_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets/native-read?id={op_id}"),
            hdrs(&p, "8", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{value}");
        assert!(value.to_string().contains(code.as_str()), "{value}");
        assert_eq!(deny_counts(pool, &purchase_key).await, baseline);
    })
    .await;
}

#[tokio::test]
async fn assets_live_financial_command_requires_finance_write_and_approve_with_replay_no_writes() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        panic!("ASSETS_FINANCIAL_COMMAND_PG_REQUIRED: ERPX_TEST_ADMIN_URL absent; refusing silent skip");
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let pool = p.system.holdings[0].raw();
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let all_modules = "[\"finance\",\"assets\",\"maintenance\"]";
        let full_perms: [&str; 8] = [
            "finance.read",
            "finance.write",
            "finance.approve",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 2, &full_perms, all_modules, 4).await;
        let addr = serve(deny_financial_command_router(&p)).await;
        let create_key = format!("acct-create-{run}");
        let asset_id = format!("asset-{create_key}");
        let create_body = serde_json::json!({
            "assetNumber": format!("FA-CMD-{run}"),
            "name": "Command Asset",
            "accountId": "cash",
            "currency": "THB",
            "cost": "1000.00",
            "residual": "0",
            "usefulLifeMonths": 12,
            "inServiceDate": "2026-01-15"
        })
        .to_string();
        let mut ch = hdrs(&p, "4", Some(&create_key));
        ch.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets/financial-assets",
            ch,
            Some(create_body.clone()),
        )
        .await;
        assert_eq!(status, 201, "{created}");
        assert_eq!(created["data"]["id"], asset_id.as_str(), "{created}");
        assert_eq!(created["data"]["status"], "draft", "{created}");
        let rows: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_assets WHERE id=$1 AND company_id='company'",
        )
        .bind(&asset_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(rows, 1);
        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1")
                .bind(&create_key)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(receipts, 1);
        let mut rh = hdrs(&p, "4", Some(&create_key));
        rh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets/financial-assets",
            rh,
            Some(create_body.clone()),
        )
        .await;
        assert_eq!(status, 201, "{replayed}");
        assert_eq!(replayed["data"], created["data"], "{replayed}");
        let rows: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_assets WHERE id=$1 AND company_id='company'",
        )
        .bind(&asset_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(rows, 1);

        let no_write: [&str; 7] = [
            "finance.read",
            "finance.approve",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 3, &no_write, all_modules, 5).await;
        let denied_key = format!("acct-denied-{run}");
        let denied_id = format!("asset-{denied_key}");
        let denied_body = serde_json::json!({
            "assetNumber": format!("FA-CMD-D-{run}"),
            "name": "Denied Command Asset",
            "accountId": "cash",
            "currency": "THB",
            "cost": "1000.00",
            "residual": "0",
            "usefulLifeMonths": 12,
            "inServiceDate": "2026-01-15"
        })
        .to_string();
        for _ in 0..2 {
            let mut dh = hdrs(&p, "5", Some(&denied_key));
            dh.push(("content-type".to_owned(), "application/json".to_owned()));
            let (status, value) = call(
                addr,
                "POST",
                "/api/v1/holdings/acme/assets/financial-assets",
                dh,
                Some(denied_body.clone()),
            )
            .await;
            assert_eq!(status, 403, "{value}");
            assert_eq!(value["error"]["code"], "PERMISSION_REQUIRED", "{value}");
            assert!(value.get("data").is_none(), "{value}");
        }
        let rows: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_assets WHERE id=$1 AND company_id='company'",
        )
        .bind(&denied_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(rows, 0);
        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1")
                .bind(&denied_key)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(receipts, 0);
        let mut oh = hdrs(&p, "5", Some(&create_key));
        oh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, value) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets/financial-assets",
            oh,
            Some(create_body.clone()),
        )
        .await;
        assert_eq!(status, 403, "{value}");
        assert_eq!(value["error"]["code"], "PERMISSION_REQUIRED", "{value}");
        let rows: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_assets WHERE id=$1 AND company_id='company'",
        )
        .bind(&asset_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(rows, 1);
        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1")
                .bind(&create_key)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(receipts, 1);

        let no_approve: [&str; 7] = [
            "finance.read",
            "finance.write",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 4, &no_approve, all_modules, 6).await;
        let act_key = format!("acct-activate-{run}");
        let act_body = serde_json::json!({
            "expectedVersion": 1,
            "periodId": "period",
            "entryDate": "2026-01-15",
            "offsetAccountId": "sales",
            "evidenceRef": format!("EV-{run}")
        })
        .to_string();
        for _ in 0..2 {
            let mut ah = hdrs(&p, "6", Some(&act_key));
            ah.push(("content-type".to_owned(), "application/json".to_owned()));
            let (status, value) = call(
                addr,
                "POST",
                &format!("/api/v1/holdings/acme/assets/financial-assets/{asset_id}/recognize"),
                ah,
                Some(act_body.clone()),
            )
            .await;
            assert_eq!(status, 403, "{value}");
            assert_eq!(value["error"]["code"], "PERMISSION_REQUIRED", "{value}");
            assert!(value.get("data").is_none(), "{value}");
        }
        let (asset_status, asset_version): (String, i64) =
            sqlx::query_as("SELECT status,version FROM finance_assets WHERE id=$1")
                .bind(&asset_id)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!((asset_status.as_str(), asset_version), ("draft", 1));
        let receipts: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1")
                .bind(&act_key)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(receipts, 0);
    })
    .await;
}

fn deny_reviewer_hdrs(p: &review::Prepared, key: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        (
            "cookie".to_owned(),
            format!("__Host-erpx-product={}", p.reviewer_token.expose()),
        ),
        ("x-erpx-context-company".to_owned(), "company".to_owned()),
        (
            "x-erpx-context-assignment".to_owned(),
            "finance-fixture-b".to_owned(),
        ),
        ("x-erpx-context-revision".to_owned(), "7".to_owned()),
        ("x-erpx-context-assignment-version".to_owned(), "3".to_owned()),
    ];
    if let Some(key) = key {
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
    }
    headers
}

#[tokio::test]
async fn assets_live_fresh_disposal_post_and_cancel_commit_and_bind_receipts() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        panic!("ASSETS_FRESH_DISPOSAL_PG_REQUIRED: ERPX_TEST_ADMIN_URL absent; refusing silent skip");
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let pool = p.system.holdings[0].raw();
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let all_modules = "[\"finance\",\"assets\",\"maintenance\"]";
        let full_perms: [&str; 8] = [
            "finance.read",
            "finance.write",
            "finance.approve",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 2, &full_perms, all_modules, 4).await;
        let accum = format!("accum-{run}");
        let expense = format!("expense-{run}");
        let gain = format!("gain-{run}");
        sqlx::query(
            "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES($1,'company','chart','101','Accumulated Depreciation','asset',0,0),($2,'company','chart','500','Disposal Loss','expense',0,0),($3,'company','chart','700','Disposal Gain','other_income',0,0)",
        )
        .bind(&accum)
        .bind(&expense)
        .bind(&gain)
        .execute(pool)
        .await
        .unwrap();
        let gain_category: String = sqlx::query_scalar(
            "SELECT category FROM finance_accounts WHERE id=$1 AND company_id='company'",
        )
        .bind(&gain)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(gain_category, "other_income", "DISPOSAL_GAIN_CATEGORY");
        let addr = serve(deny_financial_command_router(&p)).await;
        let missing_id = format!("asset-disposal-missing-{run}");
        let missing_post_key = format!("disp-missing-post-{run}");
        let missing_cancel_key = format!("disp-missing-cancel-{run}");
        let missing_body = serde_json::json!({
            "expectedVersion": 1,
            "reason": "Missing disposal denial case"
        })
        .to_string();
        for attempt in 0..2 {
            let mut mh = if attempt == 0 {
                deny_reviewer_hdrs(&p, Some(&missing_post_key))
            } else {
                hdrs(&p, "4", Some(&missing_cancel_key))
            };
            mh.push(("content-type".to_owned(), "application/json".to_owned()));
            let action = if attempt == 0 { "post" } else { "cancel" };
            let (status, missing) = call(
                addr,
                "POST",
                &format!(
                    "/api/v1/holdings/acme/assets/financial-assets/disposals/{missing_id}/{action}"
                ),
                mh,
                Some(missing_body.clone()),
            )
            .await;
            assert_eq!(status, 404, "DISPOSAL_MISSING_STATUS: {missing}");
            assert_eq!(
                missing["error"]["code"], "ASSET_DISPOSAL_NOT_FOUND",
                "DISPOSAL_MISSING_CODE: {missing}"
            );
            assert!(missing.get("data").is_none(), "{missing}");
        }
        let missing_counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ($2,$3)),(SELECT count(*)::bigint FROM audit_events WHERE command_id IN ($2,$3)),(SELECT count(*)::bigint FROM outbox_events WHERE command_id IN ($2,$3)),(SELECT count(*)::bigint FROM decision_evidence WHERE command_id IN ($2,$3)),(SELECT count(*)::bigint FROM finance_asset_disposals WHERE id=$1)",
        )
        .bind(&missing_id)
        .bind(&missing_post_key)
        .bind(&missing_cancel_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(missing_counts, (0, 0, 0, 0, 0), "DISPOSAL_MISSING_LEDGER");
        for (suffix, post_disposal) in [("post", true), ("cancel", false)] {
            let create_key = format!("disp-{suffix}-create-{run}");
            let asset_id = format!("asset-{create_key}");
            let create_body = serde_json::json!({
                "assetNumber": format!("FA-DISP-{suffix}-{run}"),
                "name": "Fresh Disposal Asset",
                "accountId": "cash",
                "depreciationAccountId": accum.clone(),
                "depreciationExpenseAccountId": expense.clone(),
                "currency": "THB",
                "cost": "1000.00",
                "residual": "0",
                "usefulLifeMonths": 12,
                "inServiceDate": "2026-01-15"
            })
            .to_string();
            let mut ch = hdrs(&p, "4", Some(&create_key));
            ch.push(("content-type".to_owned(), "application/json".to_owned()));
            let (status, created) = call(
                addr,
                "POST",
                "/api/v1/holdings/acme/assets/financial-assets",
                ch,
                Some(create_body),
            )
            .await;
            assert_eq!(status, 201, "{created}");
            assert_eq!(created["data"]["id"], asset_id.as_str(), "{created}");
            assert_eq!(created["data"]["status"], "draft", "{created}");
            let recognize_key = format!("disp-{suffix}-recognize-{run}");
            let recognize_body = serde_json::json!({
                "expectedVersion": 1,
                "periodId": "period",
                "entryDate": "2026-01-15",
                "offsetAccountId": "sales",
                "evidenceRef": format!("EV-{suffix}-{run}")
            })
            .to_string();
            let mut rh = deny_reviewer_hdrs(&p, Some(&recognize_key));
            rh.push(("content-type".to_owned(), "application/json".to_owned()));
            let (status, recognized) = call(
                addr,
                "POST",
                &format!("/api/v1/holdings/acme/assets/financial-assets/{asset_id}/recognize"),
                rh,
                Some(recognize_body),
            )
            .await;
            assert_eq!(status, 201, "{recognized}");
            assert_eq!(recognized["data"]["status"], "in_service", "{recognized}");
            assert_eq!(recognized["data"]["version"], 2, "{recognized}");
            assert!(
                recognized["data"]["journalId"]
                    .as_str()
                    .is_some_and(|value| !value.is_empty()),
                "{recognized}"
            );
            let prepare_key = format!("disp-{suffix}-prepare-{run}");
            let disposal_id = format!("asset-disposal-{prepare_key}");
            let prepare_body = serde_json::json!({
                "expectedVersion": 2,
                "periodId": "period",
                "entryDate": "2026-01-20",
                "proceeds": "0",
                "gainAccountId": gain.clone(),
                "lossAccountId": expense.clone(),
                "evidenceRef": format!("EV-DISP-{suffix}-{run}")
            })
            .to_string();
            let mut ph = hdrs(&p, "4", Some(&prepare_key));
            ph.push(("content-type".to_owned(), "application/json".to_owned()));
            let (status, prepared) = call(
                addr,
                "POST",
                &format!("/api/v1/holdings/acme/assets/financial-assets/{asset_id}/disposals"),
                ph,
                Some(prepare_body),
            )
            .await;
            assert_eq!(status, 201, "{prepared}");
            assert_eq!(prepared["data"]["id"], disposal_id.as_str(), "{prepared}");
            assert_eq!(prepared["data"]["assetId"], asset_id.as_str(), "{prepared}");
            assert_eq!(prepared["data"]["status"], "draft", "{prepared}");
            assert_eq!(prepared["data"]["version"], 1, "{prepared}");
            let decide_key = format!("disp-{suffix}-decide-{run}");
            let decide_body = serde_json::json!({
                "expectedVersion": 1,
                "reason": format!("Fresh disposal {suffix} receipt case")
            })
            .to_string();
            let (decide_headers, decide_path) = if post_disposal {
                let mut headers = deny_reviewer_hdrs(&p, Some(&decide_key));
                headers.push(("content-type".to_owned(), "application/json".to_owned()));
                (
                    headers,
                    format!("/api/v1/holdings/acme/assets/financial-assets/disposals/{disposal_id}/post"),
                )
            } else {
                let mut headers = hdrs(&p, "4", Some(&decide_key));
                headers.push(("content-type".to_owned(), "application/json".to_owned()));
                (
                    headers,
                    format!("/api/v1/holdings/acme/assets/financial-assets/disposals/{disposal_id}/cancel"),
                )
            };
            let (status, decided) = call(addr, "POST", &decide_path, decide_headers, Some(decide_body.clone())).await;
            assert_eq!(status, 201, "{decided}");
            assert_eq!(decided["data"]["id"], disposal_id.as_str(), "{decided}");
            assert_eq!(decided["data"]["assetId"], asset_id.as_str(), "{decided}");
            assert_eq!(decided["data"]["companyId"], "company", "{decided}");
            assert_eq!(decided["data"]["version"], 2, "{decided}");
            if post_disposal {
                assert_eq!(decided["data"]["status"], "posted", "{decided}");
                assert_eq!(decided["data"]["assetVersion"], 3, "{decided}");
                assert!(
                    decided["data"]["journalId"]
                        .as_str()
                        .is_some_and(|value| !value.is_empty()),
                    "{decided}"
                );
            } else {
                assert_eq!(decided["data"]["status"], "cancelled", "{decided}");
                assert_eq!(decided["data"]["assetVersion"], 2, "{decided}");
                assert!(decided["data"]["journalId"].is_null(), "{decided}");
            }
            let authority_text: String = sqlx::query_scalar(
                "SELECT authority_json::text FROM command_receipts WHERE command_id=$1",
            )
            .bind(&decide_key)
            .fetch_one(pool)
            .await
            .unwrap();
            let authority: serde_json::Value =
                serde_json::from_str(&authority_text).unwrap_or_else(|_| panic!("{authority_text}"));
            assert_eq!(authority["companyId"], "company", "{authority}");
            assert_eq!(
                authority["userId"],
                if post_disposal { "fixture-b" } else { "fixture-a" },
                "{authority}"
            );
            let decisions: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM decision_evidence WHERE command_id=$1 AND record_id=$2",
            )
            .bind(&decide_key)
            .bind(&disposal_id)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(decisions, 1);
            let (disposal_status, disposal_version, asset_version): (String, i64, i64) =
                sqlx::query_as(
                    "SELECT d.status,d.version,a.version FROM finance_asset_disposals d JOIN finance_assets a ON a.id=d.asset_id WHERE d.id=$1",
                )
                .bind(&disposal_id)
                .fetch_one(pool)
                .await
                .unwrap();
            assert_eq!(disposal_status, if post_disposal { "posted" } else { "cancelled" });
            assert_eq!(disposal_version, 2);
            assert_eq!(asset_version, if post_disposal { 3 } else { 2 });
            let decided_row: (String, i64, i64, String) = sqlx::query_as(
                "SELECT status,version,asset_version,evidence_ref FROM finance_asset_disposals WHERE id=$1 AND company_id='company'",
            )
            .bind(&disposal_id)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(
                decided_row,
                (
                    if post_disposal { "posted" } else { "cancelled" }.to_owned(),
                    2,
                    2,
                    format!("EV-DISP-{suffix}-{run}")
                )
            );
            let receipt_before: (String, String, i64) = sqlx::query_as(
                "SELECT request_hash,result_json::text,created_at FROM command_receipts WHERE command_id=$1",
            )
            .bind(&decide_key)
            .fetch_one(pool)
            .await
            .unwrap();
            let decision_before: (i64, String, i64) = sqlx::query_as(
                "SELECT reviewed_version,input_digest,created_at FROM decision_evidence WHERE command_id=$1 AND record_id=$2",
            )
            .bind(&decide_key)
            .bind(&disposal_id)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(decision_before.0, 1, "DISPOSAL_DECISION_REVIEWED_VERSION");
            let tamper_journals: (i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_disposal' AND source_id=$1),(SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='book_adjustment' AND source_id=$1),(SELECT count(*)::bigint FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id='company' AND j.source_id=$1 AND j.source_type IN ('asset_disposal','book_adjustment'))",
            )
            .bind(&disposal_id)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(
                tamper_journals.0,
                i64::from(post_disposal),
                "DISPOSAL_TAMPER_JOURNAL_BASELINE"
            );
            let tamper_headers = |key: &str| {
                let mut headers = if post_disposal {
                    deny_reviewer_hdrs(&p, Some(key))
                } else {
                    hdrs(&p, "4", Some(key))
                };
                headers.push(("content-type".to_owned(), "application/json".to_owned()));
                headers
            };
            let redecide_key = format!("disp-{suffix}-redecide-{run}");
            let (status, redecided) = call(
                addr,
                "POST",
                &decide_path,
                tamper_headers(&redecide_key),
                Some(decide_body.clone()),
            )
            .await;
            assert_eq!(status, 409, "DISPOSAL_REDECIDE_STATUS: {redecided}");
            assert_eq!(
                redecided["error"]["code"], "ASSET_CHANGED",
                "DISPOSAL_REDECIDE_CODE: {redecided}"
            );
            let mutated_body = serde_json::json!({
                "expectedVersion": 1,
                "reason": format!("Tampered disposal {suffix} reason")
            })
            .to_string();
            let (status, tampered) = call(
                addr,
                "POST",
                &decide_path,
                tamper_headers(&decide_key),
                Some(mutated_body),
            )
            .await;
            assert_eq!(status, 409, "DISPOSAL_MUTATED_REPLAY_STATUS: {tampered}");
            assert_eq!(
                tampered["error"]["code"], "IDEMPOTENCY_CONFLICT",
                "DISPOSAL_MUTATED_REPLAY_CODE: {tampered}"
            );
            let mut tx = pool.begin().await.unwrap();
            let revision_tamper = sqlx::query(
                "UPDATE finance_asset_disposals SET evidence_ref='tampered' WHERE id=$1",
            )
            .bind(&disposal_id)
            .execute(&mut *tx)
            .await
            .unwrap_err()
            .to_string();
            assert!(
                revision_tamper.contains("ASSET_DISPOSAL_REVISION_IMMUTABLE"),
                "{revision_tamper}"
            );
            tx.rollback().await.unwrap();
            let mut tx = pool.begin().await.unwrap();
            let reopen = sqlx::query(
                "UPDATE finance_asset_disposals SET status='draft',version=1 WHERE id=$1",
            )
            .bind(&disposal_id)
            .execute(&mut *tx)
            .await
            .unwrap_err()
            .to_string();
            assert!(reopen.contains("ASSET_DISPOSAL_FINAL"), "{reopen}");
            tx.rollback().await.unwrap();
            let decided_after: (String, i64, i64, String) = sqlx::query_as(
                "SELECT status,version,asset_version,evidence_ref FROM finance_asset_disposals WHERE id=$1 AND company_id='company'",
            )
            .bind(&disposal_id)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(decided_after, decided_row, "DISPOSAL_REVISION_DRIFT");
            let receipt_after: (String, String, i64) = sqlx::query_as(
                "SELECT request_hash,result_json::text,created_at FROM command_receipts WHERE command_id=$1",
            )
            .bind(&decide_key)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(receipt_after, receipt_before, "DISPOSAL_RECEIPT_DRIFT");
            let decision_after: (i64, String, i64) = sqlx::query_as(
                "SELECT reviewed_version,input_digest,created_at FROM decision_evidence WHERE command_id=$1 AND record_id=$2",
            )
            .bind(&decide_key)
            .bind(&disposal_id)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(decision_after, decision_before, "DISPOSAL_DECISION_DRIFT");
            let redecide_counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$1),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$1),(SELECT count(*)::bigint FROM decision_evidence WHERE command_id=$1),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$1)",
            )
            .bind(&redecide_key)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(redecide_counts, (0, 0, 0, 0, 0), "DISPOSAL_REDECIDE_LEDGER");
            let tamper_journals_after: (i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_disposal' AND source_id=$1),(SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='book_adjustment' AND source_id=$1),(SELECT count(*)::bigint FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id='company' AND j.source_id=$1 AND j.source_type IN ('asset_disposal','book_adjustment'))",
            )
            .bind(&disposal_id)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(
                tamper_journals_after, tamper_journals,
                "DISPOSAL_TAMPER_JOURNAL_DRIFT"
            );
            if post_disposal {
                let mut rh = deny_reviewer_hdrs(&p, Some(&decide_key));
                rh.push(("content-type".to_owned(), "application/json".to_owned()));
                let (status, replayed) = call(addr, "POST", &decide_path, rh, Some(decide_body)).await;
                assert_eq!(status, 201, "{replayed}");
                assert_eq!(replayed["data"], decided["data"], "{replayed}");
                let receipts: i64 = sqlx::query_scalar(
                    "SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1",
                )
                .bind(&decide_key)
                .fetch_one(pool)
                .await
                .unwrap();
                assert_eq!(receipts, 1);
                let disposal_version: i64 = sqlx::query_scalar(
                    "SELECT version FROM finance_asset_disposals WHERE id=$1",
                )
                .bind(&disposal_id)
                .fetch_one(pool)
                .await
                .unwrap();
                assert_eq!(disposal_version, 2);
            }
        }
        let rb_create_key = format!("disp-rollback-create-{run}");
        let rb_asset_id = format!("asset-{rb_create_key}");
        let rb_create_body = serde_json::json!({
            "assetNumber": format!("FA-DISP-rollback-{run}"),
            "name": "Fresh Disposal Asset",
            "accountId": "cash",
            "depreciationAccountId": accum.clone(),
            "depreciationExpenseAccountId": expense.clone(),
            "currency": "THB",
            "cost": "1000.00",
            "residual": "0",
            "usefulLifeMonths": 12,
            "inServiceDate": "2026-01-15"
        })
        .to_string();
        let mut ch = hdrs(&p, "4", Some(&rb_create_key));
        ch.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets/financial-assets",
            ch,
            Some(rb_create_body),
        )
        .await;
        assert_eq!(status, 201, "{created}");
        assert_eq!(created["data"]["id"], rb_asset_id.as_str(), "{created}");
        let rb_recognize_key = format!("disp-rollback-recognize-{run}");
        let rb_recognize_body = serde_json::json!({
            "expectedVersion": 1,
            "periodId": "period",
            "entryDate": "2026-01-15",
            "offsetAccountId": "sales",
            "evidenceRef": format!("EV-rollback-{run}")
        })
        .to_string();
        let mut rh = deny_reviewer_hdrs(&p, Some(&rb_recognize_key));
        rh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, recognized) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/assets/financial-assets/{rb_asset_id}/recognize"),
            rh,
            Some(rb_recognize_body),
        )
        .await;
        assert_eq!(status, 201, "{recognized}");
        assert_eq!(recognized["data"]["version"], 2, "{recognized}");
        let rb_prepare_key = format!("disp-rollback-prepare-{run}");
        let rb_disposal_id = format!("asset-disposal-{rb_prepare_key}");
        let rb_prepare_body = serde_json::json!({
            "expectedVersion": 2,
            "periodId": "period",
            "entryDate": "2026-01-20",
            "proceeds": "0",
            "gainAccountId": gain.clone(),
            "lossAccountId": expense.clone(),
            "evidenceRef": format!("EV-DISP-rollback-{run}")
        })
        .to_string();
        let mut ph = hdrs(&p, "4", Some(&rb_prepare_key));
        ph.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, prepared) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/assets/financial-assets/{rb_asset_id}/disposals"),
            ph,
            Some(rb_prepare_body),
        )
        .await;
        assert_eq!(status, 201, "{prepared}");
        assert_eq!(prepared["data"]["id"], rb_disposal_id.as_str(), "{prepared}");
        let rb_decide_key = format!("disp-rollback-decide-{run}");
        let rb_decide_path = format!(
            "/api/v1/holdings/acme/assets/financial-assets/disposals/{rb_disposal_id}/post"
        );
        let rb_decide_body = serde_json::json!({
            "expectedVersion": 1,
            "reason": format!("Fresh disposal rollback receipt case")
        })
        .to_string();
        let rb_journals_before: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_disposal' AND source_id=$1),(SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='book_adjustment' AND source_id=$1),(SELECT count(*)::bigint FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id='company' AND j.source_id=$1 AND j.source_type IN ('asset_disposal','book_adjustment'))",
        )
        .bind(&rb_disposal_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(rb_journals_before, (0, 0, 0), "DISPOSAL_OUTBOX_JOURNAL_BASELINE");
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql(
            "DROP TABLE IF EXISTS disp_rb_171_target; CREATE TABLE disp_rb_171_target(command_id text PRIMARY KEY); \
             CREATE FUNCTION disp_rb_171() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF EXISTS (SELECT 1 FROM disp_rb_171_target WHERE command_id=NEW.command_id) THEN RAISE EXCEPTION 'DISPOSAL_OUTBOX_LATE_FAILURE' USING ERRCODE='23514'; END IF; RETURN NEW; END $$; \
             CREATE TRIGGER disp_rb_171_trg BEFORE INSERT ON outbox_events FOR EACH ROW EXECUTE FUNCTION disp_rb_171()",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query("INSERT INTO disp_rb_171_target(command_id) VALUES($1)")
            .bind(&rb_decide_key)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut dh = deny_reviewer_hdrs(&p, Some(&rb_decide_key));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, rb_failed) = call(
            addr,
            "POST",
            &rb_decide_path,
            dh,
            Some(rb_decide_body.clone()),
        )
        .await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql(
            "DROP TRIGGER disp_rb_171_trg ON outbox_events; DROP FUNCTION disp_rb_171(); DROP TABLE disp_rb_171_target",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(status, 503, "DISPOSAL_OUTBOX_FAILURE_STATUS: {rb_failed}");
        assert_eq!(
            rb_failed["error"]["code"], "FINANCE_OWNER_WRITE_UNAVAILABLE",
            "DISPOSAL_OUTBOX_FAILURE_CODE: {rb_failed}"
        );
        let rb_counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$1),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$1),(SELECT count(*)::bigint FROM decision_evidence WHERE command_id=$1),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$1)",
        )
        .bind(&rb_decide_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(rb_counts, (0, 0, 0, 0, 0), "DISPOSAL_OUTBOX_ROLLBACK_PARTIAL");
        let rb_journals_after: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_disposal' AND source_id=$1),(SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='book_adjustment' AND source_id=$1),(SELECT count(*)::bigint FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id='company' AND j.source_id=$1 AND j.source_type IN ('asset_disposal','book_adjustment'))",
        )
        .bind(&rb_disposal_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            rb_journals_after, rb_journals_before,
            "DISPOSAL_OUTBOX_ORPHAN_JOURNAL"
        );
        assert_eq!(rb_journals_after.2, 0, "DISPOSAL_OUTBOX_ORPHAN_LINES");
        let (rb_disposal_status, rb_disposal_version, rb_journal, rb_decided_by, rb_asset_status, rb_asset_version): (
            String,
            i64,
            Option<String>,
            Option<String>,
            String,
            i64,
        ) = sqlx::query_as(
            "SELECT d.status,d.version,d.journal_id,d.decided_by,a.status,a.version FROM finance_asset_disposals d JOIN finance_assets a ON a.id=d.asset_id WHERE d.id=$1 AND d.company_id='company'",
        )
        .bind(&rb_disposal_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(rb_disposal_status, "draft", "DISPOSAL_OUTBOX_ROLLBACK_STATUS");
        assert_eq!(rb_disposal_version, 1, "DISPOSAL_OUTBOX_ROLLBACK_VERSION");
        assert_eq!(rb_journal, None, "DISPOSAL_OUTBOX_ROLLBACK_JOURNAL");
        assert_eq!(rb_decided_by, None, "DISPOSAL_OUTBOX_ROLLBACK_DECIDED_BY");
        assert_eq!(rb_asset_status, "in_service", "DISPOSAL_OUTBOX_ROLLBACK_ASSET");
        assert_eq!(rb_asset_version, 2, "DISPOSAL_OUTBOX_ROLLBACK_ASSET_VERSION");
        let mut dh = deny_reviewer_hdrs(&p, Some(&rb_decide_key));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, rb_retried) = call(addr, "POST", &rb_decide_path, dh, Some(rb_decide_body)).await;
        assert_eq!(status, 201, "{rb_retried}");
        assert_eq!(rb_retried["data"]["status"], "posted", "{rb_retried}");
        assert_eq!(rb_retried["data"]["version"], 2, "{rb_retried}");
        assert_eq!(rb_retried["data"]["assetVersion"], 3, "{rb_retried}");
        let rb_counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$1),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$1),(SELECT count(*)::bigint FROM decision_evidence WHERE command_id=$1),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$1)",
        )
        .bind(&rb_decide_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(rb_counts, (1, 1, 1, 1, 1), "DISPOSAL_OUTBOX_RETRY_COUNTS");
    })
    .await;
}

fn depreciate_unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "ASSETS_ACCOUNTING_UNAVAILABLE",
        "Unavailable.",
    )
}

struct DepreciateOnlyBackend {
    session: Arc<DenyFinancialSession>,
    ports: Arc<dyn erpx_finance_server::public::asset_accounting::AssetAccountingPorts>,
}

impl erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpBackend
    for DepreciateOnlyBackend
{
    fn create<'a>(
        &'a self,
        _request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetCreateRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
        Box::pin(async move { Err(depreciate_unavailable()) })
    }

    fn edit<'a>(
        &'a self,
        _request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetEditRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
        Box::pin(async move { Err(depreciate_unavailable()) })
    }

    fn cancel<'a>(
        &'a self,
        _request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetDecisionRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
        Box::pin(async move { Err(depreciate_unavailable()) })
    }

    fn activate<'a>(
        &'a self,
        _request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetActivateRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
        Box::pin(async move { Err(depreciate_unavailable()) })
    }

    fn depreciate<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetDepreciateRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
        Box::pin(async move {
            let actor = erpx_finance_server::public::asset_accounting::AssetAccountingAuthorityPort::actor(
                &*self.session,
                "company",
                request.headers,
            )
            .await?;
            let ports = self.ports.clone();
            let work_ports = ports.clone();
            let actor_owned = actor.clone();
            let key = request.key.as_str().to_owned();
            let asset_id = request.asset_id.to_owned();
            let input = request.input;
            ports
                .transaction(
                    &actor,
                    Box::new(move || {
                        let ports = work_ports.clone();
                        Box::pin(async move {
                            erpx_finance_server::public::finance_asset_command::depreciate_financial_asset(
                                &ports,
                                &actor_owned,
                                &erpx_finance_server::public::finance_asset_command::AssetCommandFacts {
                                    purchased: true,
                                    enforcement_disabled: false,
                                },
                                &asset_id,
                                &key,
                                input,
                            )
                            .await
                        })
                    }),
                )
                .await
        })
    }

    fn prepare_disposal<'a>(
        &'a self,
        _request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetPrepareDisposalRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
        Box::pin(async move { Err(depreciate_unavailable()) })
    }

    fn decide_disposal<'a>(
        &'a self,
        _request: erpx_finance_server::public::finance_asset_command_http::FinanceAssetDecideDisposalRequest<'a>,
    ) -> erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpFuture<'a>
    {
        Box::pin(async move { Err(depreciate_unavailable()) })
    }
}

fn depreciate_router(p: &review::Prepared) -> axum::Router {
    let session = Arc::new(DenyFinancialSession {
        authorizer: p.authorizer.clone(),
        policy: Arc::new(review::account::fixture::account::policy()),
    });
    let asset_ports = Arc::new(
        erpx_platform_composition::financial_asset_ports::FinancialAssetPorts::new(
            HoldingId::new("h001").unwrap(),
            p.system.scenario.clock.clone(),
            p.system.holdings[0].raw().clone(),
        ),
    );
    let ports: Arc<dyn erpx_finance_server::public::asset_accounting::AssetAccountingPorts> =
        Arc::new(
            erpx_finance_server::public::asset_accounting::PgAssetAccountingPorts::new(
                p.system.holdings[0].raw().clone(),
                erpx_finance_server::public::asset_accounting::PgAssetAccountingPortsOptions {
                    authorization: Some(asset_ports.clone()),
                    journal: Some(asset_ports.clone()),
                    money: Some(asset_ports.clone()),
                    policy: Some(asset_ports.clone()),
                    decision: Some(asset_ports.clone()),
                    fixed_now: None,
                },
            ),
        );
    let backend: Arc<
        dyn erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpBackend,
    > = Arc::new(DepreciateOnlyBackend { session, ports });
    erpx_finance_server::public::finance_asset_command_http::finance_asset_command_http_router(vec![
        erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend,
        },
    ])
    .unwrap()
}

#[tokio::test]
async fn assets_live_depreciation_then_disposal_reverses_accumulated_and_rejects_predated_entry() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        panic!("ASSETS_LIVE_DEPRECIATION_DISPOSAL_PG_REQUIRED: ERPX_TEST_ADMIN_URL absent; refusing silent skip");
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let pool = p.system.holdings[0].raw();
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let all_modules = "[\"finance\",\"assets\",\"maintenance\"]";
        let full_perms: [&str; 8] = [
            "finance.read",
            "finance.write",
            "finance.approve",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 2, &full_perms, all_modules, 4).await;
        let accum = format!("accum-dep156-{run}");
        let expense = format!("expense-dep156-{run}");
        let gain = format!("gain-dep156-{run}");
        let proceeds_acct = format!("proceeds-dep156-{run}");
        sqlx::query(
            "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES($1,'company','chart','101','Accumulated Depreciation','asset',0,0),($2,'company','chart','500','Depreciation Expense','expense',0,0),($3,'company','chart','700','Disposal Gain','other_income',0,0),($4,'company','chart','102','Disposal Proceeds','asset',0,0)",
        )
        .bind(&accum)
        .bind(&expense)
        .bind(&gain)
        .bind(&proceeds_acct)
        .execute(pool)
        .await
        .unwrap();
        let addr = serve(deny_financial_command_router(&p).merge(depreciate_router(&p))).await;
        let asset_addr = serve(router(&p)).await;
        let create_key = format!("dep156-create-{run}");
        let asset_id = format!("asset-{create_key}");
        let create_body = serde_json::json!({
            "assetNumber": format!("FA-DEP156-{run}"),
            "name": "Depreciation Disposal Asset",
            "accountId": "cash",
            "depreciationAccountId": accum.clone(),
            "depreciationExpenseAccountId": expense.clone(),
            "currency": "THB",
            "cost": "1000.00",
            "residual": "0",
            "usefulLifeMonths": 12,
            "inServiceDate": "2026-01-15"
        })
        .to_string();
        let mut ch = hdrs(&p, "4", Some(&create_key));
        ch.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets/financial-assets",
            ch,
            Some(create_body),
        )
        .await;
        assert_eq!(status, 201, "{created}");
        assert_eq!(created["data"]["id"], asset_id.as_str(), "{created}");
        assert_eq!(created["data"]["status"], "draft", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");
        let recognize_key = format!("dep156-recognize-{run}");
        let recognize_body = serde_json::json!({
            "expectedVersion": 1,
            "periodId": "period",
            "entryDate": "2026-01-15",
            "offsetAccountId": "sales",
            "evidenceRef": format!("EV-DEP156-{run}")
        })
        .to_string();
        let mut rh = deny_reviewer_hdrs(&p, Some(&recognize_key));
        rh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, recognized) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/assets/financial-assets/{asset_id}/recognize"),
            rh,
            Some(recognize_body),
        )
        .await;
        assert_eq!(status, 201, "{recognized}");
        assert_eq!(recognized["data"]["status"], "in_service", "{recognized}");
        assert_eq!(recognized["data"]["version"], 2, "{recognized}");
        let op_key = format!("dep156-operational-{run}");
        let mut oh = hdrs(&p, "4", Some(&op_key));
        oh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, operational) = call(
            asset_addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            oh,
            Some(
                serde_json::json!({
                    "branchId": "branch",
                    "departmentId": "department",
                    "code": format!("DEP156-{run}"),
                    "name": "Depreciation Disposal Asset",
                    "category": "equipment",
                    "currency": "THB",
                    "costMinor": 100000,
                    "acquiredDate": "2026-01-15",
                    "financeAssetId": asset_id,
                    "financeAssetVersion": 2
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{operational}");
        let op_id = operational["data"]["id"]
            .as_str()
            .expect("operational asset id")
            .to_owned();
        let op_place_key = format!("dep156-op-place-{run}");
        let mut oph = hdrs(&p, "4", Some(&op_place_key));
        oph.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, placed) = call(
            asset_addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            oph,
            Some(
                serde_json::json!({
                    "id": op_id,
                    "action": "place",
                    "expectedVersion": 1,
                    "placement": "Depreciation desk",
                    "custodianId": "fixture-a",
                    "reason": "Assign the live custodian"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{placed}");
        assert_eq!(placed["data"]["version"], 2, "{placed}");
        let op_retire_key = format!("dep156-op-retire-{run}");
        let mut orh = hdrs(&p, "4", Some(&op_retire_key));
        orh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, retire_requested) = call(
            asset_addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            orh,
            Some(
                serde_json::json!({
                    "id": op_id,
                    "action": "retire-request",
                    "expectedVersion": 2,
                    "reason": "End of service life"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{retire_requested}");
        assert_eq!(retire_requested["data"]["version"], 3, "{retire_requested}");
        assert_eq!(
            retire_requested["data"]["status"], "retirement_pending",
            "{retire_requested}"
        );
        let dep_key = format!("dep156-depreciate-{run}");
        let dep_body = serde_json::json!({
            "expectedVersion": 2,
            "periodId": "period",
            "entryDate": "2026-01-31"
        })
        .to_string();
        let mut dh = hdrs(&p, "4", Some(&dep_key));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, depreciated) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/finance/assets/{asset_id}/depreciate"),
            dh,
            Some(dep_body),
        )
        .await;
        assert_eq!(status, 200, "{depreciated}");
        assert_eq!(depreciated["data"]["status"], "posted", "{depreciated}");
        assert_eq!(depreciated["data"]["version"], 3, "{depreciated}");
        let dep_journal = depreciated["data"]["journalId"]
            .as_str()
            .expect("depreciation journal id")
            .to_owned();
        assert!(!dep_journal.is_empty(), "{depreciated}");
        let (accumulated, asset_version, asset_status): (i64, i64, String) = sqlx::query_as(
            "SELECT accumulated_depreciation_minor,version,status FROM finance_assets WHERE id=$1 AND company_id='company'",
        )
        .bind(&asset_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(accumulated > 0, "DEP156_ACCUMULATED_POSITIVE");
        assert_eq!(asset_version, 3, "DEP156_VERSION_AFTER_DEPRECIATION");
        assert_eq!(asset_status, "in_service", "DEP156_STATUS_AFTER_DEPRECIATION");
        let dep_lines: Vec<(String, i64, i64)> = sqlx::query_as(
            "SELECT account_id,sum(debit_minor)::bigint,sum(credit_minor)::bigint FROM finance_journal_lines WHERE journal_id=$1 GROUP BY account_id ORDER BY account_id",
        )
        .bind(&dep_journal)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(dep_lines.len(), 2, "DEP156_LINES: {dep_lines:?}");
        assert!(
            dep_lines.contains(&(expense.clone(), accumulated, 0)),
            "DEP156_EXPENSE_DEBIT: {dep_lines:?}"
        );
        assert!(
            dep_lines.contains(&(accum.clone(), 0, accumulated)),
            "DEP156_ACCUMULATED_CREDIT: {dep_lines:?}"
        );
        let predated_key = format!("dep156-predated-{run}");
        let predated_body = serde_json::json!({
            "expectedVersion": 3,
            "periodId": "period",
            "entryDate": "2026-01-20",
            "proceeds": "100.00",
            "proceedsAccountId": proceeds_acct.clone(),
            "gainAccountId": gain.clone(),
            "lossAccountId": expense.clone(),
            "evidenceRef": format!("EV-DEP156-PREDATED-{run}")
        })
        .to_string();
        let mut ph = hdrs(&p, "4", Some(&predated_key));
        ph.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, predated) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/assets/financial-assets/{asset_id}/disposals"),
            ph,
            Some(predated_body),
        )
        .await;
        assert_eq!(status, 422, "DEP156_PREDATED_STATUS: {predated}");
        assert_eq!(
            predated["error"]["code"], "ASSET_DISPOSAL_DATE",
            "DEP156_PREDATED_CODE: {predated}"
        );
        assert!(predated.get("data").is_none(), "{predated}");
        let predated_counts: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM finance_asset_disposals WHERE asset_id=$1),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2),(SELECT count(*)::bigint FROM finance_assets WHERE id=$1 AND version=3 AND status='in_service')",
        )
        .bind(&asset_id)
        .bind(&predated_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(predated_counts, (0, 0, 1), "DEP156_PREDATED_LEDGER");
        let prepare_key = format!("dep156-prepare-{run}");
        let disposal_id = format!("asset-disposal-{prepare_key}");
        let prepare_body = serde_json::json!({
            "expectedVersion": 3,
            "periodId": "period",
            "entryDate": "2026-01-31",
            "proceeds": "100.00",
            "proceedsAccountId": proceeds_acct.clone(),
            "gainAccountId": gain.clone(),
            "lossAccountId": expense.clone(),
            "evidenceRef": format!("EV-DEP156-DISP-{run}")
        })
        .to_string();
        let mut ph = hdrs(&p, "4", Some(&prepare_key));
        ph.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, prepared) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/assets/financial-assets/{asset_id}/disposals"),
            ph,
            Some(prepare_body),
        )
        .await;
        assert_eq!(status, 201, "{prepared}");
        assert_eq!(prepared["data"]["id"], disposal_id.as_str(), "{prepared}");
        assert_eq!(prepared["data"]["status"], "draft", "{prepared}");
        assert_eq!(prepared["data"]["version"], 1, "{prepared}");
        let decide_key = format!("dep156-decide-{run}");
        let decide_body = serde_json::json!({
            "expectedVersion": 1,
            "reason": "Depreciation disposal reversal case"
        })
        .to_string();
        let mut dh = deny_reviewer_hdrs(&p, Some(&decide_key));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, decided) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/assets/financial-assets/disposals/{disposal_id}/post"),
            dh,
            Some(decide_body),
        )
        .await;
        assert_eq!(status, 201, "{decided}");
        assert_eq!(decided["data"]["id"], disposal_id.as_str(), "{decided}");
        assert_eq!(decided["data"]["status"], "posted", "{decided}");
        assert_eq!(decided["data"]["version"], 2, "{decided}");
        assert_eq!(decided["data"]["assetVersion"], 4, "{decided}");
        let disp_journal = decided["data"]["journalId"]
            .as_str()
            .expect("disposal journal id")
            .to_owned();
        assert!(!disp_journal.is_empty(), "{decided}");
        let retired_status: String = sqlx::query_scalar(
            "SELECT status FROM finance_assets WHERE id=$1 AND company_id='company'",
        )
        .bind(&asset_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retired_status, "retired", "DEP156_RETIRED");
        let book_minor = 100000 - accumulated;
        let loss_minor = book_minor - 10000;
        assert!(loss_minor > 0, "DEP156_LOSS_POSITIVE");
        let disp_lines: Vec<(String, i64, i64)> = sqlx::query_as(
            "SELECT account_id,sum(debit_minor)::bigint,sum(credit_minor)::bigint FROM finance_journal_lines WHERE journal_id=$1 GROUP BY account_id ORDER BY account_id",
        )
        .bind(&disp_journal)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(disp_lines.len(), 4, "DEP156_DISPOSAL_LINES: {disp_lines:?}");
        assert!(
            disp_lines.contains(&("cash".to_owned(), 0, 100000)),
            "DEP156_COST_CREDIT: {disp_lines:?}"
        );
        assert!(
            disp_lines.contains(&(accum.clone(), accumulated, 0)),
            "DEP156_ACCUMULATED_DEBIT: {disp_lines:?}"
        );
        assert!(
            disp_lines.contains(&(proceeds_acct.clone(), 10000, 0)),
            "DEP156_PROCEEDS_DEBIT: {disp_lines:?}"
        );
        assert!(
            disp_lines.contains(&(expense.clone(), loss_minor, 0)),
            "DEP156_LOSS_DEBIT: {disp_lines:?}"
        );
        assert!(
            !disp_lines.iter().any(|row| row.0 == gain),
            "DEP156_NO_GAIN_LINE: {disp_lines:?}"
        );
        let (status, detail) = call(
            asset_addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={op_id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(
            detail["data"]["finance"]["has_posted_disposal"], true,
            "DEP156_HAS_POSTED_DISPOSAL: {detail}"
        );
        assert_eq!(
            detail["data"]["finance"]["status"], "retired",
            "DEP156_DETAIL_RETIRED: {detail}"
        );
    })
    .await;
}

fn production_depreciate_router(p: &review::Prepared) -> axum::Router {
    let asset_ports_inner = Arc::new(
        erpx_platform_composition::financial_asset_ports::FinancialAssetPorts::new(
            HoldingId::new("h001").unwrap(),
            p.system.scenario.clock.clone(),
            p.system.holdings[0].raw().clone(),
        ),
    );
    let ports =
        Arc::new(
            erpx_finance_server::public::asset_accounting::PgAssetAccountingPorts::new(
                p.system.holdings[0].raw().clone(),
                erpx_finance_server::public::asset_accounting::PgAssetAccountingPortsOptions {
                    authorization: Some(asset_ports_inner.clone()),
                    journal: Some(asset_ports_inner.clone()),
                    money: Some(asset_ports_inner.clone()),
                    policy: Some(asset_ports_inner.clone()),
                    decision: Some(asset_ports_inner.clone()),
                    fixed_now: None,
                },
            ),
        );
    let backend: Arc<
        dyn erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpBackend,
    > = Arc::new(erpx_platform_composition::finance_asset_command::FinanceAssetCommandBackend {
        policy: Arc::new(review::account::fixture::account::policy()),
        scopes: Arc::new(
            erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders,
        ),
        authorizer: p.authorizer.clone(),
        holding: HoldingId::new("h001").unwrap(),
        catalogue: Arc::new(
            erpx_commercial_server::public::purchases::current_package_catalogue().unwrap(),
        ),
        clock: p.system.scenario.clock.clone(),
        purchase_mode: erpx_commercial_server::public::purchases::PackageEnforcementMode::Disabled,
        ports,
    });
    erpx_finance_server::public::finance_asset_command_http::finance_asset_command_http_router(
        vec![
            erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend,
            },
        ],
    )
    .unwrap()
}

async fn dep50_seed_in_service(
    p: &review::Prepared,
    addr: std::net::SocketAddr,
    run: &str,
    tag: &str,
    accum: &str,
    expense: &str,
) -> String {
    let create_key = format!("dep50-{tag}-create-{run}");
    let asset_id = format!("asset-{create_key}");
    let create_body = serde_json::json!({
        "assetNumber": format!("FA-DEP50-{tag}-{run}"),
        "name": "Production Backend Depreciation Asset",
        "accountId": "cash",
        "depreciationAccountId": accum,
        "depreciationExpenseAccountId": expense,
        "currency": "THB",
        "cost": "1200.00",
        "residual": "0",
        "usefulLifeMonths": 3,
        "inServiceDate": "2026-01-15"
    })
    .to_string();
    let mut ch = hdrs(p, "4", Some(&create_key));
    ch.push(("content-type".to_owned(), "application/json".to_owned()));
    let (status, created) = call(
        addr,
        "POST",
        "/api/v1/holdings/acme/assets/financial-assets",
        ch,
        Some(create_body),
    )
    .await;
    assert_eq!(status, 201, "{created}");
    assert_eq!(created["data"]["id"], asset_id.as_str(), "{created}");
    let recognize_key = format!("dep50-{tag}-recognize-{run}");
    let recognize_body = serde_json::json!({
        "expectedVersion": 1,
        "periodId": "period",
        "entryDate": "2026-01-15",
        "offsetAccountId": "sales",
        "evidenceRef": format!("EV-DEP50-{tag}-{run}")
    })
    .to_string();
    let mut rh = deny_reviewer_hdrs(p, Some(&recognize_key));
    rh.push(("content-type".to_owned(), "application/json".to_owned()));
    let (status, recognized) = call(
        addr,
        "POST",
        &format!("/api/v1/holdings/acme/assets/financial-assets/{asset_id}/recognize"),
        rh,
        Some(recognize_body),
    )
    .await;
    assert_eq!(status, 201, "{recognized}");
    assert_eq!(recognized["data"]["version"], 2, "{recognized}");
    asset_id
}

#[tokio::test]
async fn assetcase50_production_depreciation_rollback_retry_replay_and_final_validation() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        panic!("ASSETS_LIVE_DEPRECIATION_PRODUCTION_BACKEND_PG_REQUIRED: ERPX_TEST_ADMIN_URL absent; refusing silent skip");
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let pool = p.system.holdings[0].raw();
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let all_modules = "[\"finance\",\"assets\",\"maintenance\"]";
        let full_perms: [&str; 8] = [
            "finance.read",
            "finance.write",
            "finance.approve",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 2, &full_perms, all_modules, 4).await;
        let accum = format!("accum-dep50-{run}");
        let expense = format!("expense-dep50-{run}");
        sqlx::query(
            "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES($1,'company','chart','101','Accumulated Depreciation','asset',0,0),($2,'company','chart','500','Depreciation Expense','expense',0,0)",
        )
        .bind(&accum)
        .bind(&expense)
        .execute(pool)
        .await
        .unwrap();
        let addr = serve(
            deny_financial_command_router(&p).merge(production_depreciate_router(&p)),
        )
        .await;
        let asset_a = dep50_seed_in_service(&p, addr, &run, "a", &accum, &expense).await;
        let asset_b = dep50_seed_in_service(&p, addr, &run, "b", &accum, &expense).await;
        let dep_key_a = format!("dep50a-depreciate-{run}");
        let dep_path_a = format!("/api/v1/holdings/acme/finance/assets/{asset_a}/depreciate");
        let dep_body_a =
            serde_json::json!({"expectedVersion": 2, "periodId": "period", "entryDate": "2026-01-31"})
                .to_string();
        let source_a = format!("{asset_a}:2026-01");
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql("DROP TABLE IF EXISTS dep50_rb_target; CREATE TABLE dep50_rb_target(command_id text PRIMARY KEY); CREATE FUNCTION dep50_rb() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF EXISTS (SELECT 1 FROM dep50_rb_target WHERE command_id=NEW.command_id) THEN RAISE EXCEPTION 'ASSET_DEPRECIATION_OUTBOX_LATE_FAILURE' USING ERRCODE='23514'; END IF; RETURN NEW; END $$; CREATE TRIGGER dep50_rb_trg BEFORE INSERT ON outbox_events FOR EACH ROW EXECUTE FUNCTION dep50_rb()").execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO dep50_rb_target(command_id) VALUES($1)")
            .bind(&dep_key_a)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut dh = hdrs(&p, "4", Some(&dep_key_a));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, failed_a) = call(addr, "POST", &dep_path_a, dh, Some(dep_body_a.clone())).await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql("DROP TRIGGER dep50_rb_trg ON outbox_events; DROP FUNCTION dep50_rb(); DROP TABLE dep50_rb_target").execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(status, 503, "DEP50_OUTBOX_FAILURE_STATUS: {failed_a}");
        let money_a0: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$1").bind(&source_a).fetch_one(pool).await.unwrap();
        assert_eq!(money_a0, 0, "DEP50_OUTBOX_FAILURE_MONEY");
        let (version_a0, accumulated_a0, status_a0): (i64, i64, String) = sqlx::query_as("SELECT version,accumulated_depreciation_minor,status FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_a).fetch_one(pool).await.unwrap();
        assert_eq!((version_a0, accumulated_a0), (2, 0), "DEP50_OUTBOX_FAILURE_ASSET");
        assert_eq!(status_a0, "in_service", "DEP50_OUTBOX_FAILURE_ASSET_STATUS");
        let ledger_a0: (i64, i64, i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_asset_depreciations WHERE asset_id=$1),(SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$2),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$3),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$3),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$3),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$3)").bind(&asset_a).bind(&source_a).bind(&dep_key_a).fetch_one(pool).await.unwrap();
        assert_eq!(ledger_a0, (0, 0, 0, 0, 0, 0), "DEP50_OUTBOX_FAILURE_LEDGER");
        let mut dh = hdrs(&p, "4", Some(&dep_key_a));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, posted_a) = call(addr, "POST", &dep_path_a, dh, Some(dep_body_a.clone())).await;
        assert_eq!(status, 200, "{posted_a}");
        assert_eq!(posted_a["data"]["status"], "posted", "{posted_a}");
        assert_eq!(posted_a["data"]["version"], 3, "{posted_a}");
        assert_eq!(posted_a["data"]["amount"], "400.00", "{posted_a}");
        assert!(
            !posted_a["data"]["journalId"].as_str().unwrap_or_default().is_empty(),
            "{posted_a}"
        );
        let mut dh = hdrs(&p, "4", Some(&dep_key_a));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_a) = call(addr, "POST", &dep_path_a, dh, Some(dep_body_a)).await;
        assert_eq!(status, 200, "{replayed_a}");
        assert_eq!(replayed_a["data"], posted_a["data"], "{replayed_a}");
        let money_a1: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$1").bind(&source_a).fetch_one(pool).await.unwrap();
        assert_eq!(money_a1, 1, "DEP50_OUTBOX_RETRY_MONEY");
        let ledger_a1: (i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$1),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$1),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$1)").bind(&dep_key_a).fetch_one(pool).await.unwrap();
        assert_eq!(ledger_a1, (1, 1, 1, 1), "DEP50_OUTBOX_RETRY_LEDGER");
        let dep_key_b = format!("dep50b-depreciate-{run}");
        let dep_path_b = format!("/api/v1/holdings/acme/finance/assets/{asset_b}/depreciate");
        let dep_body_b =
            serde_json::json!({"expectedVersion": 2, "periodId": "period", "entryDate": "2026-01-31"})
                .to_string();
        let source_b = format!("{asset_b}:2026-01");
        let disposal_b = format!("asset-disposal-dep50b-{run}");
        let mut tx = pool.begin().await.unwrap();
        let evidence_b = format!("EV-DEP50B-{run}");
        sqlx::raw_sql("DROP TABLE IF EXISTS dep50_fv_target; CREATE TABLE dep50_fv_target(source_id text PRIMARY KEY,disposal_id text NOT NULL,asset_id text NOT NULL,evidence_ref text NOT NULL); CREATE FUNCTION dep50_fv() RETURNS trigger LANGUAGE plpgsql AS $$ DECLARE t record; BEGIN SELECT * INTO t FROM dep50_fv_target; IF NEW.source_type='asset_depreciation' AND NEW.source_id=t.source_id THEN INSERT INTO finance_asset_disposals(id,asset_id,company_id,asset_version,period_id,entry_date,proceeds_minor,proceeds_account_id,gain_account_id,loss_account_id,evidence_ref,status,journal_id,created_by,decided_by,version,created_at,updated_at) VALUES(t.disposal_id,t.asset_id,'company',2,'period','2026-01-31',0,NULL,'cash','cash',t.evidence_ref,'draft',NULL,'fixture-a',NULL,1,0,0); END IF; RETURN NEW; END $$; CREATE TRIGGER dep50_fv_trg BEFORE INSERT ON money_transaction_snapshots FOR EACH ROW EXECUTE FUNCTION dep50_fv()").execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO dep50_fv_target(source_id,disposal_id,asset_id,evidence_ref) VALUES($1,$2,$3,$4)").bind(&source_b).bind(&disposal_b).bind(&asset_b).bind(&evidence_b).execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        let mut dh = hdrs(&p, "4", Some(&dep_key_b));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, failed_b) = call(addr, "POST", &dep_path_b, dh, Some(dep_body_b.clone())).await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql("DROP TRIGGER dep50_fv_trg ON money_transaction_snapshots; DROP FUNCTION dep50_fv(); DROP TABLE dep50_fv_target").execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(status, 409, "DEP50_FINAL_VALIDATION_STATUS: {failed_b}");
        assert_eq!(
            failed_b["error"]["code"], "ASSET_DISPOSAL_PENDING",
            "DEP50_FINAL_VALIDATION_CODE: {failed_b}"
        );
        let money_b0: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$1").bind(&source_b).fetch_one(pool).await.unwrap();
        assert_eq!(money_b0, 0, "DEP50_FINAL_VALIDATION_MONEY");
        let (version_b0, accumulated_b0, status_b0): (i64, i64, String) = sqlx::query_as("SELECT version,accumulated_depreciation_minor,status FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_b).fetch_one(pool).await.unwrap();
        assert_eq!((version_b0, accumulated_b0), (2, 0), "DEP50_FINAL_VALIDATION_ASSET");
        assert_eq!(status_b0, "in_service", "DEP50_FINAL_VALIDATION_ASSET_STATUS");
        let ledger_b0: (i64, i64, i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_asset_depreciations WHERE asset_id=$1),(SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$2),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$3),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$3),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$3),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$3)").bind(&asset_b).bind(&source_b).bind(&dep_key_b).fetch_one(pool).await.unwrap();
        assert_eq!(ledger_b0, (0, 0, 0, 0, 0, 0), "DEP50_FINAL_VALIDATION_LEDGER");
        let disposals_b0: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM finance_asset_disposals WHERE asset_id=$1 AND company_id='company'").bind(&asset_b).fetch_one(pool).await.unwrap();
        assert_eq!(disposals_b0, 0, "DEP50_FINAL_VALIDATION_DISPOSAL_ROLLED_BACK");
        let mut dh = hdrs(&p, "4", Some(&dep_key_b));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, posted_b) = call(addr, "POST", &dep_path_b, dh, Some(dep_body_b.clone())).await;
        assert_eq!(status, 200, "{posted_b}");
        assert_eq!(posted_b["data"]["status"], "posted", "{posted_b}");
        assert_eq!(posted_b["data"]["version"], 3, "{posted_b}");
        assert_eq!(posted_b["data"]["amount"], "400.00", "{posted_b}");
        let mut dh = hdrs(&p, "4", Some(&dep_key_b));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_b) = call(addr, "POST", &dep_path_b, dh, Some(dep_body_b)).await;
        assert_eq!(status, 200, "{replayed_b}");
        assert_eq!(replayed_b["data"], posted_b["data"], "{replayed_b}");
        let money_b1: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$1").bind(&source_b).fetch_one(pool).await.unwrap();
        assert_eq!(money_b1, 1, "DEP50_FINAL_VALIDATION_RETRY_MONEY");
        let receipts_b1: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1").bind(&dep_key_b).fetch_one(pool).await.unwrap();
        assert_eq!(receipts_b1, 1, "DEP50_FINAL_VALIDATION_RETRY_RECEIPT");
    })
    .await;
}

fn adis04_disposal_router(
    p: &review::Prepared,
    purchase_mode: erpx_commercial_server::public::purchases::PackageEnforcementMode,
) -> axum::Router {
    let asset_ports_inner = Arc::new(
        erpx_platform_composition::financial_asset_ports::FinancialAssetPorts::new(
            HoldingId::new("h001").unwrap(),
            p.system.scenario.clock.clone(),
            p.system.holdings[0].raw().clone(),
        ),
    );
    let ports =
        Arc::new(
            erpx_finance_server::public::asset_accounting::PgAssetAccountingPorts::new(
                p.system.holdings[0].raw().clone(),
                erpx_finance_server::public::asset_accounting::PgAssetAccountingPortsOptions {
                    authorization: Some(asset_ports_inner.clone()),
                    journal: Some(asset_ports_inner.clone()),
                    money: Some(asset_ports_inner.clone()),
                    policy: Some(asset_ports_inner.clone()),
                    decision: Some(asset_ports_inner.clone()),
                    fixed_now: None,
                },
            ),
        );
    let backend: Arc<
        dyn erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpBackend,
    > = Arc::new(erpx_platform_composition::finance_asset_command::FinanceAssetCommandBackend {
        policy: Arc::new(review::account::fixture::account::policy()),
        scopes: Arc::new(
            erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders,
        ),
        authorizer: p.authorizer.clone(),
        holding: HoldingId::new("h001").unwrap(),
        catalogue: Arc::new(
            erpx_commercial_server::public::purchases::current_package_catalogue().unwrap(),
        ),
        clock: p.system.scenario.clock.clone(),
        purchase_mode,
        ports,
    });
    erpx_finance_server::public::finance_asset_command_http::finance_asset_command_http_router(
        vec![
            erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend,
            },
        ],
    )
    .unwrap()
}

#[tokio::test]
async fn adis04_production_disposal_retry_replay_both_purchase_modes() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        panic!("ADIS04_PRODUCTION_DISPOSAL_PG_REQUIRED: ERPX_TEST_ADMIN_URL absent; refusing silent skip");
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let pool = p.system.holdings[0].raw();
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let all_modules = "[\"finance\",\"assets\",\"maintenance\"]";
        let full_perms: [&str; 8] = [
            "finance.read",
            "finance.write",
            "finance.approve",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 2, &full_perms, all_modules, 4).await;
        let accum = format!("accum-adis04-{run}");
        let expense = format!("expense-adis04-{run}");
        let gain = format!("gain-adis04-{run}");
        let proceeds_acct = format!("proceeds-adis04-{run}");
        sqlx::query(
            "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES($1,'company','chart','101','Accumulated Depreciation','asset',0,0),($2,'company','chart','500','Disposal Loss','expense',0,0),($3,'company','chart','700','Disposal Gain','other_income',0,0),($4,'company','chart','102','Disposal Proceeds','asset',0,0)",
        )
        .bind(&accum)
        .bind(&expense)
        .bind(&gain)
        .bind(&proceeds_acct)
        .execute(pool)
        .await
        .unwrap();
        let disabled_addr = serve(deny_financial_command_router(&p).merge(adis04_disposal_router(
            &p,
            erpx_commercial_server::public::purchases::PackageEnforcementMode::Disabled,
        )))
        .await;
        let asset_a = dep50_seed_in_service(&p, disabled_addr, &run, "adis04a", &accum, &expense).await;
        let predated_a_key = format!("adis04a-predated-{run}");
        let predated_a_body = serde_json::json!({
            "expectedVersion": 2,
            "periodId": "period",
            "entryDate": "2026-01-01",
            "proceeds": "100.00",
            "proceedsAccountId": proceeds_acct.clone(),
            "gainAccountId": gain.clone(),
            "lossAccountId": expense.clone(),
            "evidenceRef": format!("EV-ADIS04-PREDATED-A-{run}")
        })
        .to_string();
        let mut ph_a = hdrs(&p, "4", Some(&predated_a_key));
        ph_a.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, predated_a) = call(
            disabled_addr,
            "POST",
            &format!("/api/v1/holdings/acme/finance/assets/{asset_a}/disposals"),
            ph_a,
            Some(predated_a_body),
        )
        .await;
        assert_eq!(status, 422, "ADIS04_PREDATED_A_STATUS: {predated_a}");
        assert_eq!(
            predated_a["error"]["code"], "ASSET_DISPOSAL_DATE",
            "ADIS04_PREDATED_A_CODE: {predated_a}"
        );
        assert!(predated_a.get("data").is_none(), "{predated_a}");
        let predated_a_counts: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM finance_asset_disposals WHERE asset_id=$1),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2),(SELECT count(*)::bigint FROM finance_assets WHERE id=$1 AND company_id='company' AND version=2 AND status='in_service')",
        )
        .bind(&asset_a)
        .bind(&predated_a_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(predated_a_counts, (0, 0, 1), "ADIS04_PREDATED_A_LEDGER");

        let prepare_a_key = format!("adis04a-prepare-{run}");
        let disposal_a_id = format!("asset-disposal-{prepare_a_key}");
        let prepare_a_body = serde_json::json!({
            "expectedVersion": 2,
            "periodId": "period",
            "entryDate": "2026-01-31",
            "proceeds": "100.00",
            "proceedsAccountId": proceeds_acct.clone(),
            "gainAccountId": gain.clone(),
            "lossAccountId": expense.clone(),
            "evidenceRef": format!("EV-ADIS04-A-{run}")
        })
        .to_string();
        let prepare_a_path = format!("/api/v1/holdings/acme/finance/assets/{asset_a}/disposals");
        let mut pah_a = hdrs(&p, "4", Some(&prepare_a_key));
        pah_a.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, prepared_a) = call(disabled_addr, "POST", &prepare_a_path, pah_a, Some(prepare_a_body.clone())).await;
        assert_eq!(status, 201, "{prepared_a}");
        assert_eq!(prepared_a["data"]["id"], disposal_a_id.as_str(), "{prepared_a}");
        assert_eq!(prepared_a["data"]["assetId"], asset_a.as_str(), "{prepared_a}");
        assert_eq!(prepared_a["data"]["status"], "draft", "{prepared_a}");
        assert_eq!(prepared_a["data"]["version"], 1, "{prepared_a}");
        let mut pah_a = hdrs(&p, "4", Some(&prepare_a_key));
        pah_a.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_prepare_a) = call(disabled_addr, "POST", &prepare_a_path, pah_a, Some(prepare_a_body.clone())).await;
        assert_eq!(status, 201, "{replayed_prepare_a}");
        assert_eq!(replayed_prepare_a["data"], prepared_a["data"], "{replayed_prepare_a}");
        let disposals_a: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM finance_asset_disposals WHERE asset_id=$1").bind(&asset_a).fetch_one(pool).await.unwrap();
        assert_eq!(disposals_a, 1, "ADIS04_PREPARE_A_REPLAY_SINGLE");
        let cancel_a_key = format!("adis04a-cancel-{run}");
        let cancel_a_body = serde_json::json!({"expectedVersion": 1, "reason": "Superseded draft"}).to_string();
        let cancel_a_path = format!("/api/v1/holdings/acme/finance/asset-disposals/{disposal_a_id}/cancel");
        let mut cah_a = hdrs(&p, "4", Some(&cancel_a_key));
        cah_a.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, cancelled_a) = call(disabled_addr, "POST", &cancel_a_path, cah_a, Some(cancel_a_body.clone())).await;
        assert_eq!(status, 200, "{cancelled_a}");
        assert_eq!(cancelled_a["data"]["id"], disposal_a_id.as_str(), "{cancelled_a}");
        assert_eq!(cancelled_a["data"]["status"], "cancelled", "{cancelled_a}");
        assert_eq!(cancelled_a["data"]["version"], 2, "{cancelled_a}");
        assert_eq!(cancelled_a["data"]["assetVersion"], 2, "{cancelled_a}");
        assert!(cancelled_a["data"]["journalId"].is_null(), "{cancelled_a}");
        let mut cah_a = hdrs(&p, "4", Some(&cancel_a_key));
        cah_a.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_cancel_a) = call(disabled_addr, "POST", &cancel_a_path, cah_a, Some(cancel_a_body.clone())).await;
        assert_eq!(status, 200, "{replayed_cancel_a}");
        assert_eq!(replayed_cancel_a["data"], cancelled_a["data"], "{replayed_cancel_a}");
        let (asset_a_status, asset_a_version): (String, i64) = sqlx::query_as("SELECT status,version FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_a).fetch_one(pool).await.unwrap();
        assert_eq!((asset_a_status.as_str(), asset_a_version), ("in_service", 2), "ADIS04_CANCEL_A_ASSET_UNCHANGED");
        let asset_b = dep50_seed_in_service(&p, disabled_addr, &run, "adis04b", &accum, &expense).await;
        let prepare_b_key = format!("adis04b-prepare-{run}");
        let disposal_b_id = format!("asset-disposal-{prepare_b_key}");
        let prepare_b_body = serde_json::json!({
            "expectedVersion": 2,
            "periodId": "period",
            "entryDate": "2026-01-31",
            "proceeds": "100.00",
            "proceedsAccountId": proceeds_acct.clone(),
            "gainAccountId": gain.clone(),
            "lossAccountId": expense.clone(),
            "evidenceRef": format!("EV-ADIS04-B-{run}")
        })
        .to_string();
        let mut pbh_b = hdrs(&p, "4", Some(&prepare_b_key));
        pbh_b.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, prepared_b) = call(
            disabled_addr,
            "POST",
            &format!("/api/v1/holdings/acme/finance/assets/{asset_b}/disposals"),
            pbh_b,
            Some(prepare_b_body),
        )
        .await;
        assert_eq!(status, 201, "{prepared_b}");
        assert_eq!(prepared_b["data"]["id"], disposal_b_id.as_str(), "{prepared_b}");
        assert_eq!(prepared_b["data"]["status"], "draft", "{prepared_b}");
        let post_b_key = format!("adis04b-post-{run}");
        let post_b_body = serde_json::json!({"expectedVersion": 1, "reason": "Production disposal posting"}).to_string();
        let post_b_path = format!("/api/v1/holdings/acme/finance/asset-disposals/{disposal_b_id}/post");
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql("DROP TABLE IF EXISTS adis04_rb_target; CREATE TABLE adis04_rb_target(command_id text PRIMARY KEY); CREATE FUNCTION adis04_rb() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF EXISTS (SELECT 1 FROM adis04_rb_target WHERE command_id=NEW.command_id) THEN RAISE EXCEPTION 'ASSET_DISPOSAL_OUTBOX_LATE_FAILURE' USING ERRCODE='23514'; END IF; RETURN NEW; END $$; CREATE TRIGGER adis04_rb_trg BEFORE INSERT ON outbox_events FOR EACH ROW EXECUTE FUNCTION adis04_rb()").execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO adis04_rb_target(command_id) VALUES($1)").bind(&post_b_key).execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        let mut pbpost_h = deny_reviewer_hdrs(&p, Some(&post_b_key));
        pbpost_h.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, failed_b) = call(disabled_addr, "POST", &post_b_path, pbpost_h, Some(post_b_body.clone())).await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql("DROP TRIGGER adis04_rb_trg ON outbox_events; DROP FUNCTION adis04_rb(); DROP TABLE adis04_rb_target").execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(status, 503, "ADIS04_POST_B_OUTBOX_FAILURE_STATUS: {failed_b}");
        let failed_b_ledger: (i64, i64, i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_disposal' AND source_id=$1),(SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_disposal' AND source_id=$1),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$2),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$2),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$2)").bind(&disposal_b_id).bind(&post_b_key).fetch_one(pool).await.unwrap();
        assert_eq!(failed_b_ledger, (0, 0, 0, 0, 0, 0), "ADIS04_POST_B_OUTBOX_FAILURE_LEDGER");
        let (disposal_b_status, disposal_b_version, asset_b_status, asset_b_version): (String, i64, String, i64) = sqlx::query_as("SELECT d.status,d.version,a.status,a.version FROM finance_asset_disposals d JOIN finance_assets a ON a.id=d.asset_id WHERE d.id=$1").bind(&disposal_b_id).fetch_one(pool).await.unwrap();
        assert_eq!((disposal_b_status.as_str(), disposal_b_version), ("draft", 1), "ADIS04_POST_B_FAILURE_DISPOSAL");
        assert_eq!((asset_b_status.as_str(), asset_b_version), ("in_service", 2), "ADIS04_POST_B_FAILURE_ASSET");
        let mut pbpost_h = deny_reviewer_hdrs(&p, Some(&post_b_key));
        pbpost_h.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, posted_b) = call(disabled_addr, "POST", &post_b_path, pbpost_h, Some(post_b_body.clone())).await;
        assert_eq!(status, 200, "{posted_b}");
        assert_eq!(posted_b["data"]["id"], disposal_b_id.as_str(), "{posted_b}");
        assert_eq!(posted_b["data"]["status"], "posted", "{posted_b}");
        assert_eq!(posted_b["data"]["version"], 2, "{posted_b}");
        assert_eq!(posted_b["data"]["assetVersion"], 3, "{posted_b}");
        let disp_b_journal = posted_b["data"]["journalId"].as_str().expect("adis04 disposal journal id").to_owned();
        assert!(!disp_b_journal.is_empty(), "{posted_b}");
        let mut pbpost_h = deny_reviewer_hdrs(&p, Some(&post_b_key));
        pbpost_h.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_post_b) = call(disabled_addr, "POST", &post_b_path, pbpost_h, Some(post_b_body.clone())).await;
        assert_eq!(status, 200, "{replayed_post_b}");
        assert_eq!(replayed_post_b["data"], posted_b["data"], "{replayed_post_b}");
        let disp_b_lines: Vec<(String, i64, i64)> = sqlx::query_as("SELECT account_id,sum(debit_minor)::bigint,sum(credit_minor)::bigint FROM finance_journal_lines WHERE journal_id=$1 GROUP BY account_id ORDER BY account_id").bind(&disp_b_journal).fetch_all(pool).await.unwrap();
        assert_eq!(disp_b_lines.len(), 3, "ADIS04_POST_B_LINES: {disp_b_lines:?}");
        assert!(disp_b_lines.contains(&("cash".to_owned(), 0, 120000)), "ADIS04_POST_B_COST_CREDIT: {disp_b_lines:?}");
        assert!(disp_b_lines.contains(&(proceeds_acct.clone(), 10000, 0)), "ADIS04_POST_B_PROCEEDS_DEBIT: {disp_b_lines:?}");
        assert!(disp_b_lines.contains(&(expense.clone(), 110000, 0)), "ADIS04_POST_B_LOSS_DEBIT: {disp_b_lines:?}");
        assert!(!disp_b_lines.iter().any(|row| row.0 == gain), "ADIS04_POST_B_NO_GAIN_LINE: {disp_b_lines:?}");
        let (retired_b_status, retired_b_version): (String, i64) = sqlx::query_as("SELECT status,version FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_b).fetch_one(pool).await.unwrap();
        assert_eq!((retired_b_status.as_str(), retired_b_version), ("retired", 3), "ADIS04_POST_B_RETIRED");
        let posted_b_counts: (i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_disposal' AND source_id=$1),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2)").bind(&disposal_b_id).bind(&post_b_key).fetch_one(pool).await.unwrap();
        assert_eq!(posted_b_counts, (1, 1), "ADIS04_POST_B_RETRY_ONCE");
        let enforced_addr = serve(deny_financial_command_router(&p).merge(adis04_disposal_router(
            &p,
            erpx_commercial_server::public::purchases::PackageEnforcementMode::Enforced,
        )))
        .await;
        let asset_c = dep50_seed_in_service(&p, enforced_addr, &run, "adis04c", &accum, &expense).await;
        let asset_d = dep50_seed_in_service(&p, enforced_addr, &run, "adis04d", &accum, &expense).await;
        deny_seed_purchase(&p, &run).await;
        let predated_c_key = format!("adis04c-predated-{run}");
        let predated_c_body = serde_json::json!({
            "expectedVersion": 2,
            "periodId": "period",
            "entryDate": "2026-01-01",
            "proceeds": "100.00",
            "proceedsAccountId": proceeds_acct.clone(),
            "gainAccountId": gain.clone(),
            "lossAccountId": expense.clone(),
            "evidenceRef": format!("EV-ADIS04-PREDATED-C-{run}")
        })
        .to_string();
        let mut ph_c = hdrs(&p, "4", Some(&predated_c_key));
        ph_c.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, predated_c) = call(
            enforced_addr,
            "POST",
            &format!("/api/v1/holdings/acme/finance/assets/{asset_c}/disposals"),
            ph_c,
            Some(predated_c_body),
        )
        .await;
        assert_eq!(status, 422, "ADIS04_PREDATED_C_ENFORCED_STATUS: {predated_c}");
        assert_eq!(
            predated_c["error"]["code"], "ASSET_DISPOSAL_DATE",
            "ADIS04_PREDATED_C_ENFORCED_CODE: {predated_c}"
        );
        let predated_c_counts: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM finance_asset_disposals WHERE asset_id=$1),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2)",
        )
        .bind(&asset_c)
        .bind(&predated_c_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(predated_c_counts, (0, 0), "ADIS04_PREDATED_C_ENFORCED_LEDGER");
        let prepare_c_key = format!("adis04c-prepare-{run}");
        let disposal_c_id = format!("asset-disposal-{prepare_c_key}");
        let prepare_c_body = serde_json::json!({
            "expectedVersion": 2,
            "periodId": "period",
            "entryDate": "2026-01-31",
            "proceeds": "100.00",
            "proceedsAccountId": proceeds_acct.clone(),
            "gainAccountId": gain.clone(),
            "lossAccountId": expense.clone(),
            "evidenceRef": format!("EV-ADIS04-C-{run}")
        })
        .to_string();
        let prepare_c_path = format!("/api/v1/holdings/acme/finance/assets/{asset_c}/disposals");
        let mut pah_c = hdrs(&p, "4", Some(&prepare_c_key));
        pah_c.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, prepared_c) = call(enforced_addr, "POST", &prepare_c_path, pah_c, Some(prepare_c_body.clone())).await;
        assert_eq!(status, 201, "{prepared_c}");
        assert_eq!(prepared_c["data"]["id"], disposal_c_id.as_str(), "{prepared_c}");
        assert_eq!(prepared_c["data"]["status"], "draft", "{prepared_c}");
        let mut pah_c = hdrs(&p, "4", Some(&prepare_c_key));
        pah_c.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_prepare_c) = call(enforced_addr, "POST", &prepare_c_path, pah_c, Some(prepare_c_body.clone())).await;
        assert_eq!(status, 201, "{replayed_prepare_c}");
        assert_eq!(replayed_prepare_c["data"], prepared_c["data"], "{replayed_prepare_c}");
        let disposals_c: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM finance_asset_disposals WHERE asset_id=$1").bind(&asset_c).fetch_one(pool).await.unwrap();
        assert_eq!(disposals_c, 1, "ADIS04_PREPARE_C_REPLAY_SINGLE_ENFORCED");
        let cancel_c_key = format!("adis04c-cancel-{run}");
        let cancel_c_body = serde_json::json!({"expectedVersion": 1, "reason": "Superseded draft"}).to_string();
        let cancel_c_path = format!("/api/v1/holdings/acme/finance/asset-disposals/{disposal_c_id}/cancel");
        let mut cah_c = hdrs(&p, "4", Some(&cancel_c_key));
        cah_c.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, cancelled_c) = call(enforced_addr, "POST", &cancel_c_path, cah_c, Some(cancel_c_body.clone())).await;
        assert_eq!(status, 200, "{cancelled_c}");
        assert_eq!(cancelled_c["data"]["status"], "cancelled", "{cancelled_c}");
        assert_eq!(cancelled_c["data"]["assetVersion"], 2, "{cancelled_c}");
        let mut cah_c = hdrs(&p, "4", Some(&cancel_c_key));
        cah_c.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_cancel_c) = call(enforced_addr, "POST", &cancel_c_path, cah_c, Some(cancel_c_body.clone())).await;
        assert_eq!(status, 200, "{replayed_cancel_c}");
        assert_eq!(replayed_cancel_c["data"], cancelled_c["data"], "{replayed_cancel_c}");
        let prepare_d_key = format!("adis04d-prepare-{run}");
        let disposal_d_id = format!("asset-disposal-{prepare_d_key}");
        let prepare_d_body = serde_json::json!({
            "expectedVersion": 2,
            "periodId": "period",
            "entryDate": "2026-01-31",
            "proceeds": "100.00",
            "proceedsAccountId": proceeds_acct.clone(),
            "gainAccountId": gain.clone(),
            "lossAccountId": expense.clone(),
            "evidenceRef": format!("EV-ADIS04-D-{run}")
        })
        .to_string();
        let mut pah_d = hdrs(&p, "4", Some(&prepare_d_key));
        pah_d.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, prepared_d) = call(
            enforced_addr,
            "POST",
            &format!("/api/v1/holdings/acme/finance/assets/{asset_d}/disposals"),
            pah_d,
            Some(prepare_d_body),
        )
        .await;
        assert_eq!(status, 201, "{prepared_d}");
        assert_eq!(prepared_d["data"]["id"], disposal_d_id.as_str(), "{prepared_d}");
        let post_d_key = format!("adis04d-post-{run}");
        let post_d_body = serde_json::json!({"expectedVersion": 1, "reason": "Production disposal posting"}).to_string();
        let post_d_path = format!("/api/v1/holdings/acme/finance/asset-disposals/{disposal_d_id}/post");
        let mut pdpost_h = deny_reviewer_hdrs(&p, Some(&post_d_key));
        pdpost_h.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, posted_d) = call(enforced_addr, "POST", &post_d_path, pdpost_h, Some(post_d_body.clone())).await;
        assert_eq!(status, 200, "{posted_d}");
        assert_eq!(posted_d["data"]["status"], "posted", "{posted_d}");
        assert_eq!(posted_d["data"]["version"], 2, "{posted_d}");
        assert_eq!(posted_d["data"]["assetVersion"], 3, "{posted_d}");
        assert!(!posted_d["data"]["journalId"].as_str().unwrap_or_default().is_empty(), "{posted_d}");
        let mut pdpost_h = deny_reviewer_hdrs(&p, Some(&post_d_key));
        pdpost_h.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_post_d) = call(enforced_addr, "POST", &post_d_path, pdpost_h, Some(post_d_body.clone())).await;
        assert_eq!(status, 200, "{replayed_post_d}");
        assert_eq!(replayed_post_d["data"], posted_d["data"], "{replayed_post_d}");
        let (asset_d_status, asset_d_version): (String, i64) = sqlx::query_as("SELECT status,version FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_d).fetch_one(pool).await.unwrap();
        assert_eq!((asset_d_status.as_str(), asset_d_version), ("retired", 3), "ADIS04_POST_D_ENFORCED_RETIRED");
        let posted_d_counts: (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_disposal' AND source_id=$1),(SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_disposal' AND source_id=$1),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2)").bind(&disposal_d_id).bind(&post_d_key).fetch_one(pool).await.unwrap();
        assert_eq!(posted_d_counts, (1, 1, 1), "ADIS04_POST_D_ENFORCED_ONCE");
    })
    .await;
}

fn aenf13_depreciate_router(
    p: &review::Prepared,
    purchase_mode: erpx_commercial_server::public::purchases::PackageEnforcementMode,
) -> axum::Router {
    let asset_ports_inner = Arc::new(
        erpx_platform_composition::financial_asset_ports::FinancialAssetPorts::new(
            HoldingId::new("h001").unwrap(),
            p.system.scenario.clock.clone(),
            p.system.holdings[0].raw().clone(),
        ),
    );
    let ports =
        Arc::new(
            erpx_finance_server::public::asset_accounting::PgAssetAccountingPorts::new(
                p.system.holdings[0].raw().clone(),
                erpx_finance_server::public::asset_accounting::PgAssetAccountingPortsOptions {
                    authorization: Some(asset_ports_inner.clone()),
                    journal: Some(asset_ports_inner.clone()),
                    money: Some(asset_ports_inner.clone()),
                    policy: Some(asset_ports_inner.clone()),
                    decision: Some(asset_ports_inner.clone()),
                    fixed_now: None,
                },
            ),
        );
    let backend: Arc<
        dyn erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpBackend,
    > = Arc::new(erpx_platform_composition::finance_asset_command::FinanceAssetCommandBackend {
        policy: Arc::new(review::account::fixture::account::policy()),
        scopes: Arc::new(
            erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders,
        ),
        authorizer: p.authorizer.clone(),
        holding: HoldingId::new("h001").unwrap(),
        catalogue: Arc::new(
            erpx_commercial_server::public::purchases::current_package_catalogue().unwrap(),
        ),
        clock: p.system.scenario.clock.clone(),
        purchase_mode,
        ports,
    });
    erpx_finance_server::public::finance_asset_command_http::finance_asset_command_http_router(
        vec![
            erpx_finance_server::public::finance_asset_command_http::FinanceAssetCommandHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend,
            },
        ],
    )
    .unwrap()
}

#[tokio::test]
async fn aenf13_production_depreciation_enforced_denied_then_rollback_retry_replay() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        panic!("AENF13_PRODUCTION_DEPRECIATION_ENFORCED_PG_REQUIRED: ERPX_TEST_ADMIN_URL absent; refusing silent skip");
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let pool = p.system.holdings[0].raw();
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let all_modules = "[\"finance\",\"assets\",\"maintenance\"]";
        let full_perms: [&str; 8] = [
            "finance.read",
            "finance.write",
            "finance.approve",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 2, &full_perms, all_modules, 4).await;
        let accum = format!("accum-aenf13-{run}");
        let expense = format!("expense-aenf13-{run}");
        sqlx::query(
            "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES($1,'company','chart','101','Accumulated Depreciation','asset',0,0),($2,'company','chart','500','Depreciation Expense','expense',0,0)",
        )
        .bind(&accum)
        .bind(&expense)
        .execute(pool)
        .await
        .unwrap();
        let enforced_addr = serve(deny_financial_command_router(&p).merge(aenf13_depreciate_router(
            &p,
            erpx_commercial_server::public::purchases::PackageEnforcementMode::Enforced,
        )))
        .await;
        let asset_a = dep50_seed_in_service(&p, enforced_addr, &run, "aenf13a", &accum, &expense).await;
        let asset_b = dep50_seed_in_service(&p, enforced_addr, &run, "aenf13b", &accum, &expense).await;
        let dep_key_a = format!("aenf13a-depreciate-{run}");
        let dep_path_a = format!("/api/v1/holdings/acme/finance/assets/{asset_a}/depreciate");
        let dep_body_a =
            serde_json::json!({"expectedVersion": 2, "periodId": "period", "entryDate": "2026-01-31"})
                .to_string();
        let source_a = format!("{asset_a}:2026-01");
        let mut dh = hdrs(&p, "4", Some(&dep_key_a));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied_a) = call(enforced_addr, "POST", &dep_path_a, dh, Some(dep_body_a.clone())).await;
        assert_eq!(status, 403, "AENF13_ENFORCED_DENIED_STATUS: {denied_a}");
        assert_eq!(
            denied_a["error"]["code"], "PACKAGE_REQUIRED",
            "AENF13_ENFORCED_DENIED_CODE: {denied_a}"
        );
        let money_a0: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$1").bind(&source_a).fetch_one(pool).await.unwrap();
        assert_eq!(money_a0, 0, "AENF13_ENFORCED_DENIED_MONEY");
        let (version_a0, accumulated_a0, status_a0): (i64, i64, String) = sqlx::query_as("SELECT version,accumulated_depreciation_minor,status FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_a).fetch_one(pool).await.unwrap();
        assert_eq!((version_a0, accumulated_a0), (2, 0), "AENF13_ENFORCED_DENIED_ASSET");
        assert_eq!(status_a0, "in_service", "AENF13_ENFORCED_DENIED_ASSET_STATUS");
        let ledger_a0: (i64, i64, i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_asset_depreciations WHERE asset_id=$1),(SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$2),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$3),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$3),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$3),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$3)").bind(&asset_a).bind(&source_a).bind(&dep_key_a).fetch_one(pool).await.unwrap();
        assert_eq!(ledger_a0, (0, 0, 0, 0, 0, 0), "AENF13_ENFORCED_DENIED_LEDGER");
        review::grant(&p.pool, p.system.scenario.clock.now().get()).await;
        let finance_grant: (i64, String, i64) = sqlx::query_as("SELECT count(*)::bigint,coalesce(max(state),'absent'),coalesce(max(package_version),0)::bigint FROM company_package_grants WHERE company_id='company' AND package_id='finance'").fetch_one(pool).await.unwrap();
        assert_eq!(finance_grant, (1, "active".to_owned(), 1), "AENF13_ENFORCED_FINANCE_GRANT");
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql("DROP TABLE IF EXISTS aenf13_rb_target; CREATE TABLE aenf13_rb_target(command_id text PRIMARY KEY); CREATE FUNCTION aenf13_rb() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF EXISTS (SELECT 1 FROM aenf13_rb_target WHERE command_id=NEW.command_id) THEN RAISE EXCEPTION 'ASSET_DEPRECIATION_OUTBOX_LATE_FAILURE' USING ERRCODE='23514'; END IF; RETURN NEW; END $$; CREATE TRIGGER aenf13_rb_trg BEFORE INSERT ON outbox_events FOR EACH ROW EXECUTE FUNCTION aenf13_rb()").execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO aenf13_rb_target(command_id) VALUES($1)")
            .bind(&dep_key_a)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut dh = hdrs(&p, "4", Some(&dep_key_a));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, failed_a) = call(enforced_addr, "POST", &dep_path_a, dh, Some(dep_body_a.clone())).await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql("DROP TRIGGER aenf13_rb_trg ON outbox_events; DROP FUNCTION aenf13_rb(); DROP TABLE aenf13_rb_target").execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(status, 503, "AENF13_ENFORCED_OUTBOX_FAILURE_STATUS: {failed_a}");
        let money_a1: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$1").bind(&source_a).fetch_one(pool).await.unwrap();
        assert_eq!(money_a1, 0, "AENF13_ENFORCED_OUTBOX_FAILURE_MONEY");
        let (version_a1, accumulated_a1, status_a1): (i64, i64, String) = sqlx::query_as("SELECT version,accumulated_depreciation_minor,status FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_a).fetch_one(pool).await.unwrap();
        assert_eq!((version_a1, accumulated_a1), (2, 0), "AENF13_ENFORCED_OUTBOX_FAILURE_ASSET");
        assert_eq!(status_a1, "in_service", "AENF13_ENFORCED_OUTBOX_FAILURE_ASSET_STATUS");
        let ledger_a1: (i64, i64, i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_asset_depreciations WHERE asset_id=$1),(SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$2),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$3),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$3),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$3),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$3)").bind(&asset_a).bind(&source_a).bind(&dep_key_a).fetch_one(pool).await.unwrap();
        assert_eq!(ledger_a1, (0, 0, 0, 0, 0, 0), "AENF13_ENFORCED_OUTBOX_FAILURE_LEDGER");
        let mut dh = hdrs(&p, "4", Some(&dep_key_a));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, posted_a) = call(enforced_addr, "POST", &dep_path_a, dh, Some(dep_body_a.clone())).await;
        assert_eq!(status, 200, "{posted_a}");
        assert_eq!(posted_a["data"]["status"], "posted", "{posted_a}");
        assert_eq!(posted_a["data"]["version"], 3, "{posted_a}");
        assert_eq!(posted_a["data"]["amount"], "400.00", "{posted_a}");
        assert!(
            !posted_a["data"]["journalId"].as_str().unwrap_or_default().is_empty(),
            "{posted_a}"
        );
        let mut dh = hdrs(&p, "4", Some(&dep_key_a));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_a) = call(enforced_addr, "POST", &dep_path_a, dh, Some(dep_body_a)).await;
        assert_eq!(status, 200, "{replayed_a}");
        assert_eq!(replayed_a["data"], posted_a["data"], "{replayed_a}");
        let money_a2: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$1").bind(&source_a).fetch_one(pool).await.unwrap();
        assert_eq!(money_a2, 1, "AENF13_ENFORCED_OUTBOX_RETRY_MONEY");
        let ledger_a2: (i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$1),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$1),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$1)").bind(&dep_key_a).fetch_one(pool).await.unwrap();
        assert_eq!(ledger_a2, (1, 1, 1, 1), "AENF13_ENFORCED_OUTBOX_RETRY_LEDGER");
        let dep_key_b = format!("aenf13b-depreciate-{run}");
        let dep_path_b = format!("/api/v1/holdings/acme/finance/assets/{asset_b}/depreciate");
        let dep_body_b =
            serde_json::json!({"expectedVersion": 2, "periodId": "period", "entryDate": "2026-01-31"})
                .to_string();
        let source_b = format!("{asset_b}:2026-01");
        let disposal_b = format!("asset-disposal-aenf13b-{run}");
        let mut tx = pool.begin().await.unwrap();
        let evidence_b = format!("EV-AENF13B-{run}");
        sqlx::raw_sql("DROP TABLE IF EXISTS aenf13_fv_target; CREATE TABLE aenf13_fv_target(source_id text PRIMARY KEY,disposal_id text NOT NULL,asset_id text NOT NULL,evidence_ref text NOT NULL); CREATE FUNCTION aenf13_fv() RETURNS trigger LANGUAGE plpgsql AS $$ DECLARE t record; BEGIN SELECT * INTO t FROM aenf13_fv_target; IF NEW.source_type='asset_depreciation' AND NEW.source_id=t.source_id THEN INSERT INTO finance_asset_disposals(id,asset_id,company_id,asset_version,period_id,entry_date,proceeds_minor,proceeds_account_id,gain_account_id,loss_account_id,evidence_ref,status,journal_id,created_by,decided_by,version,created_at,updated_at) VALUES(t.disposal_id,t.asset_id,'company',2,'period','2026-01-31',0,NULL,'cash','cash',t.evidence_ref,'draft',NULL,'fixture-a',NULL,1,0,0); END IF; RETURN NEW; END $$; CREATE TRIGGER aenf13_fv_trg BEFORE INSERT ON money_transaction_snapshots FOR EACH ROW EXECUTE FUNCTION aenf13_fv()").execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO aenf13_fv_target(source_id,disposal_id,asset_id,evidence_ref) VALUES($1,$2,$3,$4)").bind(&source_b).bind(&disposal_b).bind(&asset_b).bind(&evidence_b).execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        let mut dh = hdrs(&p, "4", Some(&dep_key_b));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, failed_b) = call(enforced_addr, "POST", &dep_path_b, dh, Some(dep_body_b.clone())).await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql("DROP TRIGGER aenf13_fv_trg ON money_transaction_snapshots; DROP FUNCTION aenf13_fv(); DROP TABLE aenf13_fv_target").execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(status, 409, "AENF13_ENFORCED_FINAL_VALIDATION_STATUS: {failed_b}");
        assert_eq!(
            failed_b["error"]["code"], "ASSET_DISPOSAL_PENDING",
            "AENF13_ENFORCED_FINAL_VALIDATION_CODE: {failed_b}"
        );
        let money_b0: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$1").bind(&source_b).fetch_one(pool).await.unwrap();
        assert_eq!(money_b0, 0, "AENF13_ENFORCED_FINAL_VALIDATION_MONEY");
        let (version_b0, accumulated_b0, status_b0): (i64, i64, String) = sqlx::query_as("SELECT version,accumulated_depreciation_minor,status FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_b).fetch_one(pool).await.unwrap();
        assert_eq!((version_b0, accumulated_b0), (2, 0), "AENF13_ENFORCED_FINAL_VALIDATION_ASSET");
        assert_eq!(status_b0, "in_service", "AENF13_ENFORCED_FINAL_VALIDATION_ASSET_STATUS");
        let ledger_b0: (i64, i64, i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_asset_depreciations WHERE asset_id=$1),(SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$2),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$3),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$3),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$3),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$3)").bind(&asset_b).bind(&source_b).bind(&dep_key_b).fetch_one(pool).await.unwrap();
        assert_eq!(ledger_b0, (0, 0, 0, 0, 0, 0), "AENF13_ENFORCED_FINAL_VALIDATION_LEDGER");
        let disposals_b0: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM finance_asset_disposals WHERE asset_id=$1 AND company_id='company'").bind(&asset_b).fetch_one(pool).await.unwrap();
        assert_eq!(disposals_b0, 0, "AENF13_ENFORCED_FINAL_VALIDATION_DISPOSAL_ROLLED_BACK");
        let mut dh = hdrs(&p, "4", Some(&dep_key_b));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, posted_b) = call(enforced_addr, "POST", &dep_path_b, dh, Some(dep_body_b.clone())).await;
        assert_eq!(status, 200, "{posted_b}");
        assert_eq!(posted_b["data"]["status"], "posted", "{posted_b}");
        assert_eq!(posted_b["data"]["version"], 3, "{posted_b}");
        assert_eq!(posted_b["data"]["amount"], "400.00", "{posted_b}");
        let mut dh = hdrs(&p, "4", Some(&dep_key_b));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_b) = call(enforced_addr, "POST", &dep_path_b, dh, Some(dep_body_b)).await;
        assert_eq!(status, 200, "{replayed_b}");
        assert_eq!(replayed_b["data"], posted_b["data"], "{replayed_b}");
        let money_b1: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$1").bind(&source_b).fetch_one(pool).await.unwrap();
        assert_eq!(money_b1, 1, "AENF13_ENFORCED_FINAL_VALIDATION_RETRY_MONEY");
        let receipts_b1: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1").bind(&dep_key_b).fetch_one(pool).await.unwrap();
        assert_eq!(receipts_b1, 1, "AENF13_ENFORCED_FINAL_VALIDATION_RETRY_RECEIPT");
    })
    .await;
}

fn alife26_create_body(run: &str, tag: &str, accum: &str, expense: &str, cost: &str) -> String {
    serde_json::json!({
        "assetNumber": format!("FA-ALIFE26-{tag}-{run}"),
        "name": "Registered Lifecycle Asset",
        "accountId": "cash",
        "depreciationAccountId": accum,
        "depreciationExpenseAccountId": expense,
        "currency": "THB",
        "cost": cost,
        "residual": "0",
        "usefulLifeMonths": 12,
        "inServiceDate": "2026-01-15"
    })
    .to_string()
}

#[tokio::test]
async fn registered_asset_lifecycle_transaction_integrity() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        panic!("ALIFE26_REGISTERED_LIFECYCLE_PG_REQUIRED: ERPX_TEST_ADMIN_URL absent; refusing silent skip");
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let pool = p.system.holdings[0].raw();
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let all_modules = "[\"finance\",\"assets\",\"maintenance\"]";
        let full_perms: [&str; 8] = [
            "finance.read",
            "finance.write",
            "finance.approve",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 2, &full_perms, all_modules, 4).await;
        let accum = format!("accum-alife26-{run}");
        let expense = format!("expense-alife26-{run}");
        sqlx::query(
            "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES($1,'company','chart','101','Accumulated Depreciation','asset',0,0),($2,'company','chart','500','Depreciation Expense','expense',0,0)",
        )
        .bind(&accum)
        .bind(&expense)
        .execute(pool)
        .await
        .unwrap();
        let disabled_addr = serve(deny_financial_command_router(&p).merge(adis04_disposal_router(
            &p,
            erpx_commercial_server::public::purchases::PackageEnforcementMode::Disabled,
        )))
        .await;
        let enforced_addr = serve(deny_financial_command_router(&p).merge(adis04_disposal_router(
            &p,
            erpx_commercial_server::public::purchases::PackageEnforcementMode::Enforced,
        )))
        .await;
        let create_key_f = format!("alife26f-create-{run}");
        let asset_f = format!("asset-{create_key_f}");
        let create_body_f = alife26_create_body(&run, "f", &accum, &expense, "1000.00");
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql("DROP TABLE IF EXISTS alife26_rb_target; CREATE TABLE alife26_rb_target(command_id text PRIMARY KEY); CREATE FUNCTION alife26_rb() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF EXISTS (SELECT 1 FROM alife26_rb_target WHERE command_id=NEW.command_id) THEN RAISE EXCEPTION 'ASSET_CREATE_OUTBOX_LATE_FAILURE' USING ERRCODE='23514'; END IF; RETURN NEW; END $$; CREATE TRIGGER alife26_rb_trg BEFORE INSERT ON outbox_events FOR EACH ROW EXECUTE FUNCTION alife26_rb()").execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO alife26_rb_target(command_id) VALUES($1)")
            .bind(&create_key_f)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut ch_f = hdrs(&p, "4", Some(&create_key_f));
        ch_f.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, failed_f) = call(
            disabled_addr,
            "POST",
            "/api/v1/holdings/acme/finance/assets",
            ch_f,
            Some(create_body_f.clone()),
        )
        .await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql("DROP TRIGGER alife26_rb_trg ON outbox_events; DROP FUNCTION alife26_rb(); DROP TABLE alife26_rb_target").execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(status, 503, "ALIFE26_I5_OUTBOX_FAILURE_STATUS: {failed_f}");
        assert!(failed_f.get("data").is_none(), "{failed_f}");
        let ledger_f0: (i64, i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_assets WHERE id=$1 AND company_id='company'),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$2),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$2),(SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='finance_asset' AND source_id=$1)").bind(&asset_f).bind(&create_key_f).fetch_one(pool).await.unwrap();
        assert_eq!(ledger_f0, (0, 0, 0, 0, 0), "ALIFE26_I5_OUTBOX_FAILURE_LEDGER");
        let mut ch_f = hdrs(&p, "4", Some(&create_key_f));
        ch_f.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created_f) = call(
            disabled_addr,
            "POST",
            "/api/v1/holdings/acme/finance/assets",
            ch_f,
            Some(create_body_f.clone()),
        )
        .await;
        assert_eq!(status, 201, "{created_f}");
        assert_eq!(created_f["data"]["id"], asset_f.as_str(), "{created_f}");
        assert_eq!(created_f["data"]["status"], "draft", "{created_f}");
        assert_eq!(created_f["data"]["version"], 1, "{created_f}");
        assert_eq!(created_f["data"]["cost"], "1000.00", "{created_f}");
        assert_eq!(created_f["data"]["companyId"], "company", "{created_f}");
        let mut ch_f = hdrs(&p, "4", Some(&create_key_f));
        ch_f.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_f) = call(
            disabled_addr,
            "POST",
            "/api/v1/holdings/acme/finance/assets",
            ch_f,
            Some(create_body_f),
        )
        .await;
        assert_eq!(status, 201, "{replayed_f}");
        assert_eq!(replayed_f["data"], created_f["data"], "{replayed_f}");
        let ledger_f1: (i64, i64, i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_assets WHERE id=$1 AND company_id='company'),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$2),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$2),(SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='finance_asset' AND source_id=$1),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$2)").bind(&asset_f).bind(&create_key_f).fetch_one(pool).await.unwrap();
        assert_eq!(ledger_f1, (1, 1, 1, 1, 1, 1), "ALIFE26_I5_RETRY_LEDGER");
        let create_key_a = format!("alife26a-create-{run}");
        let asset_a = format!("asset-{create_key_a}");
        let create_body_a = alife26_create_body(&run, "a", &accum, &expense, "1000.00");
        let mut ch_a = hdrs(&p, "4", Some(&create_key_a));
        ch_a.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created_a) = call(
            disabled_addr,
            "POST",
            "/api/v1/holdings/acme/finance/assets",
            ch_a,
            Some(create_body_a.clone()),
        )
        .await;
        assert_eq!(status, 201, "{created_a}");
        assert_eq!(created_a["data"]["id"], asset_a.as_str(), "{created_a}");
        assert_eq!(created_a["data"]["status"], "draft", "{created_a}");
        assert_eq!(created_a["data"]["version"], 1, "{created_a}");
        assert_eq!(created_a["data"]["cost"], "1000.00", "{created_a}");
        assert_eq!(created_a["data"]["companyId"], "company", "{created_a}");
        let create_key_e = format!("alife26e-create-{run}");
        let asset_e = format!("asset-{create_key_e}");
        let create_body_e = alife26_create_body(&run, "e", &accum, &expense, "1000.00");
        let mut ch_e = hdrs(&p, "4", Some(&create_key_e));
        ch_e.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created_e) = call(disabled_addr, "POST", "/api/v1/holdings/acme/finance/assets", ch_e, Some(create_body_e.clone())).await;
        assert_eq!(status, 201, "{created_e}");
        assert_eq!(created_e["data"]["id"], asset_e.as_str(), "{created_e}");
        assert_eq!(created_e["data"]["version"], 1, "{created_e}");
        assert_eq!(created_e["data"]["cost"], "1000.00", "{created_e}");
        let edit_key_e = format!("alife26e-edit-{run}");
        let edit_body_e = serde_json::json!({
            "assetNumber": format!("FA-ALIFE26-e-{run}"),
            "name": "Registered Lifecycle Asset Edited",
            "accountId": "cash",
            "depreciationAccountId": accum.clone(),
            "depreciationExpenseAccountId": expense.clone(),
            "currency": "THB",
            "cost": "1200.00",
            "residual": "0",
            "usefulLifeMonths": 12,
            "inServiceDate": "2026-01-15",
            "expectedVersion": 1,
            "reason": "Correct registered lifecycle cost"
        }).to_string();
        let edit_path_e = format!("/api/v1/holdings/acme/finance/assets/{asset_e}/edit");
        let revision_source_e = format!("{asset_e}:2");
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql("DROP TABLE IF EXISTS alife26_edit_rb_target; CREATE TABLE alife26_edit_rb_target(command_id text PRIMARY KEY); CREATE FUNCTION alife26_edit_rb() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF EXISTS (SELECT 1 FROM alife26_edit_rb_target WHERE command_id=NEW.command_id) THEN RAISE EXCEPTION 'ASSET_EDIT_OUTBOX_LATE_FAILURE' USING ERRCODE='23514'; END IF; RETURN NEW; END $$; CREATE TRIGGER alife26_edit_rb_trg BEFORE INSERT ON outbox_events FOR EACH ROW EXECUTE FUNCTION alife26_edit_rb()").execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO alife26_edit_rb_target(command_id) VALUES($1)").bind(&edit_key_e).execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        let mut eh_e = hdrs(&p, "4", Some(&edit_key_e));
        eh_e.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, failed_e) = call(disabled_addr, "POST", &edit_path_e, eh_e, Some(edit_body_e.clone())).await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::raw_sql("DROP TRIGGER alife26_edit_rb_trg ON outbox_events; DROP FUNCTION alife26_edit_rb(); DROP TABLE alife26_edit_rb_target").execute(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(status, 503, "ALIFE26_I5_EDIT_OUTBOX_FAILURE_STATUS: {failed_e}");
        assert!(failed_e.get("data").is_none(), "{failed_e}");
        let (version_e0, cost_e0, status_e0): (i64, i64, String) = sqlx::query_as("SELECT version,cost_minor,status FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_e).fetch_one(pool).await.unwrap();
        assert_eq!((version_e0, cost_e0), (1, 100000), "ALIFE26_I5_EDIT_OUTBOX_FAILURE_ASSET");
        assert_eq!(status_e0, "draft", "ALIFE26_I5_EDIT_OUTBOX_FAILURE_ASSET_STATUS");
        let ledger_e0: (i64, i64, i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='finance_asset_revision' AND source_id=$1),(SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_id=$2),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$3),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$3),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$3),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$3)").bind(&revision_source_e).bind(&asset_e).bind(&edit_key_e).fetch_one(pool).await.unwrap();
        assert_eq!(ledger_e0, (0, 0, 0, 0, 0, 0), "ALIFE26_I5_EDIT_OUTBOX_FAILURE_LEDGER");
        let mut eh_e = hdrs(&p, "4", Some(&edit_key_e));
        eh_e.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, edited_e) = call(disabled_addr, "POST", &edit_path_e, eh_e, Some(edit_body_e.clone())).await;
        assert_eq!(status, 200, "{edited_e}");
        assert_eq!(edited_e["data"]["id"], asset_e.as_str(), "{edited_e}");
        assert_eq!(edited_e["data"]["status"], "draft", "{edited_e}");
        assert_eq!(edited_e["data"]["version"], 2, "{edited_e}");
        assert_eq!(edited_e["data"]["cost"], "1200.00", "{edited_e}");
        assert_eq!(edited_e["data"]["companyId"], "company", "{edited_e}");
        let mut eh_e = hdrs(&p, "4", Some(&edit_key_e));
        eh_e.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_edit_e) = call(disabled_addr, "POST", &edit_path_e, eh_e, Some(edit_body_e.clone())).await;
        assert_eq!(status, 200, "{replayed_edit_e}");
        assert_eq!(replayed_edit_e["data"], edited_e["data"], "{replayed_edit_e}");
        let (version_e1, cost_e1, status_e1): (i64, i64, String) = sqlx::query_as("SELECT version,cost_minor,status FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_e).fetch_one(pool).await.unwrap();
        assert_eq!((version_e1, cost_e1), (2, 120000), "ALIFE26_I5_EDIT_RETRY_ASSET");
        assert_eq!(status_e1, "draft", "ALIFE26_I5_EDIT_RETRY_ASSET_STATUS");
        let ledger_e1: (i64, i64, i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='finance_asset_revision' AND source_id=$1),(SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_id=$2),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$3),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$3),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$3),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$3)").bind(&revision_source_e).bind(&asset_e).bind(&edit_key_e).fetch_one(pool).await.unwrap();
        assert_eq!(ledger_e1, (1, 0, 1, 1, 1, 1), "ALIFE26_I5_EDIT_RETRY_LEDGER");
        let edit_key_a = format!("alife26a-edit-{run}");
        let edit_body_a = serde_json::json!({
            "assetNumber": format!("FA-ALIFE26-a-{run}"),
            "name": "Registered Lifecycle Asset Edited",
            "accountId": "cash",
            "depreciationAccountId": accum.clone(),
            "depreciationExpenseAccountId": expense.clone(),
            "currency": "THB",
            "cost": "1200.00",
            "residual": "0",
            "usefulLifeMonths": 12,
            "inServiceDate": "2026-01-15",
            "expectedVersion": 1,
            "reason": "Correct registered lifecycle cost"
        })
        .to_string();
        let edit_path_a = format!("/api/v1/holdings/acme/finance/assets/{asset_a}/edit");
        let mut eh_a = hdrs(&p, "4", Some(&edit_key_a));
        eh_a.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, edited_a) = call(disabled_addr, "POST", &edit_path_a, eh_a, Some(edit_body_a.clone())).await;
        assert_eq!(status, 200, "{edited_a}");
        assert_eq!(edited_a["data"]["id"], asset_a.as_str(), "{edited_a}");
        assert_eq!(edited_a["data"]["status"], "draft", "{edited_a}");
        assert_eq!(edited_a["data"]["version"], 2, "{edited_a}");
        assert_eq!(edited_a["data"]["cost"], "1200.00", "{edited_a}");
        assert_eq!(edited_a["data"]["companyId"], "company", "{edited_a}");
        let mut eh_a = hdrs(&p, "4", Some(&edit_key_a));
        eh_a.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_edit_a) = call(disabled_addr, "POST", &edit_path_a, eh_a, Some(edit_body_a.clone())).await;
        assert_eq!(status, 200, "{replayed_edit_a}");
        assert_eq!(replayed_edit_a["data"], edited_a["data"], "{replayed_edit_a}");
        let stale_key_a = format!("alife26a-stale-{run}");
        let mut eh_stale = hdrs(&p, "4", Some(&stale_key_a));
        eh_stale.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, stale_a) = call(disabled_addr, "POST", &edit_path_a, eh_stale, Some(edit_body_a.clone())).await;
        assert_eq!(status, 409, "ALIFE26_I1_STALE_EDIT_STATUS: {stale_a}");
        assert_eq!(stale_a["error"]["code"], "ASSET_CHANGED", "ALIFE26_I1_STALE_EDIT_CODE: {stale_a}");
        assert!(stale_a.get("data").is_none(), "{stale_a}");
        let stale_ledger_a: (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1),(SELECT version FROM finance_assets WHERE id=$2 AND company_id='company'),(SELECT cost_minor FROM finance_assets WHERE id=$2 AND company_id='company')").bind(&stale_key_a).bind(&asset_a).fetch_one(pool).await.unwrap();
        assert_eq!(stale_ledger_a, (0, 2, 120000), "ALIFE26_I1_STALE_EDIT_LEDGER");
        let activate_key_a = format!("alife26a-activate-{run}");
        let activate_body_a = serde_json::json!({
            "expectedVersion": 2,
            "periodId": "period",
            "entryDate": "2026-01-15",
            "offsetAccountId": "sales",
            "evidenceRef": format!("EV-ALIFE26-A-{run}")
        })
        .to_string();
        let activate_path_a = format!("/api/v1/holdings/acme/finance/assets/{asset_a}/activate");
        let mut ah_a = hdrs(&p, "4", Some(&activate_key_a));
        ah_a.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, self_a) = call(disabled_addr, "POST", &activate_path_a, ah_a, Some(activate_body_a.clone())).await;
        assert_eq!(status, 403, "ALIFE26_I1_SELF_APPROVAL_STATUS: {self_a}");
        assert_eq!(self_a["error"]["code"], "SELF_APPROVAL", "ALIFE26_I1_SELF_APPROVAL_CODE: {self_a}");
        assert!(self_a.get("data").is_none(), "{self_a}");
        let self_ledger_a: (i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_acquisition' AND source_id=$1),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$2),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$2)").bind(&asset_a).bind(&activate_key_a).fetch_one(pool).await.unwrap();
        assert_eq!(self_ledger_a, (0, 0, 0, 0), "ALIFE26_I1_SELF_APPROVAL_LEDGER");
        let (self_status, self_version): (String, i64) = sqlx::query_as("SELECT status,version FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_a).fetch_one(pool).await.unwrap();
        assert_eq!((self_status.as_str(), self_version), ("draft", 2), "ALIFE26_I1_SELF_APPROVAL_ROW");
        let reviewer_key_a = format!("alife26a-activate-reviewer-{run}");
        let mut ah_rev = deny_reviewer_hdrs(&p, Some(&reviewer_key_a));
        ah_rev.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, activated_a) = call(disabled_addr, "POST", &activate_path_a, ah_rev, Some(activate_body_a.clone())).await;
        assert_eq!(status, 200, "{activated_a}");
        assert_eq!(activated_a["data"]["id"], asset_a.as_str(), "{activated_a}");
        assert_eq!(activated_a["data"]["status"], "in_service", "{activated_a}");
        assert_eq!(activated_a["data"]["version"], 3, "{activated_a}");
        assert_eq!(activated_a["data"]["companyId"], "company", "{activated_a}");
        let journal_a = activated_a["data"]["journalId"].as_str().expect("alife26 activate journal id").to_owned();
        assert!(!journal_a.is_empty(), "{activated_a}");
        let mut ah_rev = deny_reviewer_hdrs(&p, Some(&reviewer_key_a));
        ah_rev.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_activate_a) = call(disabled_addr, "POST", &activate_path_a, ah_rev, Some(activate_body_a)).await;
        assert_eq!(status, 200, "{replayed_activate_a}");
        assert_eq!(replayed_activate_a["data"], activated_a["data"], "{replayed_activate_a}");
        let (activated_status, activated_version, activated_journal): (String, i64, Option<String>) = sqlx::query_as("SELECT status,version,activation_journal_id FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_a).fetch_one(pool).await.unwrap();
        assert_eq!((activated_status.as_str(), activated_version, activated_journal.as_deref()), ("in_service", 3, Some(journal_a.as_str())), "ALIFE26_I1_ACTIVATED_ROW");
        let activate_ledger_a: (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_acquisition' AND source_id=$1),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$2)").bind(&asset_a).bind(&reviewer_key_a).fetch_one(pool).await.unwrap();
        assert_eq!(activate_ledger_a, (1, 1, 1), "ALIFE26_I1_ACTIVATE_REPLAY_LEDGER");
        let create_key_b = format!("alife26b-create-{run}");
        let asset_b = format!("asset-{create_key_b}");
        let create_body_b = alife26_create_body(&run, "b", &accum, &expense, "1000.00");
        let mut ch_b = hdrs(&p, "4", Some(&create_key_b));
        ch_b.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created_b) = call(disabled_addr, "POST", "/api/v1/holdings/acme/finance/assets", ch_b, Some(create_body_b)).await;
        assert_eq!(status, 201, "{created_b}");
        assert_eq!(created_b["data"]["id"], asset_b.as_str(), "{created_b}");
        assert_eq!(created_b["data"]["status"], "draft", "{created_b}");
        assert_eq!(created_b["data"]["version"], 1, "{created_b}");
        let cancel_key_b = format!("alife26b-cancel-{run}");
        let cancel_body_b = serde_json::json!({"expectedVersion": 1, "reason": "Registered draft cancellation"}).to_string();
        let cancel_path_b = format!("/api/v1/holdings/acme/finance/assets/{asset_b}/cancel");
        let mut ch_cancel_b = hdrs(&p, "4", Some(&cancel_key_b));
        ch_cancel_b.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, cancelled_b) = call(disabled_addr, "POST", &cancel_path_b, ch_cancel_b, Some(cancel_body_b.clone())).await;
        assert_eq!(status, 200, "{cancelled_b}");
        assert_eq!(cancelled_b["data"]["id"], asset_b.as_str(), "{cancelled_b}");
        assert_eq!(cancelled_b["data"]["status"], "retired", "{cancelled_b}");
        assert_eq!(cancelled_b["data"]["version"], 2, "{cancelled_b}");
        assert_eq!(cancelled_b["data"]["cancelled"], true, "{cancelled_b}");
        assert_eq!(cancelled_b["data"]["companyId"], "company", "{cancelled_b}");
        let mut ch_cancel_b = hdrs(&p, "4", Some(&cancel_key_b));
        ch_cancel_b.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_cancel_b) = call(disabled_addr, "POST", &cancel_path_b, ch_cancel_b, Some(cancel_body_b)).await;
        assert_eq!(status, 200, "{replayed_cancel_b}");
        assert_eq!(replayed_cancel_b["data"], cancelled_b["data"], "{replayed_cancel_b}");
        let (cancelled_status, cancelled_version): (String, i64) = sqlx::query_as("SELECT status,version FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset_b).fetch_one(pool).await.unwrap();
        assert_eq!((cancelled_status.as_str(), cancelled_version), ("retired", 2), "ALIFE26_I2_CANCELLED_ROW");
        let cancel_receipts_b: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1").bind(&cancel_key_b).fetch_one(pool).await.unwrap();
        assert_eq!(cancel_receipts_b, 1, "ALIFE26_I2_CANCEL_REPLAY_RECEIPT");
        let no_write: [&str; 7] = [
            "finance.read",
            "finance.approve",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 3, &no_write, all_modules, 5).await;
        let denied_create_key = format!("alife26-denied-create-{run}");
        let denied_create_id = format!("asset-{denied_create_key}");
        let denied_create_body = alife26_create_body(&run, "denied", &accum, &expense, "1000.00");
        let mut dh_denied = hdrs(&p, "5", Some(&denied_create_key));
        dh_denied.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied_create) = call(disabled_addr, "POST", "/api/v1/holdings/acme/finance/assets", dh_denied, Some(denied_create_body)).await;
        assert_eq!(status, 403, "ALIFE26_I3_CREATE_DENIED_STATUS: {denied_create}");
        assert_eq!(denied_create["error"]["code"], "PERMISSION_REQUIRED", "ALIFE26_I3_CREATE_DENIED_CODE: {denied_create}");
        assert!(denied_create.get("data").is_none(), "{denied_create}");
        let denied_create_ledger: (i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_assets WHERE id=$1),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2)").bind(&denied_create_id).bind(&denied_create_key).fetch_one(pool).await.unwrap();
        assert_eq!(denied_create_ledger, (0, 0), "ALIFE26_I3_CREATE_DENIED_LEDGER");
        let mut rh_replay = hdrs(&p, "5", Some(&create_key_a));
        rh_replay.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied_replay_a) = call(disabled_addr, "POST", "/api/v1/holdings/acme/finance/assets", rh_replay, Some(create_body_a.clone())).await;
        assert_eq!(status, 403, "ALIFE26_I3_REPLAY_DENIED_STATUS: {denied_replay_a}");
        assert_eq!(denied_replay_a["error"]["code"], "PERMISSION_REQUIRED", "ALIFE26_I3_REPLAY_DENIED_CODE: {denied_replay_a}");
        assert!(denied_replay_a.get("data").is_none(), "{denied_replay_a}");
        let replay_ledger_a: (i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_assets WHERE id=$1 AND company_id='company'),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2)").bind(&asset_a).bind(&create_key_a).fetch_one(pool).await.unwrap();
        assert_eq!(replay_ledger_a, (1, 1), "ALIFE26_I3_REPLAY_DENIED_LEDGER");
        let no_approve: [&str; 7] = [
            "finance.read",
            "finance.write",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 4, &no_approve, all_modules, 6).await;
        let denied_activate_key = format!("alife26-denied-activate-{run}");
        let denied_activate_body = serde_json::json!({
            "expectedVersion": 1,
            "periodId": "period",
            "entryDate": "2026-01-15",
            "offsetAccountId": "sales",
            "evidenceRef": format!("EV-ALIFE26-DENIED-{run}")
        })
        .to_string();
        let activate_path_f = format!("/api/v1/holdings/acme/finance/assets/{asset_f}/activate");
        let mut ah_denied = hdrs(&p, "6", Some(&denied_activate_key));
        ah_denied.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied_activate) = call(disabled_addr, "POST", &activate_path_f, ah_denied, Some(denied_activate_body)).await;
        assert_eq!(status, 403, "ALIFE26_I3_ACTIVATE_DENIED_STATUS: {denied_activate}");
        assert_eq!(denied_activate["error"]["code"], "PERMISSION_REQUIRED", "ALIFE26_I3_ACTIVATE_DENIED_CODE: {denied_activate}");
        assert!(denied_activate.get("data").is_none(), "{denied_activate}");
        let denied_activate_ledger: (i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_acquisition' AND source_id=$1),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2),(SELECT count(*)::bigint FROM finance_assets WHERE id=$1 AND company_id='company' AND status='draft' AND version=1)").bind(&asset_f).bind(&denied_activate_key).fetch_one(pool).await.unwrap();
        assert_eq!(denied_activate_ledger, (0, 0, 1), "ALIFE26_I3_ACTIVATE_DENIED_LEDGER");
        deny_grant(&p, 5, &full_perms, all_modules, 7).await;
        let purchase_key = format!("alife26-denied-purchase-{run}");
        let purchase_id = format!("asset-{purchase_key}");
        let purchase_body = alife26_create_body(&run, "purchase", &accum, &expense, "1000.00");
        let finance_grants_before: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM company_package_grants WHERE company_id='company' AND package_id='finance'").fetch_one(pool).await.unwrap();
        assert_eq!(finance_grants_before, 0, "ALIFE26_I4_NO_FINANCE_GRANT");
        let mut ph_purchase = hdrs(&p, "7", Some(&purchase_key));
        ph_purchase.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied_purchase) = call(enforced_addr, "POST", "/api/v1/holdings/acme/finance/assets", ph_purchase, Some(purchase_body.clone())).await;
        assert_eq!(status, 403, "ALIFE26_I4_DENIED_STATUS: {denied_purchase}");
        assert_eq!(denied_purchase["error"]["code"], "PACKAGE_REQUIRED", "ALIFE26_I4_DENIED_CODE: {denied_purchase}");
        assert!(denied_purchase.get("data").is_none(), "{denied_purchase}");
        let denied_purchase_ledger: (i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_assets WHERE id=$1),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2)").bind(&purchase_id).bind(&purchase_key).fetch_one(pool).await.unwrap();
        assert_eq!(denied_purchase_ledger, (0, 0), "ALIFE26_I4_DENIED_LEDGER");
        deny_seed_purchase(&p, &run).await;
        let assets_grant: (i64, String) = sqlx::query_as("SELECT count(*)::bigint,coalesce(max(state),'absent') FROM company_package_grants WHERE company_id='company' AND package_id='assets'").fetch_one(pool).await.unwrap();
        assert_eq!(assets_grant, (1, "active".to_owned()), "ALIFE26_I4_ASSETS_GRANT");
        let finance_grants_after: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM company_package_grants WHERE company_id='company' AND package_id='finance'").fetch_one(pool).await.unwrap();
        assert_eq!(finance_grants_after, 0, "ALIFE26_I4_RECOGNITION_ONLY_WITNESS");
        let mut ph_purchase = hdrs(&p, "7", Some(&purchase_key));
        ph_purchase.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created_purchase) = call(enforced_addr, "POST", "/api/v1/holdings/acme/finance/assets", ph_purchase, Some(purchase_body.clone())).await;
        assert_eq!(status, 201, "{created_purchase}");
        assert_eq!(created_purchase["data"]["id"], purchase_id.as_str(), "{created_purchase}");
        assert_eq!(created_purchase["data"]["status"], "draft", "{created_purchase}");
        assert_eq!(created_purchase["data"]["version"], 1, "{created_purchase}");
        assert_eq!(created_purchase["data"]["cost"], "1000.00", "{created_purchase}");
        assert_eq!(created_purchase["data"]["companyId"], "company", "{created_purchase}");
        let mut ph_purchase = hdrs(&p, "7", Some(&purchase_key));
        ph_purchase.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed_purchase) = call(enforced_addr, "POST", "/api/v1/holdings/acme/finance/assets", ph_purchase, Some(purchase_body)).await;
        assert_eq!(status, 201, "{replayed_purchase}");
        assert_eq!(replayed_purchase["data"], created_purchase["data"], "{replayed_purchase}");
        let purchase_ledger: (i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_assets WHERE id=$1 AND company_id='company'),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$2)").bind(&purchase_id).bind(&purchase_key).fetch_one(pool).await.unwrap();
        assert_eq!(purchase_ledger, (1, 1), "ALIFE26_I4_RECOGNITION_CREATE_LEDGER");
    })
    .await;
}

mod s2_lease {
    use super::*;
    use erpx_identity_access_server::public::PasswordHashing;
    use std::path::{Path, PathBuf};

    const FULL: [&str; 7] = [
        "finance.read",
        "finance.write",
        "records.read",
        "records.write",
        "module.assets.read",
        "module.finance.read",
        "module.maintenance.read",
    ];
    const NO_RECORDS: [&str; 6] = [
        "finance.read",
        "finance.write",
        "records.write",
        "module.assets.read",
        "module.finance.read",
        "module.maintenance.read",
    ];
    const NO_MAINT: [&str; 6] = [
        "finance.read",
        "finance.write",
        "records.read",
        "records.write",
        "module.assets.read",
        "module.finance.read",
    ];
    const ALL_MODS: &str = "[\"finance\",\"assets\",\"maintenance\"]";
    const FIN_ASSET_MODS: &str = "[\"finance\",\"assets\"]";

    struct Spec {
        key: &'static str,
        user: &'static str,
        email: &'static str,
        assignment: &'static str,
        role_id: &'static str,
        role_name: &'static str,
        perms: &'static [&'static str],
        modules: &'static str,
        version: i64,
        existing: bool,
    }

    const SPECS: [Spec; 4] = [
        Spec {
            key: "positive",
            user: "fixture-a",
            email: "a@example.test",
            assignment: "finance-fixture-a",
            role_id: "custom_assets_s2_positive",
            role_name: "Assets S2 positive",
            perms: &FULL,
            modules: ALL_MODS,
            version: 4,
            existing: true,
        },
        Spec {
            key: "no_records_read",
            user: "fixture-b",
            email: "b@example.test",
            assignment: "finance-fixture-b",
            role_id: "custom_assets_s2_no_records",
            role_name: "Assets S2 no records read",
            perms: &NO_RECORDS,
            modules: ALL_MODS,
            version: 3,
            existing: true,
        },
        Spec {
            key: "no_maintenance",
            user: "fixture-c",
            email: "c@example.test",
            assignment: "assets-s2-fixture-c",
            role_id: "custom_assets_s2_no_maintenance",
            role_name: "Assets S2 no maintenance",
            perms: &NO_MAINT,
            modules: FIN_ASSET_MODS,
            version: 3,
            existing: false,
        },
        Spec {
            key: "purchase_required",
            user: "fixture-d",
            email: "d@example.test",
            assignment: "assets-s2-fixture-d",
            role_id: "custom_assets_s2_purchase",
            role_name: "Assets S2 purchase required",
            perms: &FULL,
            modules: ALL_MODS,
            version: 3,
            existing: false,
        },
    ];

    struct Actor {
        key: &'static str,
        assignment: String,
        version: i64,
        token: String,
    }

    fn lease_hdrs(token: &str, assignment: &str, version: i64, key: Option<&str>, maint: bool) -> Vec<(String, String)> {
        let mut headers = vec![
            ("origin".to_owned(), "https://acme.example.test".to_owned()),
            ("cookie".to_owned(), format!("__Host-erpx-product={token}")),
            ("x-erpx-context-company".to_owned(), "company".to_owned()),
            ("x-erpx-context-assignment".to_owned(), assignment.to_owned()),
            ("x-erpx-context-revision".to_owned(), "7".to_owned()),
            ("x-erpx-context-assignment-version".to_owned(), version.to_string()),
        ];
        if maint {
            headers.push(("x-erpx-maintenance-presentation".to_owned(), "owned".to_owned()));
        }
        if let Some(key) = key {
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
        }
        headers
    }

    async fn grant_states(pool: &sqlx::PgPool) -> (String, String) {
        let mut out = Vec::new();
        for package in ["assets", "assets-preventive"] {
            let state: Option<String> = sqlx::query_scalar("SELECT state FROM company_package_grants WHERE company_id='company' AND package_id=$1").bind(package).fetch_optional(pool).await.unwrap();
            out.push(state.unwrap_or_else(|| "absent".to_owned()));
        }
        (out[0].clone(), out[1].clone())
    }

    async fn assert_no_history_rights(pool: &sqlx::PgPool) {
        let count: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM company_package_history_rights WHERE company_id='company'").fetch_one(pool).await.unwrap();
        assert_eq!(count, 0, "ASSETS_S2_HISTORY_RIGHTS_PRESENT");
    }

    async fn seed_purchase(pool: &sqlx::PgPool, run: &str, now: i64) {
        let starts = now - 1000;
        let ends = now + 315576000000;
        let mut tx = pool.begin().await.unwrap();
        for package in ["assets", "assets-preventive"] {
            let before: Option<serde_json::Value> = sqlx::query_scalar("SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence) FROM company_package_grants WHERE company_id='company' AND package_id=$1").bind(package).fetch_optional(&mut *tx).await.unwrap();
            let Some(before) = before else {
                sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company',$1,1,'active',$2,$3,1,'Deny matrix purchase fixture','synthetic evidence',0)").bind(package).bind(starts).bind(ends).execute(&mut *tx).await.unwrap();
                let event = if package == "assets" { format!("deny-grant-{run}") } else { format!("deny-grant-{run}-{package}") };
                sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT $1,company_id,package_id,'fixture-a','deny-matrix-fixture',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='company' AND package_id=$2 ON CONFLICT(id) DO NOTHING").bind(event).bind(package).execute(&mut *tx).await.unwrap();
                continue;
            };
            let active = before["state"] == "active" && before["packageVersion"].as_i64() == Some(1) && before["startsAt"].as_i64() == Some(starts) && before["endsAt"].as_i64() == Some(ends) && before["reason"] == "Deny matrix purchase fixture" && before["evidence"] == "synthetic evidence";
            if active {
                continue;
            }
            let version = before["version"].as_i64().unwrap_or(1) + 1;
            sqlx::query("UPDATE company_package_grants SET state='active',starts_at=$2,ends_at=$3,version=version+1,reason='Deny matrix purchase fixture',evidence='synthetic evidence',updated_at=0 WHERE company_id='company' AND package_id=$1").bind(package).bind(starts).bind(ends).execute(&mut *tx).await.unwrap();
            sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT $1,company_id,package_id,'fixture-a','deny-matrix-fixture',$2,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='company' AND package_id=$3").bind(format!("deny-grant-{run}-{package}-v{version}")).bind(before).bind(package).execute(&mut *tx).await.unwrap();
        }
        tx.commit().await.unwrap();
    }

    async fn inactivate_purchase(pool: &sqlx::PgPool, run: &str, tag: &str) {
        let mut tx = pool.begin().await.unwrap();
        for package in ["assets", "assets-preventive"] {
            let before: Option<serde_json::Value> = sqlx::query_scalar("SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence) FROM company_package_grants WHERE company_id='company' AND package_id=$1").bind(package).fetch_optional(&mut *tx).await.unwrap();
            let Some(before) = before else { continue };
            if before["state"] == "inactive" {
                continue;
            }
            let version = before["version"].as_i64().unwrap_or(1) + 1;
            sqlx::query("UPDATE company_package_grants SET state='inactive',version=version+1,updated_at=0 WHERE company_id='company' AND package_id=$1").bind(package).execute(&mut *tx).await.unwrap();
            sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT $1,company_id,package_id,'fixture-a','deny-matrix-fixture',$2,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 FROM company_package_grants WHERE company_id='company' AND package_id=$3").bind(format!("deny-{tag}-{run}-{package}-v{version}")).bind(before).bind(package).execute(&mut *tx).await.unwrap();
        }
        tx.commit().await.unwrap();
    }

    async fn provision_users(p: &review::Prepared) {
        let passwords = erpx_identity_access_server::public::Argon2Passwords::new(2).unwrap();
        let hash = passwords.hash(erpx_identity_access_server::public::Password::new_credential(review::account::fixture::PASSWORD.into()).unwrap()).await.unwrap();
        let now = review::account::fixture::account::NOW;
        for spec in SPECS.iter().filter(|spec| !spec.existing) {
            let existing: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM \"user\" WHERE id=$1").bind(spec.user).fetch_one(p.system.control.raw()).await.unwrap();
            assert_eq!(existing, 0, "ASSETS_S2_USER_PREEXISTS");
            sqlx::query("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES($1,$1,$2,1,$3,$3)").bind(spec.user).bind(spec.email).bind(now).execute(p.system.control.raw()).await.unwrap();
            sqlx::query("INSERT INTO account(id,\"accountId\",\"providerId\",issuer,\"userId\",password,\"createdAt\",\"updatedAt\") VALUES($1,$1,'credential','local:credential',$1,$2,$3,$3)").bind(spec.user).bind(hash.as_str()).bind(now).execute(p.system.control.raw()).await.unwrap();
        }
    }

    async fn bind_actor(p: &review::Prepared, spec: &Spec, session_id: &str, expires_at: i64, now: i64) {
        let pool = p.system.holdings[0].raw();
        sqlx::query("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*',$1,$2,false,1,'active')").bind(spec.role_id).bind(spec.role_name).execute(pool).await.unwrap();
        sqlx::query("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*',$1,1,$2::jsonb,'[]','[\"holding\",\"branch\"]','fixture',0)").bind(spec.role_id).bind(serde_json::to_string(&spec.perms).unwrap()).execute(pool).await.unwrap();
        if spec.existing {
            let updated = sqlx::query("UPDATE assignments SET role=$1,modules_json=$2::jsonb,version=$3,valid_until=$4 WHERE id=$5").bind(spec.role_id).bind(spec.modules).bind(spec.version).bind(expires_at).bind(spec.assignment).execute(pool).await.unwrap();
            assert_eq!(updated.rows_affected(), 1, "ASSETS_S2_ASSIGNMENT_UPDATE");
            let updated = sqlx::query("UPDATE active_work_contexts SET assignment_version=$1,expires_at=$2,updated_at=$3 WHERE session_id=$4 AND user_id=$5 AND company_id='company' AND revision=7").bind(spec.version).bind(expires_at).bind(now).bind(session_id).bind(spec.user).execute(pool).await.unwrap();
            assert_eq!(updated.rows_affected(), 1, "ASSETS_S2_CONTEXT_UPDATE");
        } else {
            sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES($1,$2,$3,$4::jsonb,'company',$5,$6,$7,'holding')").bind(spec.assignment).bind(spec.user).bind(spec.role_id).bind(spec.modules).bind(now - 1000).bind(expires_at).bind(spec.version).execute(pool).await.unwrap();
            sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES($1,$2,'company',$3,$4,7,$5,$6)").bind(session_id).bind(spec.user).bind(spec.assignment).bind(spec.version).bind(expires_at).bind(now).execute(pool).await.unwrap();
            let person = format!("person-{}", spec.user);
            let engagement = format!("engagement-{}", spec.user);
            sqlx::query("INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES($1,$2,'company',$3,'TH','active',1,'fixture-a',0,0)").bind(&person).bind(spec.user).bind(spec.role_name).execute(pool).await.unwrap();
            sqlx::query("INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,version,created_by,created_at,updated_at) VALUES($1,$2,'company','employee','salaried','active','2020-01-01','Asset custodian','THB',1,'fixture-a',0,0)").bind(&engagement).bind(&person).execute(pool).await.unwrap();
        }
        let stored_perms: String = sqlx::query_scalar("SELECT permissions_json::text FROM iam_role_revisions WHERE company_id='*' AND role_id=$1 AND revision=1").bind(spec.role_id).fetch_one(pool).await.unwrap();
        let stored: Vec<String> = serde_json::from_str(&stored_perms).unwrap();
        let want: Vec<String> = spec.perms.iter().map(|perm| perm.to_string()).collect();
        assert!(stored.len() == want.len() && want.iter().all(|perm| stored.contains(perm)), "ASSETS_S2_ROLE_PERMS_DRIFT");
        let stored_modules: String = sqlx::query_scalar("SELECT modules_json::text FROM assignments WHERE id=$1").bind(spec.assignment).fetch_one(pool).await.unwrap();
        let stored_mods: Vec<String> = serde_json::from_str(&stored_modules).unwrap();
        let want_mods: Vec<String> = serde_json::from_str::<serde_json::Value>(spec.modules).unwrap().as_array().unwrap().iter().map(|value| value.as_str().unwrap().to_owned()).collect();
        assert!(stored_mods.len() == want_mods.len() && want_mods.iter().all(|module| stored_mods.contains(module)), "ASSETS_S2_MODULES_DRIFT");
        let context: (i64, i64) = sqlx::query_as("SELECT revision,assignment_version FROM active_work_contexts WHERE session_id=$1 AND user_id=$2").bind(session_id).bind(spec.user).fetch_one(pool).await.unwrap();
        assert_eq!(context, (7, spec.version), "ASSETS_S2_CONTEXT_DRIFT");
    }

    async fn actor_for(p: &review::Prepared, spec: &Spec, now: i64) -> Actor {
        let pool = p.system.holdings[0].raw();
        let (token, session_id, expires_at) = if spec.existing {
            let sessions: Vec<(String, i64)> = sqlx::query_as("SELECT session_id,expires_at FROM active_work_contexts WHERE user_id=$1 AND company_id='company' AND assignment_id=$2").bind(spec.user).bind(spec.assignment).fetch_all(pool).await.unwrap();
            assert_eq!(sessions.len(), 1, "ASSETS_S2_SETUP_CONTEXT_MISSING");
            let raw = if spec.key == "positive" { p.maker_token.expose().to_owned() } else { p.reviewer_token.expose().to_owned() };
            (raw, sessions[0].0.clone(), sessions[0].1)
        } else {
            let central = review::account::login(&p.system, spec.email, None).await;
            let child = review::account::child(&p.system, &central, review::account::ACME).await;
            (child.token.expose().to_owned(), child.result.session_id, child.result.expires_at)
        };
        assert!(expires_at - now > 600_000, "ASSETS_S2_SESSION_EXPIRY_TOO_NEAR");
        bind_actor(p, spec, &session_id, expires_at, now).await;
        Actor { key: spec.key, assignment: spec.assignment.to_owned(), version: spec.version, token }
    }

    fn write_lease(path: &Path, value: &serde_json::Value) {
        use std::os::unix::fs::PermissionsExt;
        let tmp = path.with_extension("tmp");
        let text = serde_json::to_string_pretty(value).unwrap() + "\n";
        std::fs::write(&tmp, text).expect("ASSETS_S2_LEASE_WRITE");
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).expect("ASSETS_S2_LEASE_MODE");
        std::fs::rename(&tmp, path).expect("ASSETS_S2_LEASE_RENAME");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).expect("ASSETS_S2_LEASE_MODE");
    }

    fn nanos() -> String {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|due| due.as_nanos().to_string()).unwrap_or_else(|_| "0".to_owned())
    }

    #[tokio::test]
    #[ignore = "S2 lease host: requires ERPX_TEST_ADMIN_URL, ERPX_ASSETS_LIVE_LEASE_FILE, enforced package mode on local"]
    async fn assets_s2_lease_host() {
        assert_eq!(std::env::var("ERPX_ASSETS_PACKAGE_ENFORCEMENT").as_deref(), Ok("enforced"), "ASSETS_S2_MODE_ENFORCED_REQUIRED");
        assert_eq!(std::env::var("ERPX_ENVIRONMENT").as_deref(), Ok("local"), "ASSETS_S2_ENV_LOCAL_REQUIRED");
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            panic!("ASSETS_S2_PG_REQUIRED: ERPX_TEST_ADMIN_URL absent; refusing silent skip");
        }
        let lease_path = PathBuf::from(std::env::var("ERPX_ASSETS_LIVE_LEASE_FILE").unwrap_or_default());
        assert!(lease_path.is_absolute() && lease_path.file_name().is_some_and(|name| name == "lease.json"), "ASSETS_S2_LEASE_PATH");
        let lease_dir = lease_path.parent().unwrap().to_path_buf();
        assert!(lease_dir.is_dir(), "ASSETS_S2_LEASE_DIR");
        review::account::with_system(|system| async move {
            let p = review::setup_with_finance(system, false).await;
            let pool: sqlx::PgPool = p.system.holdings[0].raw().clone();
            let now = p.system.scenario.clock.now().get();
            provision_users(&p).await;
            let mut actors = Vec::new();
            for spec in &SPECS {
                actors.push(actor_for(&p, spec, now).await);
            }
            let mut tokens: Vec<&str> = actors.iter().map(|actor| actor.token.as_str()).collect();
            tokens.sort();
            tokens.dedup();
            assert_eq!(tokens.len(), 4, "ASSETS_S2_ACTOR_TOKENS_NOT_DISTINCT");
            let run = nanos();
            super::seed(&p, &run).await;
            seed_purchase(&pool, &run, now).await;
            assert_eq!(grant_states(&pool).await, ("active".to_owned(), "active".to_owned()), "ASSETS_S2_GRANTS_NOT_ACTIVE");
            assert_no_history_rights(&pool).await;
            let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
            let shutdown_tx = Arc::new(std::sync::Mutex::new(Some(shutdown_tx)));
            let app = super::router(&p).merge(super::deny_maintenance_router(&p));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let port = addr.port();
            let server = tokio::spawn(async move {
                let _ = axum::serve(listener, app).with_graceful_shutdown(async move { let _ = shutdown_rx.await; }).await;
            });
            let positive = &actors[0];
            let code = format!("DENY-{run}");
            let finance_id = format!("finance-live-{run}");
            let mut ch = lease_hdrs(&positive.token, &positive.assignment, positive.version, Some(&format!("deny-create-{run}")), false);
            ch.push(("content-type".to_owned(), "application/json".to_owned()));
            let (status, created) = super::call(addr, "POST", "/api/v1/holdings/acme/assets", ch, Some(serde_json::json!({"branchId": "branch", "departmentId": "department", "code": code, "name": "Denied Matrix Asset", "category": "equipment", "currency": "THB", "costMinor": 1000, "acquiredDate": "2026-01-15", "financeAssetId": finance_id, "financeAssetVersion": 1}).to_string())).await;
            assert_eq!(status, 200, "ASSETS_S2_ASSET_CREATE");
            let op_id = created["data"]["id"].as_str().expect("ASSETS_S2_ASSET_ID").to_owned();
            let work_id = format!("deny-work-{run}");
            let plan_id = format!("deny-plan-{run}");
            sqlx::query("INSERT INTO maintenance_work_orders(id,company_id,branch_id,asset_id,title,priority,status,owner_id,created_by,created_at,updated_at,version) VALUES($1,'company','branch',$2,'Denied Matrix Work','normal','open','fixture-a','fixture-a',0,0,1)").bind(&work_id).bind(&op_id).execute(&pool).await.unwrap();
            let due = now + 2592000000;
            let mut tx = pool.begin().await.unwrap();
            sqlx::query("INSERT INTO maintenance_preventive_plans(id,company_id,branch_id,department_id,asset_id,title,priority,owner_id,interval_days,time_zone,first_due_local,next_due_local,next_due_at,lead_days,created_by,edited_by,created_at,updated_at) VALUES($1,'company','branch',NULL,$2,'Denied Matrix Plan','normal','fixture-a',30,'Asia/Bangkok','2026-11-10T09:00','2026-11-10T09:00',$3,7,'fixture-a','fixture-a',0,0)").bind(&plan_id).bind(&op_id).bind(due).execute(&mut *tx).await.unwrap();
            sqlx::query("INSERT INTO maintenance_preventive_events(id,plan_id,version,action,actor_id,reason,snapshot_json,created_at) SELECT $1,id,version,'create','fixture-a','Deny matrix fixture',to_jsonb(p),0 FROM maintenance_preventive_plans p WHERE id=$2").bind(format!("deny-plan-event-{run}")).bind(&plan_id).execute(&mut *tx).await.unwrap();
            tx.commit().await.unwrap();
            for (path, maint) in [("/api/v1/holdings/acme/assets".to_owned(), false), (format!("/api/v1/holdings/acme/assets?id={op_id}"), false), ("/api/v1/holdings/acme/maintenance".to_owned(), true), (format!("/api/v1/holdings/acme/maintenance?id={work_id}"), true), ("/api/v1/holdings/acme/maintenance/plans".to_owned(), true), (format!("/api/v1/holdings/acme/maintenance/plans?id={plan_id}"), true)] {
                let (status, _) = super::call(addr, "GET", &path, lease_hdrs(&positive.token, &positive.assignment, positive.version, None, maint), None).await;
                assert_eq!(status, 200, "ASSETS_S2_POSITIVE_READ");
            }
            let actor_json = |actor: &Actor| serde_json::json!({"cookie": format!("__Host-erpx-product={}", actor.token), "assignment": actor.assignment, "revision": "7", "assignment_version": actor.version.to_string()});
            let lease = Arc::new(std::sync::Mutex::new(serde_json::json!({
                "base_url": format!("http://127.0.0.1:{port}"),
                "host": "acme.example.test",
                "slug": "acme",
                "company_id": "company",
                "branch": "branch",
                "purchase_state": "active",
                "package_mode": "enforced",
                "seed": {
                    "asset_id": op_id, "asset_code": code, "asset_name": "Denied Matrix Asset",
                    "work_id": work_id, "work_title": "Denied Matrix Work",
                    "plan_id": plan_id, "plan_title": "Denied Matrix Plan",
                    "finance_id": finance_id, "finance_number": format!("FA-LIVE-{run}"), "finance_name": "Live Finance Asset",
                    "purchase_code": format!("PUR-{run}"), "purchase_name": "Denied Purchase Asset", "purchase_key": format!("deny-purchase-create-{run}"),
                    "branch_id": "branch"
                },
                "positive": actor_json(&actors[0]),
                "no_records_read": actor_json(&actors[1]),
                "no_maintenance": actor_json(&actors[2]),
                "purchase_required": actor_json(&actors[3])
            })));
            write_lease(&lease_path, &lease.lock().unwrap());
            eprintln!("ASSETS_S2_LEASE_READY port={port}");
            let watch_pool = pool.clone();
            let watch_lease = lease.clone();
            let watch_path = lease_path.clone();
            let watch_dir = lease_dir.clone();
            let watch_run = run.clone();
            let watch_clock = p.system.scenario.clock.clone();
            let watch_shutdown = shutdown_tx.clone();
            let fail_dir = lease_dir.clone();
            let mut watcher = tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    for (signal, phase) in [("inactivate.signal", "inactive"), ("activate.signal", "active")] {
                        let path = watch_dir.join(signal);
                        if path.exists() {
                            let consumed = watch_dir.join(format!("consumed-{signal}-{}", nanos()));
                            let _ = std::fs::rename(&path, &consumed);
                            if phase == "inactive" {
                                inactivate_purchase(&watch_pool, &watch_run, "s2-clear").await;
                            } else {
                                seed_purchase(&watch_pool, &watch_run, watch_clock.now().get()).await;
                            }
                            assert_no_history_rights(&watch_pool).await;
                            let want = if phase == "inactive" { ("inactive".to_owned(), "inactive".to_owned()) } else { ("active".to_owned(), "active".to_owned()) };
                            assert_eq!(grant_states(&watch_pool).await, want, "ASSETS_S2_PHASE_GRANTS");
                            {
                                let mut value = watch_lease.lock().unwrap();
                                value["purchase_state"] = serde_json::Value::String(phase.to_owned());
                                write_lease(&watch_path, &value);
                            }
                            if phase == "inactive" {
                                eprintln!("ASSETS_S2_PURCHASE_INACTIVE");
                            } else {
                                eprintln!("ASSETS_S2_PURCHASE_ACTIVE");
                            }
                        }
                    }
                    if watch_dir.join("stop.signal").exists() {
                        if let Some(sender) = watch_shutdown.lock().unwrap().take() {
                            let _ = sender.send(());
                        }
                        break;
                    }
                }
            });
            let mut server = server;
            let stopped_clean;
            tokio::select! {
                _ = &mut server => {
                    stopped_clean = true;
                }
                result = &mut watcher => {
                    if result.is_ok() {
                        stopped_clean = true;
                        let _ = server.await;
                    } else {
                        stopped_clean = false;
                        let _ = std::fs::write(fail_dir.join("phase-failed.txt"), format!("ASSETS_S2_PHASE_FAILED {result:?}\n"));
                        if let Some(sender) = shutdown_tx.lock().unwrap().take() {
                            let _ = sender.send(());
                        }
                        let _ = server.await;
                    }
                }
            }
            let _ = std::fs::remove_file(&lease_path);
            if stopped_clean {
                eprintln!("ASSETS_S2_LEASE_STOPPED");
            } else {
                eprintln!("ASSETS_S2_PHASE_FAILED restart-required");
            }
        })
        .await;
    }

}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn assets_live_retirement_request_independent_approval_and_readback() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.write",
                "records.read",
                "records.write",
                "records.review",
                "module.assets.read",
                "module.finance.read",
            ],
            4,
        )
        .await;
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let create_key = format!("assets-live-retire-create-{run}");
        let place_key = format!("assets-live-retire-place-{run}");
        let request_key = format!("assets-live-retire-request-{run}");
        let self_key = format!("assets-live-retire-self-{run}");
        let approve_key = format!("assets-live-retire-approve-{run}");

        let mut ch = hdrs(&p, "4", Some(&create_key));
        ch.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            ch,
            Some(
                serde_json::json!({
                    "branchId": "branch",
                    "departmentId": "department",
                    "code": format!("RET-{run}"),
                    "name": "Retirement Asset",
                    "category": "equipment",
                    "currency": "THB",
                    "costMinor": 0,
                    "acquiredDate": "2026-01-15"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("asset id").to_owned();
        assert_eq!(id, format!("asset-{create_key}"), "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");

        let mut ph = hdrs(&p, "4", Some(&place_key));
        ph.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, placed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            ph,
            Some(
                serde_json::json!({
                    "id": id,
                    "action": "place",
                    "expectedVersion": 1,
                    "placement": "Retirement desk",
                    "custodianId": "fixture-a",
                    "reason": "Assign the live custodian"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{placed}");
        assert_eq!(placed["data"]["version"], 2, "{placed}");
        assert_eq!(placed["data"]["status"], "in_service", "{placed}");

        let port = HttpAssetsPort::new(
            format!("http://{addr}"),
            "acme",
            hdrs(&p, "4", None),
            LoopbackTransport { addr },
        )
        .with_context(
            Context::new("company", "finance-fixture-a", 7, 4, None, None)
                .expect("asset loopback context"),
        );
        let outcome = port
            .request_retirement(
                &id,
                &RetireRequest {
                    expected_version: 2,
                    reason: "End of service life".to_owned(),
                    idempotency_key: request_key.clone(),
                },
            )
            .await
            .expect("retire request");
        assert_eq!(outcome.id, id, "{outcome:?}");
        assert_eq!(outcome.version, 3, "{outcome:?}");
        assert_eq!(outcome.status, "retirement_pending", "{outcome:?}");
        let readback = port
            .get_asset(&id)
            .await
            .expect("asset readback")
            .expect("asset present");
        assert_eq!(readback.id, id, "{readback:?}");
        assert_eq!(readback.state, "retirement_pending", "{readback:?}");
        assert_eq!(readback.placement, "Retirement desk", "{readback:?}");

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["asset"]["version"], 3, "{detail}");
        assert_eq!(
            detail["data"]["asset"]["lifecycle_status"], "retirement_pending",
            "{detail}"
        );
        let history = detail["data"]["history"].as_array().unwrap();
        assert_eq!(history.len(), 3, "{detail}");
        let actions: Vec<&str> = history
            .iter()
            .map(|row| row["action"].as_str().expect("history action"))
            .collect();
        assert_eq!(actions, vec!["register", "place", "retire-request"], "{detail}");

        let mut sh = hdrs(&p, "4", Some(&self_key));
        sh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, self_review) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            sh,
            Some(
                serde_json::json!({
                    "id": id,
                    "action": "retire-approve",
                    "expectedVersion": 3,
                    "reason": "Approve my own request"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 403, "{self_review}");
        assert_eq!(
            self_review["error"]["code"], "ASSET_RETIREMENT_REVIEW_INDEPENDENT",
            "{self_review}"
        );
        let refused: (i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT version FROM operational_assets WHERE id=$1),\
             (SELECT count(*) FROM command_receipts WHERE command_id=$2)",
        )
        .bind(&id)
        .bind(&self_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(refused, (3, 0));

        let mut ah = deny_reviewer_hdrs(&p, Some(&approve_key));
        ah.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, retired) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            ah,
            Some(
                serde_json::json!({
                    "id": id,
                    "action": "retire-approve",
                    "expectedVersion": 3,
                    "reason": "Independent disposal approval"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{retired}");
        assert_eq!(retired["data"]["id"], id, "{retired}");
        assert_eq!(retired["data"]["version"], 4, "{retired}");
        assert_eq!(retired["data"]["status"], "retired", "{retired}");

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/assets?id={id}"),
            deny_reviewer_hdrs(&p, None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["asset"]["version"], 4, "{detail}");
        assert_eq!(
            detail["data"]["asset"]["lifecycle_status"], "retired",
            "{detail}"
        );
        assert!(detail["data"]["asset"]["placement"].is_null(), "{detail}");
        assert!(detail["data"]["asset"]["custodian_id"].is_null(), "{detail}");
        let history = detail["data"]["history"].as_array().unwrap();
        assert_eq!(history.len(), 4, "{detail}");
        let actions: Vec<&str> = history
            .iter()
            .map(|row| row["action"].as_str().expect("history action"))
            .collect();
        assert_eq!(
            actions,
            vec!["register", "place", "retire-request", "retire-approve"],
            "{detail}"
        );
        assert_eq!(history[3]["lifecycle_status"], "retired", "{detail}");

        let mut coh = deny_reviewer_hdrs(&p, Some(&format!("assets-live-retired-condition-{run}")));
        coh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, refused_condition) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/assets",
            coh,
            Some(
                serde_json::json!({
                    "id": id,
                    "action": "condition",
                    "expectedVersion": 4,
                    "condition": "good",
                    "reason": "Should be refused"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 409, "{refused_condition}");
        assert_eq!(
            refused_condition["error"]["code"], "ASSET_RETIRED",
            "{refused_condition}"
        );

        let row: (String, Option<String>, Option<String>, i64) = sqlx::query_as(
            "SELECT lifecycle_status,placement,custodian_id,version FROM operational_assets WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(row, ("retired".into(), None, None, 4));
        let events: Vec<(String, i64)> = sqlx::query_as(
            "SELECT action,version FROM operational_asset_events WHERE asset_id=$1 ORDER BY version",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            events,
            vec![
                ("register".to_owned(), 1),
                ("place".to_owned(), 2),
                ("retire-request".to_owned(), 3),
                ("retire-approve".to_owned(), 4),
            ]
        );
        let retained: (i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*) FROM command_receipts WHERE command_id IN ($1,$2,$3,$4)),\
             (SELECT count(*) FROM audit_events WHERE command_id IN ($1,$2,$3,$4)),\
             (SELECT count(*) FROM outbox_events WHERE command_id IN ($1,$2,$3,$4))",
        )
        .bind(&create_key)
        .bind(&place_key)
        .bind(&request_key)
        .bind(&approve_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (4, 4, 4));
    })
    .await;
}

#[tokio::test]
async fn arace15_production_depreciation_concurrent_exact_retry_at_most_one_effect() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        panic!("ARACE15_PRODUCTION_DEPRECIATION_CONCURRENT_RETRY_PG_REQUIRED: ERPX_TEST_ADMIN_URL absent; refusing silent skip");
    }
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let pool = p.system.holdings[0].raw();
        let run = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos().to_string())
            .unwrap_or_else(|_| "0".to_owned());
        seed(&p, &run).await;
        let all_modules = "[\"finance\",\"assets\",\"maintenance\"]";
        let full_perms: [&str; 8] = [
            "finance.read",
            "finance.write",
            "finance.approve",
            "records.read",
            "records.write",
            "module.assets.read",
            "module.finance.read",
            "module.maintenance.read",
        ];
        deny_grant(&p, 2, &full_perms, all_modules, 4).await;
        let accum = format!("accum-arace15-{run}");
        let expense = format!("expense-arace15-{run}");
        sqlx::query(
            "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) VALUES($1,'company','chart','101','Accumulated Depreciation','asset',0,0),($2,'company','chart','500','Depreciation Expense','expense',0,0)",
        )
        .bind(&accum)
        .bind(&expense)
        .execute(pool)
        .await
        .unwrap();
        let addr = serve(
            deny_financial_command_router(&p).merge(production_depreciate_router(&p)),
        )
        .await;
        let asset = dep50_seed_in_service(&p, addr, &run, "arace15", &accum, &expense).await;
        let dep_key = format!("arace15-depreciate-{run}");
        let dep_path = format!("/api/v1/holdings/acme/finance/assets/{asset}/depreciate");
        let dep_body =
            serde_json::json!({"expectedVersion": 2, "periodId": "period", "entryDate": "2026-01-31"})
                .to_string();
        let source = format!("{asset}:2026-01");
        let mut first_headers = hdrs(&p, "4", Some(&dep_key));
        first_headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let mut second_headers = hdrs(&p, "4", Some(&dep_key));
        second_headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let (first, second) = tokio::join!(
            call(addr, "POST", &dep_path, first_headers, Some(dep_body.clone())),
            call(addr, "POST", &dep_path, second_headers, Some(dep_body.clone())),
        );
        let results = [first, second];
        assert!(
            results.iter().any(|(status, _)| *status == 200),
            "ARACE15_NO_WINNER: {results:?}"
        );
        let winner = results
            .iter()
            .find(|(status, _)| *status == 200)
            .map(|(_, body)| body.clone())
            .expect("winner present");
        assert_eq!(winner["data"]["status"], "posted", "{winner}");
        assert_eq!(winner["data"]["version"], 3, "{winner}");
        assert_eq!(winner["data"]["amount"], "400.00", "{winner}");
        assert!(
            !winner["data"]["journalId"].as_str().unwrap_or_default().is_empty(),
            "{winner}"
        );
        for (status, body) in &results {
            if *status == 200 {
                assert_eq!(body["data"], winner["data"], "ARACE15_DIVERGENT_SUCCESS: {body}");
            } else {
                assert!(
                    matches!(status, 409 | 503),
                    "ARACE15_LOSER_NOT_FAIL_CLOSED: {status} {body}"
                );
            }
        }
        let money: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$1").bind(&source).fetch_one(pool).await.unwrap();
        assert_eq!(money, 1, "ARACE15_RACE_MONEY");
        let ledger: (i64, i64, i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM finance_asset_depreciations WHERE asset_id=$1),(SELECT count(*)::bigint FROM finance_journals WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$2),(SELECT count(*)::bigint FROM command_receipts WHERE command_id=$3),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$3),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$3),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$3)").bind(&asset).bind(&source).bind(&dep_key).fetch_one(pool).await.unwrap();
        assert_eq!(ledger, (1, 1, 1, 1, 1, 1), "ARACE15_RACE_LEDGER");
        let (version, accumulated, asset_status): (i64, i64, String) = sqlx::query_as("SELECT version,accumulated_depreciation_minor,status FROM finance_assets WHERE id=$1 AND company_id='company'").bind(&asset).fetch_one(pool).await.unwrap();
        assert_eq!((version, accumulated), (3, 40000), "ARACE15_RACE_ASSET");
        assert_eq!(asset_status, "in_service", "ARACE15_RACE_ASSET_STATUS");
        let mut headers = hdrs(&p, "4", Some(&dep_key));
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, reread) = call(addr, "POST", &dep_path, headers, Some(dep_body.clone())).await;
        assert_eq!(status, 200, "ARACE15_REREAD_STATUS: {reread}");
        assert_eq!(reread["data"], winner["data"], "ARACE15_REREAD_DATA: {reread}");
        let changed_body =
            serde_json::json!({"expectedVersion": 2, "periodId": "period-changed", "entryDate": "2026-01-31"})
                .to_string();
        let mut headers = hdrs(&p, "4", Some(&dep_key));
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, changed) = call(addr, "POST", &dep_path, headers, Some(changed_body)).await;
        assert_eq!(status, 409, "ARACE15_CHANGED_STATUS: {changed}");
        assert_eq!(
            changed["error"]["code"], "IDEMPOTENCY_CONFLICT",
            "ARACE15_CHANGED_CODE: {changed}"
        );
        let money_after: i64 = sqlx::query_scalar("SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='company' AND source_type='asset_depreciation' AND source_id=$1").bind(&source).fetch_one(pool).await.unwrap();
        assert_eq!(money_after, 1, "ARACE15_AFTER_REREAD_MONEY");
        let ledger_after: (i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id=$1),(SELECT count(*)::bigint FROM audit_events WHERE command_id=$1),(SELECT count(*)::bigint FROM outbox_events WHERE command_id=$1),(SELECT count(*)::bigint FROM finance_asset_events WHERE command_id=$1)").bind(&dep_key).fetch_one(pool).await.unwrap();
        assert_eq!(ledger_after, (1, 1, 1, 1), "ARACE15_AFTER_REREAD_LEDGER");
    })
    .await;
}
