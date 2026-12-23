#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_platform_composition::{
    finance_journal_create::{FinanceJournalCreateConfiguration, FinanceJournalCreateService},
    finance_journal_create_http::{FinanceJournalCreateTarget, finance_journal_create_router},
    finance_journal_detail::{FinanceJournalDetailService, FinanceJournalReadConfiguration},
    finance_journal_detail_http::{
        FinanceJournalReadScopeHeaders, FinanceJournalReadTarget, finance_journal_read_router,
    },
    finance_journal_review::FinanceJournalEnvironment,
};
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

fn hdrs(token: &str, assignment: &str, key: Option<&str>) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        ("cookie".to_owned(), format!("__Host-erpx-product={token}")),
        ("x-erpx-context-company".to_owned(), "company".to_owned()),
        (
            "x-erpx-context-assignment".to_owned(),
            assignment.to_owned(),
        ),
        ("x-erpx-context-revision".to_owned(), "7".to_owned()),
        (
            "x-erpx-context-assignment-version".to_owned(),
            "3".to_owned(),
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
    let holding = HoldingId::new("h001").unwrap();
    let company = CompanyId::new("company").unwrap();
    let catalogue = Arc::new(current_package_catalogue().unwrap());
    let create = finance_journal_create_router(
        Arc::new(review::account::fixture::account::policy()),
        review::account::fixture::account::holding_registry(),
        Arc::new(FinanceJournalReadScopeHeaders),
        vec![FinanceJournalCreateTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            service: Arc::new(FinanceJournalCreateService::new(
                p.authorizer.clone(),
                FinanceJournalCreateConfiguration::new(
                    FinanceJournalEnvironment::Development,
                    holding.clone(),
                    company.clone(),
                    catalogue.clone(),
                )
                .unwrap(),
                p.system.scenario.clock.clone(),
            )),
        }],
    )
    .unwrap();
    let read = finance_journal_read_router(
        Arc::new(review::account::fixture::account::policy()),
        review::account::fixture::account::holding_registry(),
        Arc::new(FinanceJournalReadScopeHeaders),
        vec![FinanceJournalReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            service: Arc::new(FinanceJournalDetailService::new(
                p.authorizer.clone(),
                FinanceJournalReadConfiguration::new(
                    FinanceJournalEnvironment::Development,
                    holding,
                    company,
                    catalogue,
                )
                .unwrap(),
                p.system.scenario.clock.clone(),
            )),
        }],
    )
    .unwrap();
    create.merge(read)
}

async fn seed(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO company_money_settings(company_id,default_currency,updated_by,updated_at) \
         VALUES('company','THB','fixture-a',0) ON CONFLICT(company_id) DO UPDATE SET default_currency='THB';\
         INSERT INTO company_currency_scales(company_id,currency,scale,configured_by,configured_at) \
         VALUES('company','THB',2,'fixture-a',0) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn revoke_write(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_finance_review',2,'[\"finance.read\",\"module.finance.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',1);\
         UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review'",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

fn body() -> String {
    serde_json::json!({
        "chartId": "chart",
        "periodId": "period",
        "entryDate": "2026-01-01",
        "currency": "THB",
        "memo": "Live round trip journal",
        "lines": [
            {"accountId": "cash", "debit": "100.00", "credit": "0"},
            {"accountId": "sales", "debit": "0", "credit": "100.00"}
        ]
    })
    .to_string()
}

#[tokio::test]
async fn finance_live_journal_create_re_read_replay_and_denied_role() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();

        let mut ch = hdrs(&maker, "finance-fixture-a", Some("finance-live-create-1"));
        ch.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/finance/journals",
            ch.clone(),
            Some(body()),
        )
        .await;
        assert_eq!(status, 201, "{created}");
        let id = created["data"]["id"].as_str().expect("journal id").to_owned();
        assert_eq!(id, "journal-finance-live-create-1", "{created}");
        assert_eq!(created["data"]["status"], "draft", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/finance/journals/{id}"),
            hdrs(&reviewer, "finance-fixture-b", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["context"]["userId"], "fixture-b", "{detail}");
        assert_eq!(detail["data"]["journal"]["id"], id, "{detail}");
        assert_eq!(detail["data"]["journal"]["status"], "draft", "{detail}");
        assert_eq!(detail["data"]["journal"]["version"], 1, "{detail}");
        let lines = detail["data"]["lines"].as_array().expect("journal lines");
        assert_eq!(lines.len(), 2, "{detail}");
        assert_eq!(lines[0]["ordinal"], 0, "{detail}");
        assert_eq!(lines[1]["ordinal"], 1, "{detail}");

        let row: (
            String,
            Option<String>,
            String,
            String,
            String,
            String,
            i64,
        ) = sqlx::query_as(
            "SELECT source_type,source_id,memo,status,currency,created_by,version::bigint \
             FROM finance_journals WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "manual".into(),
                None,
                "Live round trip journal".into(),
                "draft".into(),
                "THB".into(),
                "fixture-a".into(),
                1,
            )
        );
        let db_lines: Vec<(String, i64, i64)> = sqlx::query_as(
            "SELECT account_id,debit_minor,credit_minor FROM finance_journal_lines \
             WHERE journal_id=$1 ORDER BY ordinal",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            db_lines,
            vec![("cash".into(), 100_00, 0), ("sales".into(), 0, 100_00)]
        );
        let retained: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id='finance-live-create-1'),\
             (SELECT count(*)::bigint FROM audit_events WHERE command_id='finance-live-create-1'),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id='finance-live-create-1')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, (1, 1, 1, 1));

        let (status, replayed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/finance/journals",
            ch,
            Some(body()),
        )
        .await;
        assert_eq!(status, 201, "{replayed}");
        assert_eq!(replayed["data"]["id"], id, "{replayed}");
        assert_eq!(replayed["data"]["version"], 1, "{replayed}");
        let after_replay: (i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM finance_journal_lines WHERE journal_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id='finance-live-create-1')",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after_replay, (1, 2, 1));

        let mut fh = hdrs(&maker, "finance-fixture-a", Some("finance-live-create-1"));
        for (name, value) in &mut fh {
            if name == "x-erpx-context-company" {
                *value = "other-company".to_owned();
            }
        }
        fh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, foreign) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/finance/journals",
            fh,
            Some(body()),
        )
        .await;
        assert_eq!(status, 403, "{foreign}");
        assert_eq!(
            foreign["error"]["code"], "FINANCE_CURRENT_AUTHORITY_REQUIRED",
            "{foreign}"
        );

        let after_foreign: (i64, i64, i64, i64, i64, String, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM finance_journals WHERE company_id='other-company'),\
             (SELECT count(*)::bigint FROM finance_journal_lines WHERE journal_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id='finance-live-create-1'),\
             (SELECT count(*)::bigint FROM audit_events WHERE command_id='finance-live-create-1'),\
             (SELECT status FROM finance_journals WHERE id=$1 AND company_id='company'),\
             (SELECT version::bigint FROM finance_journals WHERE id=$1 AND company_id='company')",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after_foreign, (1, 0, 2, 1, 1, "draft".into(), 1));

        revoke_write(&p).await;

        let mut dh = hdrs(&maker, "finance-fixture-a", Some("finance-live-denied-1"));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/finance/journals",
            dh,
            Some(body()),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let after_denied: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT \
             (SELECT count(*)::bigint FROM finance_journals WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM finance_journals WHERE id='journal-finance-live-denied-1'),\
             (SELECT count(*)::bigint FROM finance_journal_lines WHERE journal_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id='finance-live-denied-1')",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after_denied, (1, 0, 2, 0));

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/finance/journals/{id}"),
            hdrs(&reviewer, "finance-fixture-b", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["journal"]["id"], id, "{detail}");
        assert_eq!(detail["data"]["journal"]["version"], 1, "{detail}");
    })
    .await;
}
