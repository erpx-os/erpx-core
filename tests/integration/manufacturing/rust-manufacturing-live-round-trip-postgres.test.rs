#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_manufacturing_server::public::bom_http::{BomHttpTarget, bom_router};
use erpx_manufacturing_server::public::specification::{SpecificationHttpTarget, specification_router};
use erpx_platform_composition::field_service_reservation_read_http::FieldServiceReadScopeHeaders;
use erpx_platform_composition::manufacturing::{ManufacturingBackend, ManufacturingConfiguration, ManufacturingService};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

fn hdrs(
    token: &erpx_identity_access_server::public::OpaqueSecret,
    assignment: &str,
    assignment_version: &str,
    key: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        (
            "cookie".to_owned(),
            format!("__Host-erpx-product={}", token.expose()),
        ),
        ("x-erpx-context-company".to_owned(), "company".to_owned()),
        (
            "x-erpx-context-assignment".to_owned(),
            assignment.to_owned(),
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
    let service = ManufacturingService::new(
        p.authorizer.clone(),
        ManufacturingConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let backend = Arc::new(ManufacturingBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        Arc::new(service),
    ));
    specification_router(vec![SpecificationHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    }])
    .unwrap()
    .merge(
        bom_router(vec![BomHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap(),
    )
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
        "UPDATE assignments SET modules_json='[\"finance\",\"manufacturing\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"finance\",\"manufacturing\"]' WHERE id='finance-fixture-b'",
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

async fn seed(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('branch','branch','branch','Branch','company','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) \
         VALUES('output','company','OUT','Bounded output','each',1000,0,'active',1),\
         ('material-a','company','MA','Material A','each',100,0,'active',1),\
         ('material-b','company','MB','Material B','each',250,0,'active',1) ON CONFLICT DO NOTHING;\
         INSERT INTO production_resources(id,company_id,branch_id,code,name,daily_minutes,work_weekdays_json,status,version,created_by,created_at,updated_at) \
         VALUES('resource','company','branch','CELL','Assembly cell',480,'[1,2,3,4,5]','active',1,'fixture-a',10,20) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

const CREATE_BODY: &str = r#"{"name":"Live assembly","mode":"bom","outputProductId":"output","batchQuantity":"10","expectedYieldBps":9800,"lines":[{"productId":"material-a","quantity":"1.5","substitutionGroup":"secondary"},{"productId":"material-b","quantity":"2.5"}],"operations":[{"resourceId":"resource","name":"Assemble","setupMinutes":5,"runMinutesPerBatch":30}]}"#;

#[tokio::test]
async fn manufacturing_live_specification_round_trip_and_denied_role() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "records.read",
                "records.write",
                "records.review",
                "module.manufacturing.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();

        let mut ch = hdrs(&p.maker_token, "finance-fixture-a", "4", Some("mfg-live-spec-1"));
        ch.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/manufacturing/specifications",
            ch,
            Some(CREATE_BODY.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("specification id").to_owned();
        assert_eq!(id, "mfg-spec-mfg-live-spec-1", "{created}");
        assert_eq!(created["data"]["status"], "draft", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");

        let mut ah = hdrs(
            &p.reviewer_token,
            "finance-fixture-b",
            "3",
            Some("mfg-live-spec-approve-1"),
        );
        ah.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, approved) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/specifications/{id}"),
            ah,
            Some(
                r#"{"action":"approve","expectedVersion":1,"reason":"Independent review of live specification."}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{approved}");
        assert_eq!(approved["data"]["id"], id, "{approved}");
        assert_eq!(approved["data"]["status"], "approved", "{approved}");
        assert_eq!(approved["data"]["version"], 2, "{approved}");

        let (status, read) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/manufacturing/specifications",
            hdrs(&p.maker_token, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{read}");
        let specs = read["data"]["specifications"].as_array().expect("specifications");
        assert_eq!(specs.len(), 1, "{read}");
        assert_eq!(specs[0]["id"], id, "{read}");
        assert_eq!(specs[0]["status"], "approved", "{read}");
        assert_eq!(specs[0]["version"], 2, "{read}");
        assert_eq!(specs[0]["created_by"], "fixture-a", "{read}");
        assert_eq!(specs[0]["reviewed_by"], "fixture-b", "{read}");
        assert_eq!(specs[0]["output_product_id"], "output", "{read}");
        assert_eq!(specs[0]["batch_quantity_milli"], 10_000, "{read}");
        assert_eq!(specs[0]["expected_yield_bps"], 9_800, "{read}");
        assert_eq!(specs[0]["lines"].as_array().unwrap().len(), 2, "{read}");
        assert_eq!(specs[0]["operations"].as_array().unwrap().len(), 1, "{read}");
        assert_eq!(specs[0]["operations"][0]["resource_name"], "Assembly cell", "{read}");

        let row: (String, i64, String, Option<String>, i64, i64) = sqlx::query_as(
            "SELECT status,version,created_by,reviewed_by,batch_quantity_milli,expected_yield_bps FROM manufacturing_specifications WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "approved".to_owned(),
                2,
                "fixture-a".to_owned(),
                Some("fixture-b".to_owned()),
                10_000,
                9_800
            )
        );
        let lines: Vec<(String, i64, i64, Option<String>)> = sqlx::query_as(
            "SELECT product_id,quantity_milli,ordinal,substitution_group FROM manufacturing_specification_lines WHERE specification_id=$1 ORDER BY ordinal",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            lines,
            vec![
                ("material-a".to_owned(), 1_500, 0, Some("secondary".to_owned())),
                ("material-b".to_owned(), 2_500, 1, None),
            ]
        );
        let operation: (String, i64, i64) = sqlx::query_as(
            "SELECT resource_id,setup_minutes,run_minutes_per_batch FROM manufacturing_specification_operations WHERE specification_id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(operation, ("resource".to_owned(), 5, 30));
        let evidence: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE record_id=$1),\
             (SELECT count(*)::bigint FROM audit_events WHERE record_id=$1 AND record_type='manufacturing_specification'),\
             (SELECT count(*)::bigint FROM outbox_events WHERE aggregate_id=$1 AND aggregate_type='manufacturing_specification')",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(evidence, (2, 2, 2));

        grant(
            &p,
            3,
            &["finance.read", "records.read", "module.manufacturing.read"],
            5,
        )
        .await;

        let mut dh = hdrs(&p.maker_token, "finance-fixture-a", "5", Some("mfg-live-denied-spec-1"));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/manufacturing/specifications",
            dh,
            Some(CREATE_BODY.to_owned()),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let mut dah = hdrs(
            &p.maker_token,
            "finance-fixture-a",
            "5",
            Some("mfg-live-denied-approve-1"),
        );
        dah.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied_approve) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/specifications/{id}"),
            dah,
            Some(
                r#"{"action":"approve","expectedVersion":2,"reason":"Denied approval attempt over live HTTP."}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 403, "{denied_approve}");

        let after: (i64, String, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM manufacturing_specifications WHERE company_id='company'),\
             (SELECT status FROM manufacturing_specifications WHERE id=$1),\
             (SELECT version::bigint FROM manufacturing_specifications WHERE id=$1),\
             (SELECT count(*)::bigint FROM manufacturing_specification_lines WHERE specification_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE record_id=$1)",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, "approved".to_owned(), 2, 2, 2));
    })
    .await;
}

#[tokio::test]
async fn manufacturing_live_specification_cas_stale_rejected_fresh_accepted() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "records.read",
                "records.write",
                "records.review",
                "module.manufacturing.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();

        let mut ch = hdrs(&p.maker_token, "finance-fixture-a", "4", Some("mfg-cas-create-1"));
        ch.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/manufacturing/specifications",
            ch,
            Some(CREATE_BODY.to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("specification id").to_owned();
        assert_eq!(created["data"]["status"], "draft", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");

        let mut ah = hdrs(
            &p.reviewer_token,
            "finance-fixture-b",
            "3",
            Some("mfg-cas-approve-1"),
        );
        ah.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, approved) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/specifications/{id}"),
            ah,
            Some(
                r#"{"action":"approve","expectedVersion":1,"reason":"Independent review of live specification."}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{approved}");
        assert_eq!(approved["data"]["status"], "approved", "{approved}");
        assert_eq!(approved["data"]["version"], 2, "{approved}");

        let mut sh = hdrs(
            &p.reviewer_token,
            "finance-fixture-b",
            "3",
            Some("mfg-cas-stale-approve"),
        );
        sh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, stale_approve) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/specifications/{id}"),
            sh,
            Some(
                r#"{"action":"approve","expectedVersion":1,"reason":"Stale approve attempt over live HTTP."}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 409, "{stale_approve}");
        assert_eq!(stale_approve["error"]["code"], "CONFLICT", "{stale_approve}");

        let mut rh = hdrs(&p.maker_token, "finance-fixture-a", "4", Some("mfg-cas-stale-retire"));
        rh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, stale_retire) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/specifications/{id}"),
            rh,
            Some(
                r#"{"action":"retire","expectedVersion":1,"reason":"Stale retire attempt over live HTTP."}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 409, "{stale_retire}");
        assert_eq!(stale_retire["error"]["code"], "CONFLICT", "{stale_retire}");

        let mut fh = hdrs(&p.maker_token, "finance-fixture-a", "4", Some("mfg-cas-retire-2"));
        fh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, retired) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/manufacturing/specifications/{id}"),
            fh,
            Some(
                r#"{"action":"retire","expectedVersion":2,"reason":"Fresh retire over live HTTP."}"#
                    .to_owned(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{retired}");
        assert_eq!(retired["data"]["status"], "retired", "{retired}");
        assert_eq!(retired["data"]["version"], 3, "{retired}");

        let row: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM manufacturing_specifications WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(row, ("retired".to_owned(), 3));

        let evidence: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE record_id=$1),\
             (SELECT count(*)::bigint FROM audit_events WHERE record_id=$1 AND record_type='manufacturing_specification'),\
             (SELECT count(*)::bigint FROM outbox_events WHERE aggregate_id=$1 AND aggregate_type='manufacturing_specification')",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(evidence, (3, 3, 3));
    })
    .await;
}
