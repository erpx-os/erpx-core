//! PostgreSQL integration proof for the production collaboration owner units.
//! The fixture creates an isolated `erpx_dev_rust_*` database; the harness is
//! skipped when `ERPX_TEST_ADMIN_URL` is not configured.
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_collaboration_server::public::inbox::{
    InboxNotificationQuery, InboxScope, PgInboxUnit, UnavailableInboxTargets,
};
use erpx_collaboration_server::public::messaging_native::{
    BindAttachment, Change as MessagingChange, MessagingScope, PgMessagingUnit, RoomKind,
    execute as send_room,
};
use erpx_collaboration_server::public::messaging_teams::{
    Change as TeamChange, MessagingTeamUnit, PgMessagingTeamUnit, execute as execute_team,
};
use erpx_collaboration_server::public::social::{
    Audience, Change, FeedFilter, HandoverSource, PgSocialUnit, Receipt, SocialHomeAdditions,
    SocialHomeCandidate, SocialHomePolicy, SocialHomePolicyFuture, SocialHomeSelection,
    SocialScope, UnavailableSocialRecords, execute, handover_bangkok_date, lock_social_sources,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey};

type Error = PgTransactionError<BusinessError>;

fn configured() -> bool {
    std::env::var("ERPX_TEST_ADMIN_URL").is_ok()
}

async fn setup(pool: &DatabasePool, now: i64) {
    let files = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
        MigrationTrack::HoldingWrite,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) \
         VALUES('*','collaboration_pg','Collaboration pg',true,1,'active')",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','collaboration_pg',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    for (id, user, branch) in [
        ("grant-author", "author", "branch"),
        ("grant-other", "other", "branch"),
        ("grant-reader", "reader", "branch"),
    ] {
        sqlx::query(
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id) \
             VALUES($1,$2,'collaboration_pg','[\"collaboration\"]','company',$3,$4,$5,1,'branch',$3)",
        )
        .bind(id)
        .bind(user)
        .bind(branch)
        .bind(now - 60_000)
        .bind(now + 3_600_000)
        .execute(pool.raw())
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO hr_people(id,user_id,company_id,legal_name,preferred_name,country_code,status,created_by,created_at,updated_at) \
         VALUES('person-other','other','company','Other Person','Other',  'TH','active','fixture',$1,$1)",
    )
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at) \
         VALUES('event-1','company','notice:notice-1','notice','notice-1',1,'notice','Quarterly notice',$1)",
    )
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) \
         VALUES('delivery-1','event-1','company','author',$1)",
    )
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at) \
         VALUES('notice-1','company','author','Quarterly notice','Body','{\"kind\":\"company\"}',1,$1)",
    )
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
}

fn assert_team_unit<T: MessagingTeamUnit>() {}

#[derive(Default)]
struct HomeSourcePolicy {
    queried: Vec<String>,
    operational_handovers: Vec<String>,
}

impl SocialHomePolicy for HomeSourcePolicy {
    fn present<'a>(
        &'a mut self,
        _connection: &'a mut sqlx::PgConnection,
        _scope: &'a SocialScope,
        post: &'a SocialHomeCandidate,
    ) -> SocialHomePolicyFuture<'a> {
        Box::pin(async move {
            self.queried.push(post.id.clone());
            if post.operational_handover {
                self.operational_handovers.push(post.id.clone());
            }
            if post.audience_kind.as_deref() == Some("project")
                || post.sources.iter().any(|source| source.id == "protected")
            {
                return Ok(None);
            }
            Ok(Some(SocialHomeAdditions {
                ai_name: "Fixture assistant".into(),
                project_audience_name: None,
                linked_sources: Vec::new(),
                files: vec![
                    serde_json::json!({"id":"current-image","original_name":"current.png"}),
                    serde_json::json!({"id":"old-image","original_name":"old.png"}),
                ],
                task: None,
                tracking_state: Some("author only".into()),
                purchase: None,
            }))
        })
    }
}

#[tokio::test]
async fn rich_home_preserves_scoped_cards_thread_and_nested_comments() {
    if !configured() {
        eprintln!("skipping rich Home PostgreSQL: ERPX_TEST_ADMIN_URL is not configured");
        return;
    }
    fixture::with_database(2, |pool| async move {
        let now: i64 =
            sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        setup(&pool, now).await;
        sqlx::query(
            "INSERT INTO social_posts(id,kind,author_id,author_name,company_id,branch_id,
                                      body,audience_kind,created_at,updated_at)
             VALUES
             ('visible','team','author','Author','company','branch','First card','branch',$1-100,$1),
             ('private','team','author','Author','company','branch','Private','participants',$1,$1),
             ('hidden-source','team','author','Author','company','branch','Source hidden','branch',$1,$1),
             ('different-branch','team','author','Author','company','elsewhere','Other branch','branch',$1,$1),
             ('different-company','team','author','Author','different','branch','Other tenant','branch',$1,$1),
             ('milestone','system','author','Author','company',NULL,'Milestone','company',$1,$1)",
        )
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query("UPDATE social_posts SET content_json=$1 WHERE id='visible'")
            .bind(r#"[{"type":"text","text":"First card"},{"type":"image","slotId":"image-slot","attachmentId":"current-image","name":"current.png"}]"#)
            .execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO social_post_participants(post_id,user_id) VALUES('private','author'),('private','other')")
            .execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO social_post_sources(post_id,ordinal,source_kind,source_id) VALUES('hidden-source',0,'staff_task','protected')")
            .execute(pool.raw()).await.unwrap();
        sqlx::query(
            "INSERT INTO social_posts(id,author_id,author_name,company_id,body,audience_kind,audience_id,created_at,updated_at)
             SELECT 'project-'||i,'author','Author','company','Project post','project','outside-project',$1,$1
             FROM generate_series(1,25) AS seq(i)",
        ).bind(now).execute(pool.raw()).await.unwrap();
        sqlx::query(
            "INSERT INTO social_comments(id,post_id,author_id,author_name,body,created_at,updated_at,parent_comment_id)
             VALUES ('root','visible','author','Author','Parent',$1-5,$1,NULL),
                    ('sibling','visible','author','Author','Another root',$1-3,$1,NULL),
                    ('child','visible','other','Other','Has #phuket',$1-2,$1,'root'),
                    ('grandchild','visible','other','Other','Reply',$1-1,$1,'child')",
        ).bind(now).execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO social_topics(tag,created_by,created_at) VALUES('phuket','other',$1)")
            .bind(now).execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO social_comment_topics(comment_id,tag) VALUES('child','phuket')")
            .execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO social_follows(principal_id,target_type,target_id,created_at) VALUES('reader','post','visible',$1)")
            .bind(now).execute(pool.raw()).await.unwrap();

        PgUnitOfWork::new(pool)
            .run(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    let scope = SocialScope::new("company", "reader", "grant-reader", "Reader", now)?
                        .branch(Some("branch"))?
                        .assignment_version(1);
                    let mut records = UnavailableSocialRecords;
                    let mut unit = PgSocialUnit::read_only(connection, scope, &mut records);
                    let mut policy = HomeSourcePolicy::default();
                    let feed = unit.home_posts(SocialHomeSelection::Conversations { tag: None }, &mut policy).await?;
                    assert_eq!(feed.len(), 1);
                    assert_eq!(feed[0]["id"], "visible");
                    assert_eq!(feed[0]["commentCount"], 4);
                    assert_eq!(feed[0]["followed"], true);
                    assert_eq!(feed[0]["aiName"], "Fixture assistant");
                    assert_eq!(feed[0]["content"][0]["text"], "First card");
                    assert_eq!(feed[0]["files"].as_array().unwrap().len(), 1);
                    assert_eq!(feed[0]["files"][0]["id"], "current-image");
                    assert_eq!(feed[0]["trackingState"], serde_json::Value::Null);
                    assert_eq!(feed[0]["comments"].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap()).collect::<Vec<_>>(),
                               vec!["root","child","grandchild"]);
                    assert!(policy.queried.iter().any(|id| id == "hidden-source"));
                    assert!(policy.queried.iter().all(|id| !["private","different-branch","different-company"].contains(&id.as_str())));
                    let tagged = unit.home_posts(SocialHomeSelection::Conversations { tag: Some("phuket") }, &mut policy).await?;
                    assert_eq!(tagged.len(), 1);
                    assert_eq!(tagged[0]["id"], "visible");
                    let milestones = unit.home_posts(SocialHomeSelection::Milestones { tag: None }, &mut policy).await?;
                    assert_eq!(milestones[0]["id"], "milestone");
                    let thread = unit.home_posts(SocialHomeSelection::Thread { post_id: "visible" }, &mut policy).await?;
                    assert_eq!(thread[0]["comments"].as_array().unwrap().len(), 4);
                    assert_eq!(thread[0]["comments"][2]["parent_author_name"], "Author");
                    let denied = unit.home_posts(SocialHomeSelection::Thread { post_id: "private" }, &mut policy).await;
                    assert!(matches!(denied, Err(PgTransactionError::Business(error)) if error.code == "POST_NOT_FOUND"));
                    Ok::<_, Error>(())
                })
            })
            .await
            .unwrap();
    }).await;
}

#[tokio::test]
async fn rich_home_handover_receipt_counts_current_recipients_and_original_sources() {
    if !configured() {
        eprintln!("skipping native Home PostgreSQL: ERPX_TEST_ADMIN_URL is not configured");
        return;
    }
    fixture::with_database(2, |pool| async move {
        let now: i64 =
            sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        setup(&pool, now).await;
        sqlx::query(
            "INSERT INTO social_posts(id,author_id,author_name,company_id,branch_id,body,audience_kind,purpose,version,created_at,updated_at)
             VALUES('handover','author','Author','company','branch','Shift brief','participants','handover',2,$1,$1),
                   ('different','author','Author','company','branch','Other brief','participants','handover',2,$1,$1)",
        ).bind(now).execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO social_post_sources(post_id,ordinal,source_kind,source_id)
                      VALUES('handover',0,'staff_task','actual-task'),('different',0,'staff_task','different-task')")
            .execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO social_post_participants(post_id,user_id)
                      VALUES('handover','author'),('handover','reader'),('handover','other'),('different','reader')")
            .execute(pool.raw()).await.unwrap();
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json)
             VALUES('publish-brief','work.handover.publish','author','fixture','handover',
                    '{\"id\":\"handover\",\"sourceBindings\":[{\"kind\":\"staff_task\",\"id\":\"actual-task\"}]}',$1,'{\"companyId\":\"company\"}'),
                   ('publish-different','work.handover.publish','author','fixture','different',
                    '{\"id\":\"different\",\"sourceBindings\":[{\"kind\":\"staff_task\",\"id\":\"another-task\"}]}',$1,'{\"companyId\":\"company\"}')",
        ).bind(now).execute(pool.raw()).await.unwrap();
        sqlx::query(
            "INSERT INTO social_handover_acknowledgements(post_id,user_id,post_version,acknowledged_at,command_id)
             VALUES('handover','reader',2,$1,'current'),('handover','other',1,$1,'prior'),
                   ('handover','author',2,$1,'author'),('handover','outsider',2,$1,'outsider')",
        ).bind(now).execute(pool.raw()).await.unwrap();
        PgUnitOfWork::new(pool).run(TransactionOptions::default(), move |connection| {
            Box::pin(async move {
                let scope = SocialScope::new("company", "reader", "grant-reader", "Reader", now)?
                    .branch(Some("branch"))?.assignment_version(1);
                let mut records = UnavailableSocialRecords;
                let mut unit = PgSocialUnit::read_only(connection, scope, &mut records);
                let mut policy = HomeSourcePolicy::default();
                let handover = unit.home_posts(SocialHomeSelection::Thread { post_id: "handover" }, &mut policy).await?;
                assert_eq!(handover[0]["handoverReceipt"], serde_json::json!({
                    "postId":"handover","postVersion":2,"canAcknowledge":true,"acknowledged":true,
                    "recipientCount":2,"acknowledgedCount":1
                }));
                assert_eq!(unit.home_posts(SocialHomeSelection::Thread { post_id: "different" }, &mut policy).await?.len(), 1);
                assert_eq!(policy.operational_handovers, ["handover"]);
                Ok::<_, Error>(())
            })
        }).await.unwrap();
    }).await;
}

#[tokio::test]
async fn collaboration_pg_units_mount_over_real_owner_rows() {
    assert_team_unit::<PgMessagingTeamUnit<'static>>();
    if !configured() {
        eprintln!("skipping collaboration_pg_postgres: ERPX_TEST_ADMIN_URL is not configured");
        return;
    }
    fixture::with_database(3, |pool| async move {
        let now: i64 =
            sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        setup(&pool, now).await;

        let key = CommandKey::new("social-pg-0001").unwrap();
        let scope = SocialScope::new("company", "author", "grant-author", "Author", now)
            .unwrap()
            .branch(Some("branch"))
            .unwrap()
            .share_company(true)
            .assignment_version(1);
        let change = Change::PublishPost {
            body: "Hello #pg".into(),
            audience: Audience::Branch,
            tags: vec![],
            mentions: vec![erpx_collaboration_server::public::social::MentionInput {
                kind: erpx_collaboration_server::public::social::MentionKind::Person,
                target_id: "other".into(),
            }],
            linked_record: None,
        };
        let publish = {
            let pool = pool.clone();
            let key = key.clone();
            let change = change.clone();
            let scope = scope.clone();
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let key = key.clone();
                    let change = change.clone();
                    let scope = scope.clone();
                    Box::pin(async move {
                        lock_social_sources(connection).await?;
                        let mut records = UnavailableSocialRecords;
                        let mut unit = PgSocialUnit::new(connection, scope, key.clone(), &mut records);
                        execute(&mut unit, &key, change).await
                    })
                })
                .await
                .unwrap()
        };
        assert_eq!(publish.id, "post-social-pg-0001");
        assert_eq!(publish.status, "published");

        let replay = {
            let pool = pool.clone();
            let key = key.clone();
            let change = change.clone();
            let scope = scope.clone();
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let key = key.clone();
                    let change = change.clone();
                    let scope = scope.clone();
                    Box::pin(async move {
                        lock_social_sources(connection).await?;
                        let mut records = UnavailableSocialRecords;
                        let mut unit = PgSocialUnit::new(connection, scope, key.clone(), &mut records);
                        execute(&mut unit, &key, change).await
                    })
                })
                .await
                .unwrap()
        };
        assert_eq!(replay, publish);

        let feed = {
            let pool = pool.clone();
            let scope = scope.clone();
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let scope = scope.clone();
                    Box::pin(async move {
                        let mut records = UnavailableSocialRecords;
                        let mut unit = PgSocialUnit::new(
                            connection,
                            scope,
                            CommandKey::new("social-pg-read").unwrap(),
                            &mut records,
                        );
                        unit.feed(FeedFilter::All, None, 30).await
                    })
                })
                .await
                .unwrap()
        };
        assert_eq!(feed.len(), 1);
        assert_eq!(feed[0].topics, vec!["pg".to_owned()]);

        let counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM social_posts),(SELECT count(*) FROM social_mentions),\
             (SELECT count(*) FROM command_receipts),(SELECT count(*) FROM audit_events),(SELECT count(*) FROM outbox_events)",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(counts, (1, 1, 1, 1, 1));

        let denied_record = {
            let pool = pool.clone();
            let scope = scope.clone();
            let key = CommandKey::new("social-pg-record-0001").unwrap();
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let scope = scope.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        lock_social_sources(connection).await?;
                        let mut records = UnavailableSocialRecords;
                        let mut unit = PgSocialUnit::new(connection, scope, key.clone(), &mut records);
                        execute(
                            &mut unit,
                            &key,
                            Change::PublishPost {
                                body: "Record mention".into(),
                                audience: Audience::Branch,
                                tags: vec![],
                                mentions: vec![
                                    erpx_collaboration_server::public::social::MentionInput {
                                        kind:
                                            erpx_collaboration_server::public::social::MentionKind::Record,
                                        target_id: "people_payroll/leave-1".into(),
                                    },
                                ],
                                linked_record: None,
                            },
                        )
                        .await
                    })
                })
                .await
        };
        assert!(matches!(
            denied_record,
            Err(PgTransactionError::Business(error))
                if error.code == "SOCIAL_RECORD_PORT_UNAVAILABLE"
        ));

        let room_key = CommandKey::new("messaging-pg-0001").unwrap();
        let messaging_scope = MessagingScope::new("company", "author", "grant-author", "Author", now)
            .unwrap()
            .assignment_version(1);
        let room = {
            let pool = pool.clone();
            let key = room_key.clone();
            let scope = messaging_scope.clone();
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let key = key.clone();
                    let scope = scope.clone();
                    Box::pin(async move {
                        let mut unit = PgMessagingUnit::new(connection, scope, key.clone());
                        send_room(
                            &mut unit,
                            &key,
                            MessagingChange::CreateRoom {
                                kind: RoomKind::Direct,
                                name: String::new(),
                                members: vec!["other".into()],
                            },
                        )
                        .await
                    })
                })
                .await
                .unwrap()
        };
        assert!(room.id.starts_with("dm-"));

        let send_key = CommandKey::new("messaging-pg-0002").unwrap();
        let sent = {
            let pool = pool.clone();
            let key = send_key.clone();
            let scope = messaging_scope.clone();
            let room_id = room.id.clone();
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let key = key.clone();
                    let scope = scope.clone();
                    let room_id = room_id.clone();
                    Box::pin(async move {
                        let mut unit = PgMessagingUnit::new(connection, scope, key.clone());
                        send_room(
                            &mut unit,
                            &key,
                            MessagingChange::SendMessage {
                                room_id,
                                body: "Hello".into(),
                            },
                        )
                        .await
                    })
                })
                .await
                .unwrap()
        };
        assert_eq!(sent.seq, 1);

        let closed = {
            let pool = pool.clone();
            let scope = messaging_scope.clone();
            let room_id = room.id.clone();
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let scope = scope.clone();
                    let room_id = room_id.clone();
                    Box::pin(async move {
                        let mut unit = PgMessagingUnit::new(
                            connection,
                            scope,
                            CommandKey::new("messaging-pg-files").unwrap(),
                        );
                        let headers =
                            erpx_platform_runtime_server::public::http_support::HeaderMap::new();
                        match unit
                            .bind_attachment(BindAttachment {
                                host: "acme.example.test",
                                holding_slug: "acme",
                                headers: &headers,
                                room_id: &room_id,
                                attachment_set_ids: &["set-1".into()],
                                message_id: None,
                                files: None,
                            })
                            .await
                        {
                            Err(PgTransactionError::Business(error))
                                if error.code == "FILES_PORT_UNAVAILABLE" =>
                            {
                                Ok::<(), PgTransactionError<BusinessError>>(())
                            }
                            other => panic!("attachments must fail closed: {other:?}"),
                        }
                    })
                })
                .await
                .unwrap()
        };
        assert_eq!(closed, ());

        let team_key = CommandKey::new("messaging-team-0001").unwrap();
        let team = {
            let pool = pool.clone();
            let key = team_key.clone();
            let scope = messaging_scope.clone();
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let key = key.clone();
                    let scope = scope.clone();
                    Box::pin(async move {
                        let mut unit = PgMessagingTeamUnit::new(connection, scope, key.clone());
                        execute_team(
                            &mut unit,
                            &key,
                            TeamChange::CreateTeam {
                                name: "Ops".into(),
                                members: vec!["other".into()],
                            },
                        )
                        .await
                    })
                })
                .await
                .unwrap()
        };
        assert_eq!(team.id, "team-messaging-team-0001");

        let channels = {
            let pool = pool.clone();
            let scope = messaging_scope.clone();
            let team_id = team.id.clone();
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    let scope = scope.clone();
                    let team_id = team_id.clone();
                    Box::pin(async move {
                        let mut unit = PgMessagingTeamUnit::read_only(connection, scope);
                        unit.channels(&team_id, 10).await
                    })
                })
                .await
                .unwrap()
        };
        assert_eq!(channels.len(), 1);
        assert_eq!(channels[0].name, "General");

        let inbox = {
            let pool = pool.clone();
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    Box::pin(async move {
                        let scope = InboxScope::new("company", "author", "grant-author", now)
                            .unwrap()
                            .assignment_version(1);
                        let mut targets = UnavailableInboxTargets;
                        let mut unit = PgInboxUnit::new(connection, scope, &mut targets);
                        let summary = unit.summary().await?;
                        let page = unit
                            .notifications(InboxNotificationQuery {
                                view: Some("unread".into()),
                                category: None,
                                search: String::new(),
                                cursor: None,
                                limit: 10,
                            })
                            .await?;
                        let notices = unit.notices().await?;
                        let notice = unit.notice("notice-1").await?;
                        let people = unit.people("").await?;
                        Ok::<_, Error>((summary, page, notices, notice, people))
                    })
                })
                .await
                .unwrap()
        };
        assert_eq!(inbox.0.unread, 1);
        assert_eq!(inbox.0.categories.notice, 1);
        assert_eq!(inbox.1.items.len(), 1);
        assert_eq!(inbox.1.items[0].source_type, "notice");
        assert_eq!(inbox.2.len(), 1);
        assert_eq!(inbox.2[0]["id"], "notice-1");
        assert_eq!(inbox.3.as_ref().unwrap()["completedCount"], 1);
        assert_eq!(inbox.4.len(), 1);

        sqlx::query(
            "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at) \
             VALUES('event-2','company','support:1','support_ticket','ticket-1',1,'work','Ticket assigned',$1)",
        )
        .bind(now + 1)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) \
             VALUES('delivery-2','event-2','company','author',$1)",
        )
        .bind(now + 1)
        .execute(pool.raw())
        .await
        .unwrap();
        let missing_target = {
            let pool = pool.clone();
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    Box::pin(async move {
                        let scope = InboxScope::new("company", "author", "grant-author", now)
                            .unwrap()
                            .assignment_version(1);
                        let mut targets = UnavailableInboxTargets;
                        let mut unit = PgInboxUnit::new(connection, scope, &mut targets);
                        unit.notifications(InboxNotificationQuery {
                            view: Some("all".into()),
                            category: None,
                            search: String::new(),
                            cursor: None,
                            limit: 10,
                        })
                        .await
                    })
                })
                .await
        };
        assert!(matches!(
            missing_target,
            Err(PgTransactionError::Business(error))
                if error.code == "INBOX_TARGET_PORT_UNAVAILABLE"
        ));

        let denied_versions = {
            let pool = pool.clone();
            PgUnitOfWork::new(pool)
                .run(TransactionOptions::default(), move |connection| {
                    Box::pin(async move {
                        let mut codes = Vec::new();
                        for (company, version) in [
                            ("company", Some(99)),
                            ("different", Some(1)),
                        ] {
                            let scope = InboxScope::new(company, "author", "grant-author", now)?;
                            let scope = match version {
                                Some(version) => scope.assignment_version(version),
                                None => scope,
                            };
                            let mut targets = UnavailableInboxTargets;
                            let mut unit = PgInboxUnit::new(connection, scope, &mut targets);
                            match unit.summary().await {
                                Err(PgTransactionError::Business(error)) => codes.push(error.code),
                                Ok(_) => panic!("inbox scope must fail closed"),
                                Err(error) => panic!("inbox scope must fail closed: {error:?}"),
                            }
                        }
                        Ok::<_, Error>(codes)
                    })
                })
                .await
                .unwrap()
        };
        assert_eq!(
            denied_versions,
            vec!["INBOX_SOURCE_CHANGED", "MEMBERSHIP_REQUIRED"]
        );
    })
    .await;
}

fn handover_publish(
    date: &str,
    recipients: &[&str],
    sources: &[(&str, &str, i64)],
) -> Change {
    Change::PublishHandoverPost {
        date: date.into(),
        body: "Shift handover".into(),
        recipient_ids: recipients.iter().map(|id| (*id).to_owned()).collect(),
        sources: sources
            .iter()
            .map(|(kind, id, version)| HandoverSource {
                kind: (*kind).to_owned(),
                id: (*id).to_owned(),
                source_version: *version,
            })
            .collect(),
    }
}

async fn run_handover(
    pool: &DatabasePool,
    user: &str,
    assignment: &str,
    now: i64,
    key: &str,
    change: Change,
) -> Result<Receipt, Error> {
    let key = CommandKey::new(key).unwrap();
    let user = user.to_owned();
    let assignment = assignment.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let key = key.clone();
            let change = change.clone();
            let user = user.clone();
            let assignment = assignment.clone();
            Box::pin(async move {
                lock_social_sources(connection).await?;
                let scope = SocialScope::new("company", &user, &assignment, "Actor", now)?
                    .branch(Some("branch"))?
                    .assignment_version(1);
                let mut records = UnavailableSocialRecords;
                let mut unit = PgSocialUnit::new(connection, scope, key.clone(), &mut records);
                execute(&mut unit, &key, change).await
            })
        })
        .await
}

#[tokio::test]
async fn handover_authority_uses_participant_and_pms_kind_predicates() {
    if !configured() {
        eprintln!("skipping handover PostgreSQL: ERPX_TEST_ADMIN_URL is not configured");
        return;
    }
    fixture::with_database(3, |pool| async move {
        let now: i64 =
            sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        setup(&pool, now).await;
        let date = handover_bangkok_date(now);
        // A PMS-capable role and branch assignments for the hotel scenarios;
        // the setup() assignments keep the permissionless `collaboration_pg`
        // role for the staff-only scenarios.
        sqlx::query(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) \
             VALUES('*','handover_pg','Handover pg',true,1,'active')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
             VALUES('*','handover_pg',1,'[\"pms.read\",\"pms.housekeeping\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        for (id, user) in [("grant-author-handover", "author"), ("grant-other-handover", "other")] {
            sqlx::query(
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id) \
                 VALUES($1,$2,'handover_pg','[\"pms\"]','company','branch',$3,$4,1,'branch','branch')",
            )
            .bind(id)
            .bind(user)
            .bind(now - 60_000)
            .bind(now + 3_600_000)
            .execute(pool.raw())
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,status) \
             VALUES('company','company','company','Company','company','active'), \
             ('branch','branch','branch','Branch','company','active')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) \
             VALUES('engagement-other','person-other','company','branch',NULL,'employee','salaried','active','2000-01-01','Worker','THB','fixture',$1,$1)",
        )
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO staff_projects(id,company_id,branch_id,title,owner_user_id,version,created_at,updated_at) \
             VALUES('project-1','company','branch','Project','reader',1,$1,$1)",
        )
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO staff_project_members(project_id,user_id,added_by,created_at) \
             VALUES('project-1','other','author',$1)",
        )
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO staff_tasks(id,company_id,branch_id,title,creator_user_id,assignee_user_id,due_at,project_id,state,version,created_at,updated_at) VALUES \
             ('task-project','company','branch','Project task','author','reader',$1+3600000,'project-1','in_progress',3,$1,$1), \
             ('task-foreign','company','branch','Foreign task','reader','reader',$1+3600000,NULL,'in_progress',2,$1,$1)",
        )
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,created_by,updated_at) \
             VALUES('property-1','company','branch','Hotel','2026-01-01','setup','{}','fixture',$1)",
        )
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) \
             VALUES('room-1','property-1','room','{}',5,$1)",
        )
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();

        // A project-member recipient can open the task although they are
        // neither creator, assignee, delegate nor approver.
        let receipt = run_handover(
            &pool,
            "author",
            "grant-author",
            now,
            "social-pg-handover-0001",
            handover_publish(&date, &["other"], &[("staff_task", "task-project", 3)]),
        )
        .await
        .unwrap();
        assert_eq!(receipt.id, "post-post-draft-social-pg-handover-0001");
        let members: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM social_post_participants WHERE post_id=$1 AND user_id IN ('author','other')",
        )
        .bind(receipt.id.as_str())
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(members, 2);

        // The author cannot read a task they do not participate in.
        let foreign = run_handover(
            &pool,
            "author",
            "grant-author",
            now,
            "social-pg-handover-0002",
            handover_publish(&date, &["other"], &[("staff_task", "task-foreign", 2)]),
        )
        .await;
        assert!(matches!(
            foreign,
            Err(PgTransactionError::Business(error))
                if error.code == "HANDOVER_SOURCE_UNAVAILABLE"
        ));

        // The author is never their own eligible recipient.
        let self_recipient = run_handover(
            &pool,
            "author",
            "grant-author",
            now,
            "social-pg-handover-0003",
            handover_publish(&date, &["author"], &[("staff_task", "task-project", 3)]),
        )
        .await;
        assert!(matches!(
            self_recipient,
            Err(PgTransactionError::Business(error))
                if error.code == "HANDOVER_RECIPIENT_UNAVAILABLE"
        ));

        // A room readable by the pinned PMS assignment publishes even though
        // the property is not in the retired native `open` state.
        let pms_receipt = run_handover(
            &pool,
            "author",
            "grant-author-handover",
            now,
            "social-pg-handover-0004",
            handover_publish(&date, &["other"], &[("pms_record", "room-1", 5)]),
        )
        .await
        .unwrap();
        assert_eq!(pms_receipt.id, "post-post-draft-social-pg-handover-0004");

        // The pinned assignment without `pms.read`/housekeeping cannot read
        // the same room as the handover author.
        let pms_denied = run_handover(
            &pool,
            "author",
            "grant-author",
            now,
            "social-pg-handover-0005",
            handover_publish(&date, &["other"], &[("pms_record", "room-1", 5)]),
        )
        .await;
        assert!(matches!(
            pms_denied,
            Err(PgTransactionError::Business(error))
                if error.code == "HANDOVER_SOURCE_UNAVAILABLE"
        ));

        let posts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM social_posts WHERE purpose='handover'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(posts, 2);
    })
    .await;
}
