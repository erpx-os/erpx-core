#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_collaboration_server::public::social_http::social_router;
use erpx_platform_composition::collaboration::{
    SocialBackend, SocialConfiguration, SocialService, social_target,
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
    let service = Arc::new(SocialService::new(
        p.authorizer.clone(),
        SocialConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    ));
    let policy = Arc::new(review::account::fixture::account::policy());
    social_router(vec![social_target(
        "acme.example.test".into(),
        "acme".into(),
        "https://acme.example.test".into(),
        Arc::new(SocialBackend::new(
            policy,
            Arc::new(FinanceJournalReadScopeHeaders),
            service,
        )),
    )])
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
    headers.push(("content-type".to_owned(), "application/json".to_owned()));
}

fn feed_has(feed: &serde_json::Value, post_id: &str) -> bool {
    feed["data"]["items"]
        .as_array()
        .map(|items| {
            items.iter().any(|row| {
                row.get("id").and_then(|v| v.as_str()) == Some(post_id)
                    || row.get("postId").and_then(|v| v.as_str()) == Some(post_id)
            })
        })
        .unwrap_or(false)
}

#[tokio::test]
async fn apps_live_post_comment_reaction_round_trip_and_denied_writes() {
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
        let pool = p.system.holdings[0].raw();
        let maker = p.maker_token.expose().to_owned();
        let reviewer = p.reviewer_token.expose().to_owned();

        let mut ph = hdrs(&maker, "finance-fixture-a", "4", Some("apps-live-post-1"));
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

        let (status, replayed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/feed",
            ph,
            Some(publish_body),
        )
        .await;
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

        let reads_before: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM social_posts WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM social_comments WHERE post_id=$1),\
             (SELECT count(*)::bigint FROM social_reactions WHERE post_id=$1),\
             (SELECT version::bigint FROM social_posts WHERE id=$1),\
             (SELECT count(*)::bigint FROM social_post_drafts WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM social_follows WHERE target_type='post' AND target_id=$1)",
        )
        .bind(&post_id)
        .fetch_one(pool)
        .await
        .unwrap();

        let (status, feed) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/feed",
            hdrs(&reviewer, "finance-fixture-b", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{feed}");
        assert!(feed_has(&feed, &post_id), "{feed}");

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

        let (status, home) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/page",
            hdrs(&reviewer, "finance-fixture-b", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{home}");
        assert!(
            home["data"]["posts"].as_array().is_some_and(|posts| posts
                .iter()
                .any(|row| row.get("id").and_then(|v| v.as_str()) == Some(post_id.as_str()))),
            "{home}"
        );
        assert!(home["data"]["milestones"].is_array(), "{home}");

        let reads_after: (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM social_posts WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM social_comments WHERE post_id=$1),\
             (SELECT count(*)::bigint FROM social_reactions WHERE post_id=$1),\
             (SELECT version::bigint FROM social_posts WHERE id=$1),\
             (SELECT count(*)::bigint FROM social_post_drafts WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM social_follows WHERE target_type='post' AND target_id=$1)",
        )
        .bind(&post_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(reads_after, reads_before);

        let mut eh = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("apps-live-post-edit-1"),
        );
        json_headers(&mut eh);
        let edit_body = serde_json::json!({
            "action": "edit",
            "expectedVersion": 1,
            "body": "Live post edited"
        })
        .to_string();
        let (status, edited) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/feed/{post_id}/actions"),
            eh.clone(),
            Some(edit_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{edited}");
        assert_eq!(edited["data"]["id"], post_id, "{edited}");
        assert_eq!(edited["data"]["version"], 2, "{edited}");
        assert_eq!(edited["data"]["status"], "published", "{edited}");

        let (status, replayed_edit) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/feed/{post_id}/actions"),
            eh,
            Some(edit_body),
        )
        .await;
        assert_eq!(status, 200, "{replayed_edit}");
        assert_eq!(replayed_edit["data"]["id"], post_id, "{replayed_edit}");
        assert_eq!(replayed_edit["data"]["version"], 2, "{replayed_edit}");

        let session_id: String = sqlx::query_scalar(
            "SELECT session_id FROM active_work_contexts WHERE user_id='fixture-a' AND company_id='company'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        let control = p.system.control.raw();
        let session_before: String =
            sqlx::query_scalar("SELECT \"expiresAt\" FROM session WHERE id=$1")
                .bind(&session_id)
                .fetch_one(control)
                .await
                .unwrap();
        let effects_before: (i64, i64, i64, Option<i64>, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id='apps-live-post-edit-1'),\
             (SELECT count(*)::bigint FROM audit_events WHERE command_id='apps-live-post-edit-1'),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id='apps-live-post-edit-1'),\
             (SELECT assignment_version FROM active_work_contexts WHERE session_id=$1),\
             (SELECT revision FROM active_work_contexts WHERE session_id=$1),\
             (SELECT expires_at FROM active_work_contexts WHERE session_id=$1),\
             (SELECT updated_at FROM active_work_contexts WHERE session_id=$1)",
        )
        .bind(&session_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            (effects_before.0, effects_before.1, effects_before.2),
            (1, 1, 1)
        );

        let mut sh = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("apps-live-post-stale-1"),
        );
        json_headers(&mut sh);
        let (status, stale) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/feed/{post_id}/actions"),
            sh,
            Some(
                serde_json::json!({
                    "action": "edit",
                    "expectedVersion": 1,
                    "body": "Stale edit"
                })
                .to_string(),
            ),
        )
        .await;
        assert_eq!(status, 409, "{stale}");
        assert_eq!(stale["error"]["code"], "VERSION_CONFLICT", "{stale}");

        let post_edit_row: (String, i64, i64) = sqlx::query_as(
            "SELECT (SELECT body FROM social_posts WHERE id=$1 AND company_id='company'),\
             (SELECT version::bigint FROM social_posts WHERE id=$1),\
             (SELECT count(*)::bigint FROM social_post_revisions WHERE post_id=$1)",
        )
        .bind(&post_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(post_edit_row, ("Live post edited".into(), 2, 1));

        let effects_after: (i64, i64, i64, Option<i64>, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id='apps-live-post-edit-1'),\
             (SELECT count(*)::bigint FROM audit_events WHERE command_id='apps-live-post-edit-1'),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id='apps-live-post-edit-1'),\
             (SELECT assignment_version FROM active_work_contexts WHERE session_id=$1),\
             (SELECT revision FROM active_work_contexts WHERE session_id=$1),\
             (SELECT expires_at FROM active_work_contexts WHERE session_id=$1),\
             (SELECT updated_at FROM active_work_contexts WHERE session_id=$1)",
        )
        .bind(&session_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(effects_after, effects_before);
        let stale_effects: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM command_receipts WHERE command_id='apps-live-post-stale-1'),\
             (SELECT count(*)::bigint FROM audit_events WHERE command_id='apps-live-post-stale-1'),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id='apps-live-post-stale-1')",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(stale_effects, (0, 0, 0));
        let session_after: String =
            sqlx::query_scalar("SELECT \"expiresAt\" FROM session WHERE id=$1")
                .bind(&session_id)
                .fetch_one(control)
                .await
                .unwrap();
        assert_eq!(session_after, session_before);

        let mut ch = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("apps-live-comment-1"),
        );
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
        assert!(
            comments.to_string().contains(&comment_id),
            "{comments}"
        );

        let mut mh = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("apps-live-missing-comment"),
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

        let mut rh = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("apps-live-reaction-1"),
        );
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

        let reactions: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM social_reactions WHERE post_id=$1",
        )
        .bind(&post_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(reactions, 1);

        sqlx::query("UPDATE social_posts SET company_id='foreign-company' WHERE id=$1")
            .bind(&post_id)
            .execute(pool)
            .await
            .unwrap();

        let (status, feed) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/feed",
            hdrs(&reviewer, "finance-fixture-b", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{feed}");
        assert!(!feed_has(&feed, &post_id), "{feed}");

        let mut fc = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("apps-live-foreign-comment"),
        );
        json_headers(&mut fc);
        let (status, foreign_comment) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/feed/{post_id}/comments"),
            fc,
            Some(serde_json::json!({"body": "Foreign comment"}).to_string()),
        )
        .await;
        assert_eq!(status, 404, "{foreign_comment}");

        let mut fr = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("apps-live-foreign-reaction"),
        );
        json_headers(&mut fr);
        let (status, foreign_reaction) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/feed/{post_id}/reactions"),
            fr,
            Some(serde_json::json!({"active": true}).to_string()),
        )
        .await;
        assert_eq!(status, 404, "{foreign_reaction}");

        let foreign_counts: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM social_comments WHERE post_id=$1),\
             (SELECT count(*)::bigint FROM social_reactions WHERE post_id=$1),\
             (SELECT count(*)::bigint FROM social_posts WHERE id=$1 AND company_id='foreign-company')",
        )
        .bind(&post_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(foreign_counts, (1, 1, 1));

        let foreign_row: (String, String) =
            sqlx::query_as("SELECT company_id,state FROM social_posts WHERE id=$1")
                .bind(&post_id)
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(
            foreign_row,
            ("foreign-company".into(), "published".into())
        );

        sqlx::query("UPDATE social_posts SET company_id='company' WHERE id=$1")
            .bind(&post_id)
            .execute(pool)
            .await
            .unwrap();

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

        let mut dp = hdrs(
            &maker,
            "finance-fixture-a",
            "5",
            Some("apps-live-denied-post"),
        );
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
            Some("apps-live-denied-comment"),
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
            Some("apps-live-denied-reaction"),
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
