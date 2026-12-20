#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_assets_server::public::asset_http::{AssetHttpTarget, asset_router};
use erpx_platform_composition::asset_http::{
    AssetHttpConfiguration, AssetHttpService, FinanceAssetCost,
};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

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
                2,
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
        assert_eq!(events, vec![("register".into(), 1), ("place".into(), 2)]);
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
             (SELECT count(*) FROM command_receipts WHERE command_id IN ($1,$2)),\
             (SELECT count(*) FROM audit_events WHERE command_id IN ($1,$2)),\
             (SELECT count(*) FROM outbox_events WHERE command_id IN ($1,$2))",
        )
        .bind(&create_key)
        .bind(&place_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (2, 2, 2));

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
                    "expectedVersion": placed_version,
                    "placement": "Denied desk",
                    "custodianId": "fixture-a",
                    "reason": "Denied placement"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 403, "{denied_place}");

        let after: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*)::bigint FROM operational_assets WHERE company_id='company'),\
             (SELECT version::bigint FROM operational_assets WHERE id=$1),\
             (SELECT count(*)::bigint FROM operational_asset_events WHERE asset_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ($2,$3)),\
             (SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='operational_asset' AND source_id=$1)",
        )
        .bind(&id)
        .bind(&denied_create_key)
        .bind(&denied_place_key)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, 2, 2, 0, 1));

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
        assert_eq!(detail["data"]["asset"]["version"], 2, "{detail}");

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
    })
    .await;
}


