#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_collaboration_server::public::inbox_http::{InboxHttpTarget, inbox_router_with_write};
use erpx_collaboration_server::public::inbox_post_http::InboxWriteTarget;
use erpx_platform_composition::collaboration::{
    InboxBackend, InboxService, InboxWriteBackend, SocialConfiguration,
};
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

fn hdrs(
    token: &str,
    assignment: &str,
    assignment_version: &str,
    key: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        (
            "cookie".to_owned(),
            format!("__Host-erpx-product={token}"),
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
    let service = Arc::new(InboxService::new(
        p.authorizer.clone(),
        SocialConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    ));
    let policy = Arc::new(review::account::fixture::account::policy());
    inbox_router_with_write(
        vec![InboxHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(InboxBackend::new(
                policy.clone(),
                Arc::new(FinanceJournalReadScopeHeaders),
                service.clone(),
            )),
        }],
        vec![InboxWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(InboxWriteBackend::new(
                policy,
                Arc::new(FinanceJournalReadScopeHeaders),
                service,
            )),
        }],
    )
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
        "UPDATE assignments SET modules_json='[\"finance\",\"collaboration\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"finance\",\"collaboration\"]' WHERE id='finance-fixture-b'",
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

fn json_headers(headers: &mut Vec<(String, String)>) {
    headers.push((
        "content-type".to_owned(),
        "application/json".to_owned(),
    ));
}

#[tokio::test]
async fn apps_live_notice_round_trip_and_denied_broadcast() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "inbox.notice.broadcast",
                "module.finance.read",
            ],
            4,
        )
        .await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();

        let mut nh = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("apps-live-notice-1"),
        );
        json_headers(&mut nh);
        let (status, sent) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/inbox/notices",
            nh,
            Some(
                serde_json::json!({
                    "title": "Live notice",
                    "body": "Live round trip",
                    "recipients": ["fixture-b"]
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{sent}");
        let id = sent["data"]["id"].as_str().expect("notice id").to_owned();
        assert_eq!(id, "notice-apps-live-notice-1", "{sent}");
        assert_eq!(sent["data"]["recipientCount"], 1, "{sent}");

        let (status, notices) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/inbox/notices",
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{notices}");
        let rows = notices["data"].as_array().expect("notices array");
        assert_eq!(rows.len(), 1, "{notices}");
        assert_eq!(rows[0]["id"], id, "{notices}");
        assert_eq!(rows[0]["title"], "Live notice", "{notices}");
        assert_eq!(rows[0]["accepted_count"], 1, "{notices}");
        assert_eq!(rows[0]["delivered_count"], 1, "{notices}");

        let (status, notice) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/inbox/notices/{id}"),
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{notice}");
        assert_eq!(notice["data"]["id"], id, "{notice}");
        assert_eq!(notice["data"]["body"], "Live round trip", "{notice}");
        assert_eq!(notice["data"]["acceptedCount"], 1, "{notice}");
        assert_eq!(notice["data"]["completedCount"], 1, "{notice}");

        let (status, page) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/inbox/notifications",
            hdrs(&reviewer, "finance-fixture-b", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{page}");
        let items = page["data"]["items"].as_array().expect("inbox items");
        assert_eq!(items.len(), 1, "{page}");
        let delivery = items[0]["id"].as_str().expect("delivery id").to_owned();
        assert_eq!(items[0]["sourceType"], "notice", "{page}");
        assert_eq!(items[0]["sourceId"], id, "{page}");
        assert_eq!(items[0]["readAt"], serde_json::Value::Null, "{page}");
        assert!(
            items[0]["message"]
                .as_str()
                .expect("notice preview")
                .contains("Live notice"),
            "{page}"
        );

        let stored: (String, String, String, i64) = sqlx::query_as(
            "SELECT title,body,sender_user_id,recipient_count::bigint FROM inbox_notices \
             WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            stored,
            (
                "Live notice".into(),
                "Live round trip".into(),
                "fixture-a".into(),
                1
            )
        );
        let pending: (String, String, Option<i64>) = sqlx::query_as(
            "SELECT d.id,d.user_id,d.read_at FROM inbox_deliveries d \
             JOIN inbox_events e ON e.id=d.event_id \
             WHERE e.event_key=$1 AND d.company_id='company'",
        )
        .bind(format!("notice:{id}"))
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(pending.0, delivery);
        assert_eq!(pending.1, "fixture-b");
        assert_eq!(pending.2, None);

        let mut sh = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("apps-live-notice-read-1"),
        );
        json_headers(&mut sh);
        let (status, stated) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/inbox/notifications/{delivery}/state"),
            sh,
            Some(serde_json::json!({"read": true}).to_string()),
        )
        .await;
        assert_eq!(status, 200, "{stated}");
        assert_eq!(stated["data"]["id"], delivery, "{stated}");
        assert_eq!(stated["data"]["archivedAt"], serde_json::Value::Null, "{stated}");
        let read_at = stated["data"]["readAt"].as_i64().expect("read stamp");

        let (status, page) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/inbox/notifications?view=all",
            hdrs(&reviewer, "finance-fixture-b", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{page}");
        let items = page["data"]["items"].as_array().expect("inbox items");
        assert_eq!(items.len(), 1, "{page}");
        assert_eq!(items[0]["id"], delivery, "{page}");
        assert_eq!(items[0]["readAt"], read_at, "{page}");

        let stamped: Option<i64> =
            sqlx::query_scalar("SELECT read_at FROM inbox_deliveries WHERE id=$1")
                .bind(&delivery)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(stamped, Some(read_at));

        grant(
            &p,
            3,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "module.finance.read",
            ],
            5,
        )
        .await;

        let mut bh = hdrs(
            &maker,
            "finance-fixture-a",
            "5",
            Some("apps-live-denied-broadcast"),
        );
        json_headers(&mut bh);
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/inbox/notices",
            bh,
            Some(
                serde_json::json!({
                    "title": "Denied broadcast",
                    "body": "No broadcast permission",
                    "audience": {"kind": "company", "id": "company"}
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 403, "{denied}");
        assert_eq!(denied["error"]["code"], "BROADCAST_FORBIDDEN", "{denied}");

        let mut dh = hdrs(
            &maker,
            "finance-fixture-a",
            "5",
            Some("apps-live-denied-state"),
        );
        json_headers(&mut dh);
        let (status, denied_state) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/inbox/notifications/{delivery}/state"),
            dh,
            Some(serde_json::json!({"read": false}).to_string()),
        )
        .await;
        assert_eq!(status, 404, "{denied_state}");
        assert_eq!(
            denied_state["error"]["code"], "INBOX_ITEM_NOT_FOUND",
            "{denied_state}"
        );

        let counts: (i64, i64, Option<i64>) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM inbox_notices WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM inbox_deliveries WHERE company_id='company'),\
             (SELECT read_at FROM inbox_deliveries WHERE id=$1)",
        )
        .bind(&delivery)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(counts, (1, 1, Some(read_at)));

        let (status, page) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/inbox/notifications?view=all",
            hdrs(&reviewer, "finance-fixture-b", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{page}");
        assert_eq!(page["data"]["items"].as_array().unwrap().len(), 1, "{page}");
        assert_eq!(page["data"]["items"][0]["readAt"], read_at, "{page}");
    })
    .await;
}

