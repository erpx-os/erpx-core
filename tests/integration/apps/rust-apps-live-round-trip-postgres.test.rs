#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_collaboration_server::public::inbox_http::{InboxHttpTarget, inbox_router_with_write};
use erpx_collaboration_server::public::inbox_post_http::InboxWriteTarget;
use erpx_collaboration_server::public::social_http::social_router;
use erpx_platform_composition::collaboration::{
    InboxBackend, InboxService, InboxWriteBackend, SocialBackend, SocialConfiguration, SocialService,
    social_target,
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
        ("cookie".to_owned(), format!("__Host-erpx-product={token}")),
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
    let social = Arc::new(SocialService::new(
        p.authorizer.clone(),
        SocialConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    ));
    let policy = Arc::new(review::account::fixture::account::policy());
    let inbox = inbox_router_with_write(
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
                policy.clone(),
                Arc::new(FinanceJournalReadScopeHeaders),
                service,
            )),
        }],
    )
    .unwrap();
    let social = social_router(vec![social_target(
        "acme.example.test".into(),
        "acme".into(),
        "https://acme.example.test".into(),
        Arc::new(SocialBackend::new(
            policy,
            Arc::new(FinanceJournalReadScopeHeaders),
            social,
        )),
    )])
    .unwrap();
    inbox.merge(social)
}

async fn grant(p: &review::Prepared, revision: i64, permissions: &[&str], version: i64) {
    grant_scoped(p, revision, permissions, "[\"holding\",\"branch\"]", version).await;
}

async fn grant_scoped(
    p: &review::Prepared,
    revision: i64,
    permissions: &[&str],
    scopes: &str,
    version: i64,
) {
    let pool = p.system.holdings[0].raw();
    sqlx::query(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',$2,$1::jsonb,'[]',$3::jsonb,'fixture',0)",
    )
    .bind(serde_json::to_string(&permissions).unwrap())
    .bind(revision)
    .bind(scopes)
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
    headers.push(("content-type".to_owned(), "application/json".to_owned()));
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
        let widened = sqlx::query(
            "UPDATE assignments SET \
             valid_from=LEAST(valid_from,floor(extract(epoch FROM clock_timestamp())*1000)::bigint-1000),\
             valid_until=GREATEST(valid_until,floor(extract(epoch FROM clock_timestamp())*1000)::bigint+3600000) \
             WHERE id IN ('finance-fixture-a','finance-fixture-b')",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(widened.rows_affected(), 2);
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();

        let mut nh = hdrs(&maker, "finance-fixture-a", "4", Some("apps-live-notice-1"));
        json_headers(&mut nh);
        let notice_body = serde_json::json!({
            "title": "Live notice",
            "body": "Live round trip",
            "recipients": ["fixture-b"]
        })
        .to_string();
        let (status, sent) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/inbox/notices",
            nh.clone(),
            Some(notice_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{sent}");
        let id = sent["data"]["id"].as_str().expect("notice id").to_owned();
        assert_eq!(id, "notice-apps-live-notice-1", "{sent}");
        assert_eq!(sent["data"]["recipientCount"], 1, "{sent}");

        let (status, replayed_notice) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/inbox/notices",
            nh,
            Some(notice_body),
        )
        .await;
        assert_eq!(status, 200, "{replayed_notice}");
        assert_eq!(replayed_notice["data"]["id"], id, "{replayed_notice}");
        assert_eq!(replayed_notice["data"]["recipientCount"], 1, "{replayed_notice}");

        let replay_counts: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM inbox_notices WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM inbox_deliveries WHERE company_id='company')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(replay_counts, (1, 1));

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
        assert_eq!(
            stated["data"]["archivedAt"],
            serde_json::Value::Null,
            "{stated}"
        );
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

        sqlx::query(
            "INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at) \
             VALUES('notice-foreign-company','other-company','fixture-a','Foreign notice','Foreign body','{\"kind\":\"named\",\"ids\":[\"fixture-b\"]}'::jsonb,1,1)",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) \
             VALUES('event-foreign-company','other-company','notice:notice-foreign-company','notice','notice-foreign-company',1,'fixture-a','notice','Foreign notice',1)",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at,read_at) \
             VALUES('delivery-foreign-company','event-foreign-company','other-company','fixture-b',1,NULL)",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) \
             VALUES('event-cross-company-target','company','notice:'||$1||':cross','notice',$1,1,'fixture-a','notice','Live notice',1)",
        )
        .bind(&id)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at,read_at) \
             VALUES('delivery-foreign-cross-event','event-cross-company-target','other-company','fixture-b',1,NULL)",
        )
        .execute(pool)
        .await
        .unwrap();

        let (status, notices) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/inbox/notices",
            hdrs(&maker, "finance-fixture-a", "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{notices}");
        let rows = notices["data"].as_array().expect("notices array");
        assert_eq!(rows.len(), 1, "{notices}");
        assert_eq!(rows[0]["id"], id, "{notices}");

        let (status, foreign_notice) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/inbox/notices/notice-foreign-company",
            hdrs(&maker, "finance-fixture-a", "5", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{foreign_notice}");
        assert_eq!(
            foreign_notice["error"]["code"], "NOTICE_NOT_FOUND",
            "{foreign_notice}"
        );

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

        let mut fh = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("apps-live-foreign-state"),
        );
        json_headers(&mut fh);
        let (status, denied_foreign) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/inbox/notifications/delivery-foreign-company/state",
            fh,
            Some(serde_json::json!({"read": true}).to_string()),
        )
        .await;
        assert_eq!(status, 404, "{denied_foreign}");
        assert_eq!(
            denied_foreign["error"]["code"], "INBOX_ITEM_NOT_FOUND",
            "{denied_foreign}"
        );

        let mut ch = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("apps-live-cross-state"),
        );
        json_headers(&mut ch);
        let (status, denied_cross) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/inbox/notifications/delivery-foreign-cross-event/state",
            ch,
            Some(serde_json::json!({"read": true}).to_string()),
        )
        .await;
        assert_eq!(status, 404, "{denied_cross}");
        assert_eq!(
            denied_cross["error"]["code"], "INBOX_ITEM_NOT_FOUND",
            "{denied_cross}"
        );

        let foreign: (String, Option<i64>, i64, i64, i64, Option<i64>, Option<i64>) =
            sqlx::query_as(
                "SELECT (SELECT title FROM inbox_notices WHERE id='notice-foreign-company'),\
             (SELECT read_at FROM inbox_deliveries WHERE id='delivery-foreign-company'),\
             (SELECT count(*)::bigint FROM inbox_notices WHERE company_id='other-company'),\
             (SELECT count(*)::bigint FROM inbox_deliveries WHERE company_id='other-company'),\
             (SELECT count(*)::bigint FROM inbox_notices WHERE company_id='company'),\
             (SELECT read_at FROM inbox_deliveries WHERE id=$1),\
             (SELECT read_at FROM inbox_deliveries WHERE id='delivery-foreign-cross-event')",
            )
            .bind(&delivery)
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(
            foreign,
            ("Foreign notice".into(), None, 1, 2, 1, Some(read_at), None)
        );
    })
    .await;
}

async fn widen(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    let widened = sqlx::query(
        "UPDATE assignments SET \
         valid_from=LEAST(valid_from,floor(extract(epoch FROM clock_timestamp())*1000)::bigint-1000),\
         valid_until=GREATEST(valid_until,floor(extract(epoch FROM clock_timestamp())*1000)::bigint+3600000) \
         WHERE id IN ('finance-fixture-a','finance-fixture-b')",
    )
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(widened.rows_affected(), 2);
}

fn scoped(
    token: &str,
    assignment: &str,
    assignment_version: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = hdrs(token, assignment, assignment_version, None);
    if let Some(branch) = branch {
        headers.push(("x-erpx-workspace-branch".to_owned(), branch.to_owned()));
    }
    if let Some(department) = department {
        headers.push((
            "x-erpx-workspace-department".to_owned(),
            department.to_owned(),
        ));
    }
    headers
}

fn feed_row(feed: &serde_json::Value, post_id: &str) -> serde_json::Value {
    feed["data"]["items"]
        .as_array()
        .expect("feed items")
        .iter()
        .find(|row| row["id"] == post_id || row["postId"] == post_id)
        .cloned()
        .unwrap_or_else(|| panic!("feed row {post_id}: {feed}"))
}

fn feed_has(feed: &serde_json::Value, post_id: &str) -> bool {
    feed["data"]["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .any(|row| row["id"] == post_id || row["postId"] == post_id)
        })
        .unwrap_or(false)
}

#[tokio::test]
async fn apps_live_post_feed_detail_comment_reaction_round_trip() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "records.write",
                "module.finance.read",
                "module.collaboration.read",
            ],
            4,
        )
        .await;
        let addr = serve(router(&p)).await;
        widen(&p).await;
        let pool = p.system.holdings[0].raw();
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();

        let mut ph = hdrs(&maker, "finance-fixture-a", "4", Some("apps-live-post-rt-1"));
        json_headers(&mut ph);
        let publish_body = serde_json::json!({
            "body": "Live post",
            "audience": "holding"
        })
        .to_string();
        let (status, sent) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/feed",
            ph.clone(),
            Some(publish_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{sent}");
        let post_id = sent["data"]["id"].as_str().expect("post id").to_owned();
        assert_eq!(sent["data"]["status"], "published", "{sent}");
        assert!(
            sent["data"]["version"].as_i64().expect("post version") >= 1,
            "{sent}"
        );

        let (status, replayed) = call(addr, "POST", "/api/v1/holdings/acme/feed", ph, Some(publish_body)).await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], post_id, "{replayed}");

        let stored: (String, String, String) = sqlx::query_as(
            "SELECT body,state,audience_kind FROM social_posts \
             WHERE id=$1 AND company_id='company'",
        )
        .bind(&post_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            stored,
            ("Live post".into(), "published".into(), "company".into())
        );
        let post_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM social_posts WHERE company_id='company'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(post_count, 1);

        let (status, feed) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/feed",
            hdrs(&reviewer, "finance-fixture-b", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{feed}");
        let row = feed_row(&feed, &post_id);
        assert_eq!(row["audience"], "Holding", "{feed}");
        assert_eq!(row["body"], "Live post", "{feed}");
        assert_eq!(row["appreciated"], false, "{feed}");
        assert_eq!(row["appreciationCount"], 0, "{feed}");
        assert_eq!(row["commentCount"], 0, "{feed}");

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/posts/{post_id}"),
            hdrs(&reviewer, "finance-fixture-b", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["id"], post_id, "{detail}");
        assert_eq!(detail["data"]["audience_kind"], "company", "{detail}");
        assert_eq!(detail["data"]["body"], "Live post", "{detail}");
        assert_eq!(detail["data"]["appreciated"], false, "{detail}");
        assert_eq!(detail["data"]["appreciationCount"], 0, "{detail}");
        assert_eq!(detail["data"]["commentCount"], 0, "{detail}");

        let mut ch = hdrs(&reviewer, "finance-fixture-b", "3", Some("apps-live-comment-rt-1"));
        json_headers(&mut ch);
        let (status, commented) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/feed/{post_id}/comments"),
            ch,
            Some(serde_json::json!({"body": "Live comment"}).to_string()),
        )
        .await;
        assert_eq!(status, 200, "{commented}");
        let comment_id = commented["data"]["id"]
            .as_str()
            .expect("comment id")
            .to_owned();
        assert_eq!(commented["data"]["status"], "published", "{commented}");

        let stored_comment: (String, String, String) = sqlx::query_as(
            "SELECT body,state,post_id FROM social_comments WHERE id=$1",
        )
        .bind(&comment_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            stored_comment,
            (
                "Live comment".into(),
                "published".into(),
                post_id.clone()
            )
        );

        let (status, comments) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/posts/{post_id}/comments"),
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{comments}");
        let comment_items = comments["data"]["items"]
            .as_array()
            .expect("comment items");
        assert!(
            comment_items
                .iter()
                .any(|item| item["id"] == comment_id),
            "{comments}"
        );

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/posts/{post_id}"),
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["commentCount"], 1, "{detail}");
        let detail_comments = detail["data"]["comments"]
            .as_array()
            .expect("detail comments");
        assert!(
            detail_comments
                .iter()
                .any(|item| item["id"] == comment_id),
            "{detail}"
        );

        let mut mh = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("apps-live-missing-comment-rt"),
        );
        json_headers(&mut mh);
        let (status, missing) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/feed/post-does-not-exist/comments",
            mh,
            Some(serde_json::json!({"body": "Nowhere"}).to_string()),
        )
        .await;
        assert_eq!(status, 404, "{missing}");

        let mut rh = hdrs(&reviewer, "finance-fixture-b", "3", Some("apps-live-reaction-rt-1"));
        json_headers(&mut rh);
        let (status, reacted) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/feed/{post_id}/reactions"),
            rh,
            Some(serde_json::json!({"active": true}).to_string()),
        )
        .await;
        assert_eq!(status, 200, "{reacted}");
        assert_eq!(reacted["data"]["id"], post_id, "{reacted}");
        assert_eq!(reacted["data"]["status"], "active", "{reacted}");

        let reactions: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM social_reactions WHERE post_id=$1")
                .bind(&post_id)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(reactions, 1);

        let (status, feed) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/feed",
            hdrs(&reviewer, "finance-fixture-b", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{feed}");
        let row = feed_row(&feed, &post_id);
        assert_eq!(row["audience"], "Holding", "{feed}");
        assert_eq!(row["appreciated"], true, "{feed}");
        assert_eq!(row["appreciationCount"], 1, "{feed}");
        assert_eq!(row["commentCount"], 1, "{feed}");

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/posts/{post_id}"),
            hdrs(&reviewer, "finance-fixture-b", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["audience_kind"], "company", "{detail}");
        assert_eq!(detail["data"]["appreciated"], true, "{detail}");
        assert_eq!(detail["data"]["appreciationCount"], 1, "{detail}");
        assert_eq!(detail["data"]["commentCount"], 1, "{detail}");

        let (status, thread) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/feed/{post_id}"),
            hdrs(&reviewer, "finance-fixture-b", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{thread}");
        let thread_row = thread["data"]["posts"]
            .as_array()
            .expect("thread posts")
            .iter()
            .find(|row| row["id"] == post_id)
            .cloned()
            .unwrap_or_else(|| panic!("thread row {post_id}: {thread}"));
        assert_eq!(thread_row["audience"], "Holding", "{thread}");
        assert_eq!(thread_row["appreciated"], true, "{thread}");
        assert_eq!(thread_row["appreciationCount"], 1, "{thread}");
        assert_eq!(thread_row["commentCount"], 1, "{thread}");

        grant(
            &p,
            3,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "module.finance.read",
                "module.collaboration.read",
            ],
            5,
        )
        .await;

        let mut dp = hdrs(&maker, "finance-fixture-a", "5", Some("apps-live-denied-post-rt"));
        json_headers(&mut dp);
        let (status, denied_post) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/feed",
            dp,
            Some(
                serde_json::json!({
                    "body": "Denied post",
                    "audience": "holding"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 403, "{denied_post}");

        let mut dc = hdrs(
            &maker,
            "finance-fixture-a",
            "5",
            Some("apps-live-denied-comment-rt"),
        );
        json_headers(&mut dc);
        let (status, denied_comment) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/feed/{post_id}/comments"),
            dc,
            Some(serde_json::json!({"body": "Denied comment"}).to_string()),
        )
        .await;
        assert_eq!(status, 403, "{denied_comment}");

        let mut dr = hdrs(
            &maker,
            "finance-fixture-a",
            "5",
            Some("apps-live-denied-reaction-rt"),
        );
        json_headers(&mut dr);
        let (status, denied_reaction) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/feed/{post_id}/reactions"),
            dr,
            Some(serde_json::json!({"active": true}).to_string()),
        )
        .await;
        assert_eq!(status, 403, "{denied_reaction}");

        let counts: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM social_posts WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM social_comments WHERE post_id=$1),\
             (SELECT count(*)::bigint FROM social_reactions WHERE post_id=$1)",
        )
        .bind(&post_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(counts, (1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn apps_live_notices_beyond_fifty_without_duplicates() {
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
        widen(&p).await;
        let pool = p.system.holdings[0].raw();
        let maker = p.maker_token.expose().to_owned();

        let mut nh = hdrs(&maker, "finance-fixture-a", "4", Some("apps-live-bulk-anchor-1"));
        json_headers(&mut nh);
        let (status, sent) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/inbox/notices",
            nh,
            Some(
                serde_json::json!({
                    "title": "Anchor notice",
                    "body": "Bulk anchor",
                    "recipients": ["fixture-b"]
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 200, "{sent}");
        let anchor_id = sent["data"]["id"].as_str().expect("notice id").to_owned();
        assert_eq!(anchor_id, "notice-apps-live-bulk-anchor-1", "{sent}");

        let anchor_created: i64 =
            sqlx::query_scalar("SELECT created_at FROM inbox_notices WHERE id=$1")
                .bind(&anchor_id)
                .fetch_one(pool)
                .await
                .unwrap();
        let now = anchor_created;
        sqlx::query(
            "INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at) \
             SELECT 'notice-bulk-'||lpad(g::text,3,'0'),'company','fixture-a','Bulk notice '||g,'Bulk body '||g,\
             '{\"kind\":\"named\",\"ids\":[\"fixture-b\"]}'::jsonb,1,$1+g FROM generate_series(1,54) g",
        )
        .bind(now)
        .execute(pool)
        .await
        .unwrap();

        let seeded: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM inbox_notices \
             WHERE company_id='company' AND sender_user_id='fixture-a'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(seeded, 55);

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
        assert_eq!(rows.len(), 55, "{notices}");
        let ids: std::collections::HashSet<&str> = rows
            .iter()
            .map(|row| row["id"].as_str().expect("notice row id"))
            .collect();
        assert_eq!(ids.len(), rows.len(), "{notices}");
        assert!(ids.contains(anchor_id.as_str()), "{notices}");
        assert!(ids.contains("notice-bulk-001"), "{notices}");
        assert!(ids.contains("notice-bulk-054"), "{notices}");
        assert_eq!(rows[0]["id"], "notice-bulk-054", "{notices}");
        assert_eq!(rows[rows.len() - 1]["id"], anchor_id, "{notices}");

        let (status, notice) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/inbox/notices/notice-bulk-027",
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{notice}");
        assert_eq!(notice["data"]["id"], "notice-bulk-027", "{notice}");
        assert_eq!(notice["data"]["title"], "Bulk notice 27", "{notice}");
    })
    .await;
}

#[tokio::test]
async fn apps_live_department_audience_list_detail_and_foreign_denial() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_scoped(
            &p,
            2,
            &[
                "finance.read",
                "finance.approve",
                "records.read",
                "records.write",
                "module.finance.read",
                "module.collaboration.read",
            ],
            "[\"holding\",\"branch\",\"department\"]",
            4,
        )
        .await;
        let addr = serve(router(&p)).await;
        widen(&p).await;
        let pool = p.system.holdings[0].raw();
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();

        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
             VALUES('branch-ap05','branch','north-ap05','North AP05','company','company','branch-ap05','active'),\
             ('dept-ap05','department','payroll-ap05','Payroll','branch-ap05','company','branch-ap05','active')",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE assignments SET scope_kind='department',scope_node_id='dept-ap05',version=4 \
             WHERE id='finance-fixture-b'",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "UPDATE active_work_contexts SET assignment_version=4 \
             WHERE assignment_id='finance-fixture-b'",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind,scope_node_id) \
             SELECT 'finance-fixture-b-company',user_id,role,'[\"finance\",\"collaboration\"]',company_id,valid_from,valid_until,4,'holding',NULL \
             FROM assignments WHERE id='finance-fixture-b'",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO social_posts(id,kind,author_id,author_name,company_id,branch_id,department_id,body,linked_module,linked_record_id,linked_record_label,state,version,last_command_id,created_at,updated_at,audience_kind,audience_id,purpose,mentions_json) \
             VALUES('post-ap05-dept','team','fixture-a','Fixture A','company',NULL,'dept-ap05','Department post',NULL,NULL,NULL,'published',1,'ap05-dept-seed',1,1,'department','dept-ap05','update','[]')",
        )
        .execute(pool)
        .await
        .unwrap();

        let dept_reviewer = scoped(
            &reviewer,
            "finance-fixture-b",
            "4",
            Some("north-ap05"),
            Some("payroll-ap05"),
        );
        let (status, feed) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/feed",
            dept_reviewer.clone(),
            None,
        )
        .await;
        assert_eq!(status, 200, "{feed}");
        let row = feed_row(&feed, "post-ap05-dept");
        assert_eq!(row["audience"], "Branch", "{feed}");
        assert_eq!(row["branchId"], serde_json::Value::Null, "{feed}");
        assert_eq!(row["body"], "Department post", "{feed}");

        let (status, detail) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/posts/post-ap05-dept",
            dept_reviewer.clone(),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["id"], "post-ap05-dept", "{detail}");
        assert_eq!(detail["data"]["audience_kind"], "department", "{detail}");
        assert_eq!(detail["data"]["department_id"], "dept-ap05", "{detail}");
        assert_eq!(detail["data"]["branch_id"], serde_json::Value::Null, "{detail}");
        assert_eq!(detail["data"]["audienceLabel"], "Department · Payroll", "{detail}");
        assert_eq!(detail["data"]["author_id"], "fixture-a", "{detail}");

        let (status, thread) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/feed/post-ap05-dept",
            dept_reviewer.clone(),
            None,
        )
        .await;
        assert_eq!(status, 200, "{thread}");
        let thread_row = thread["data"]["posts"]
            .as_array()
            .expect("thread posts")
            .iter()
            .find(|row| row["id"] == "post-ap05-dept")
            .cloned()
            .unwrap_or_else(|| panic!("thread row post-ap05-dept: {thread}"));
        assert_eq!(thread_row["audience"], "Branch", "{thread}");

        let switched = sqlx::query(
            "UPDATE active_work_contexts SET assignment_id='finance-fixture-b-company',assignment_version=4 \
             WHERE assignment_id='finance-fixture-b'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(switched.rows_affected(), 1);

        let (status, feed) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/feed",
            hdrs(&reviewer, "finance-fixture-b-company", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{feed}");
        assert!(!feed_has(&feed, "post-ap05-dept"), "{feed}");

        let (status, feed) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/feed",
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{feed}");
        assert!(!feed_has(&feed, "post-ap05-dept"), "{feed}");

        let (status, foreign_detail) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/posts/post-ap05-dept",
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{foreign_detail}");
        assert_eq!(foreign_detail["error"]["code"], "POST_NOT_FOUND", "{foreign_detail}");

        let mut fc = hdrs(&maker, "finance-fixture-a", "4", Some("apps-live-foreign-comment-rt"));
        json_headers(&mut fc);
        let (status, foreign_comment) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/feed/post-ap05-dept/comments",
            fc,
            Some(serde_json::json!({"body": "Foreign comment"}).to_string()),
        )
        .await;
        assert_eq!(status, 404, "{foreign_comment}");
        assert_eq!(
            foreign_comment["error"]["code"], "POST_NOT_FOUND",
            "{foreign_comment}"
        );

        let mut fr = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("apps-live-foreign-reaction-rt"),
        );
        json_headers(&mut fr);
        let (status, foreign_reaction) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/feed/post-ap05-dept/reactions",
            fr,
            Some(serde_json::json!({"active": true}).to_string()),
        )
        .await;
        assert_eq!(status, 404, "{foreign_reaction}");
        assert_eq!(
            foreign_reaction["error"]["code"], "POST_NOT_FOUND",
            "{foreign_reaction}"
        );

        let counts: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM social_comments WHERE post_id='post-ap05-dept'),\
             (SELECT count(*)::bigint FROM social_reactions WHERE post_id='post-ap05-dept')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(counts, (0, 0));

        let restored = sqlx::query(
            "UPDATE active_work_contexts SET assignment_id='finance-fixture-b',assignment_version=4 \
             WHERE assignment_id='finance-fixture-b-company'",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(restored.rows_affected(), 1);

        let (status, detail) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/posts/post-ap05-dept",
            dept_reviewer.clone(),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["commentCount"], 0, "{detail}");
        assert_eq!(detail["data"]["appreciationCount"], 0, "{detail}");
        assert_eq!(detail["data"]["appreciated"], false, "{detail}");
        let detail_comments = detail["data"]["comments"]
            .as_array()
            .expect("detail comments");
        assert!(
            detail_comments.iter().all(|item| {
                item["id"] != "comment-apps-live-foreign-comment-rt"
                    && item["body"] != "Foreign comment"
            }),
            "{detail}"
        );

        let mut dc = hdrs(
            &reviewer,
            "finance-fixture-b",
            "4",
            Some("apps-live-dept-comment-rt"),
        );
        dc.push(("x-erpx-workspace-branch".to_owned(), "north-ap05".to_owned()));
        dc.push((
            "x-erpx-workspace-department".to_owned(),
            "payroll-ap05".to_owned(),
        ));
        json_headers(&mut dc);
        let (status, dept_comment) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/feed/post-ap05-dept/comments",
            dc,
            Some(serde_json::json!({"body": "Department comment"}).to_string()),
        )
        .await;
        assert_eq!(status, 200, "{dept_comment}");
        assert_eq!(dept_comment["data"]["status"], "published", "{dept_comment}");
        let dept_comment_id = dept_comment["data"]["id"]
            .as_str()
            .expect("department comment id")
            .to_owned();

        let mut dr = hdrs(
            &reviewer,
            "finance-fixture-b",
            "4",
            Some("apps-live-dept-reaction-rt"),
        );
        dr.push(("x-erpx-workspace-branch".to_owned(), "north-ap05".to_owned()));
        dr.push((
            "x-erpx-workspace-department".to_owned(),
            "payroll-ap05".to_owned(),
        ));
        json_headers(&mut dr);
        let (status, dept_reaction) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/feed/post-ap05-dept/reactions",
            dr,
            Some(serde_json::json!({"active": true}).to_string()),
        )
        .await;
        assert_eq!(status, 200, "{dept_reaction}");
        assert_eq!(
            dept_reaction["data"]["id"], "post-ap05-dept",
            "{dept_reaction}"
        );
        assert_eq!(dept_reaction["data"]["status"], "active", "{dept_reaction}");

        let stored_comment: (String, String, String) = sqlx::query_as(
            "SELECT body,state,post_id FROM social_comments WHERE id=$1",
        )
        .bind(&dept_comment_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            stored_comment,
            (
                "Department comment".into(),
                "published".into(),
                "post-ap05-dept".into()
            )
        );
        let foreign_comment_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM social_comments WHERE post_id='post-ap05-dept' \
             AND (id='comment-apps-live-foreign-comment-rt' OR body='Foreign comment')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(foreign_comment_count, 0);
        let foreign_author_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM social_comments \
             WHERE post_id='post-ap05-dept' AND author_id='fixture-a'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(foreign_author_count, 0);
        let foreign_reaction_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM social_reactions \
             WHERE post_id='post-ap05-dept' AND principal_id='fixture-a'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(foreign_reaction_count, 0);
        let counts: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM social_comments WHERE post_id='post-ap05-dept'),\
             (SELECT count(*)::bigint FROM social_reactions WHERE post_id='post-ap05-dept')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(counts, (1, 1));

        let (status, detail) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/posts/post-ap05-dept",
            dept_reviewer,
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["commentCount"], 1, "{detail}");
        assert_eq!(detail["data"]["appreciationCount"], 1, "{detail}");
        assert_eq!(detail["data"]["appreciated"], true, "{detail}");
        let detail_comments = detail["data"]["comments"]
            .as_array()
            .expect("detail comments");
        assert!(
            detail_comments.iter().any(|item| {
                item["id"] == dept_comment_id && item["body"] == "Department comment"
            }),
            "{detail}"
        );
        assert!(
            detail_comments.iter().all(|item| {
                item["id"] != "comment-apps-live-foreign-comment-rt"
                    && item["body"] != "Foreign comment"
            }),
            "{detail}"
        );

        let (status, foreign_detail) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/posts/post-ap05-dept",
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{foreign_detail}");
        assert_eq!(
            foreign_detail["error"]["code"], "POST_NOT_FOUND",
            "{foreign_detail}"
        );

        let mut fc2 = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("apps-live-foreign-comment-rt-2"),
        );
        json_headers(&mut fc2);
        let (status, foreign_comment2) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/feed/post-ap05-dept/comments",
            fc2,
            Some(serde_json::json!({"body": "Foreign comment"}).to_string()),
        )
        .await;
        assert_eq!(status, 404, "{foreign_comment2}");
        assert_eq!(
            foreign_comment2["error"]["code"], "POST_NOT_FOUND",
            "{foreign_comment2}"
        );

        let mut fr2 = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("apps-live-foreign-reaction-rt-2"),
        );
        json_headers(&mut fr2);
        let (status, foreign_reaction2) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/feed/post-ap05-dept/reactions",
            fr2,
            Some(serde_json::json!({"active": true}).to_string()),
        )
        .await;
        assert_eq!(status, 404, "{foreign_reaction2}");
        assert_eq!(
            foreign_reaction2["error"]["code"], "POST_NOT_FOUND",
            "{foreign_reaction2}"
        );

        let counts: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM social_comments WHERE post_id='post-ap05-dept'),\
             (SELECT count(*)::bigint FROM social_reactions WHERE post_id='post-ap05-dept')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(counts, (1, 1));
    })
    .await;
}
