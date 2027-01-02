//! Collaboration social-source policy over migrated PostgreSQL.
//!
//! Proves the direct port decides like the retained planner spans: every
//! audience arm (company, branch, department, participants, team, project),
//! the post-driven assignment fence (incl. department-in-branch), the
//! current-assignment PMS fence, PMS-record and handover source fences, the
//! selected-comments snapshot limits, and the full guard predicate.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_collaboration_server::public::social_source_policy::{
    PostRead, PublishedPost, SourceGuard, SourceItem, SourceRead, SourceSnapshot, into_business,
    read_published_post, source_guard, source_hash, source_snapshot,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::Connection;

const NOW: i64 = 1_700_000_000_000;

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES\
         ('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('branch-1','branch','branch-1','Branch 1','company','company','branch-1','active',1),\
         ('branch-2','branch','branch-2','Branch 2','company','company','branch-2','active',1),\
         ('dept-1','department','dept-1','Dept 1','branch-1','company','branch-1','active',1),\
         ('dept-2','department','dept-2','Dept 2','branch-2','company','branch-2','active',1);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES\
         ('*','manager','Manager',true,1,'active'),\
         ('*','reader','Reader',true,1,'active'),\
         ('*','viewer','Viewer',true,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES\
         ('*','manager',1,'[\"pms.read\",\"pms.reservations\",\"pms.frontdesk\",\"pms.cashier\",\"pms.inspect\",\"pms.housekeeping\",\"pms.approve\",\"pms.audit\",\"pms.reports\",\"finance.read\",\"finance.approve\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0),\
         ('*','reader',1,'[\"pms.read\",\"pms.frontdesk\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0),\
         ('*','viewer',1,'[]','[]','[\"holding\"]','system',0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES\
         ('a-holding','user-holding','manager','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('a-branch','user-branch','manager','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL),\
         ('a-branch2','user-branch2','manager','[]','company','branch-2',0,9000000000000,NULL,1,'branch','branch-2',NULL,'manual',NULL),\
         ('a-dept','user-dept','manager','[]','company','branch-1',0,9000000000000,NULL,1,'department','dept-1',NULL,'manual',NULL),\
         ('a-dept2','user-dept2','manager','[]','company','branch-2',0,9000000000000,NULL,1,'department','dept-2',NULL,'manual',NULL),\
         ('a-reader','user-reader','reader','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('a-viewer','user-viewer','viewer','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('a-multi-mgr','user-multi','manager','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('a-multi-viewer','user-multi','viewer','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
         INSERT INTO staff_projects(id,company_id,title,owner_user_id,version,created_at,updated_at) VALUES\
         ('pr-1','company','Project 1','user-holding',1,100,100),\
         ('pr-2','company','Project 2','user-branch',1,100,100);\
         INSERT INTO staff_project_members(project_id,user_id,added_by,created_at) VALUES\
         ('pr-1','user-branch','user-holding',100);\
         INSERT INTO staff_tasks(id,company_id,title,creator_user_id,assignee_user_id,due_at,created_at,updated_at) VALUES\
         ('task-1','company','Task 1','user-holding','user-branch',9000000000000,100,100),\
         ('task-2','company','Task 2','user-holding','user-holding',9000000000000,100,100);\
         INSERT INTO messaging_teams(id,company_id,name,owner_id,version,created_at,organization_managed) VALUES\
         ('team-1','company','Team 1','user-holding',1,100,false),\
         ('team-org','company','Team Org','user-holding',1,100,true);\
         INSERT INTO messaging_team_members(team_id,user_id) VALUES\
         ('team-1','user-branch'),('team-org','user-branch');\
         INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES\
         ('property','company','branch-1','Grand Hotel','2026-10-05','open','{}',1,'creator',100);\
         INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES\
         ('reservation','property','reservation','{\"state\":\"confirmed\"}',1,100);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    post(
        pool,
        "post-company",
        None,
        None,
        "company",
        None,
        "update",
        None,
    )
    .await;
    post(
        pool,
        "post-branch1",
        Some("branch-1"),
        None,
        "branch",
        None,
        "update",
        None,
    )
    .await;
    post(
        pool,
        "post-dept1",
        Some("branch-1"),
        Some("dept-1"),
        "department",
        None,
        "update",
        None,
    )
    .await;
    post(
        pool,
        "post-participants",
        None,
        None,
        "participants",
        None,
        "update",
        None,
    )
    .await;
    post(
        pool,
        "post-team",
        None,
        None,
        "team",
        Some("team-1"),
        "update",
        None,
    )
    .await;
    post(
        pool,
        "post-team-org",
        None,
        None,
        "team",
        Some("team-org"),
        "update",
        None,
    )
    .await;
    post(
        pool,
        "post-project",
        None,
        None,
        "project",
        Some("pr-1"),
        "update",
        None,
    )
    .await;
    post(
        pool,
        "post-pms",
        None,
        None,
        "company",
        None,
        "update",
        Some(("pms_record", "reservation")),
    )
    .await;
    post(
        pool,
        "post-handover-task",
        None,
        None,
        "company",
        None,
        "handover",
        Some(("staff_task", "task-1")),
    )
    .await;
    post(
        pool,
        "post-handover-task-denied",
        None,
        None,
        "company",
        None,
        "handover",
        Some(("staff_task", "task-2")),
    )
    .await;
    post(
        pool,
        "post-update-task",
        None,
        None,
        "company",
        None,
        "update",
        Some(("staff_task", "task-2")),
    )
    .await;
    post(
        pool,
        "post-handover-project",
        None,
        None,
        "company",
        None,
        "handover",
        Some(("staff_project", "pr-2")),
    )
    .await;
    post(
        pool,
        "post-linked",
        None,
        None,
        "company",
        None,
        "update",
        None,
    )
    .await;
    post(
        pool,
        "post-comments",
        None,
        None,
        "company",
        None,
        "update",
        None,
    )
    .await;
    sqlx::query("INSERT INTO social_post_participants(post_id,user_id) VALUES('post-participants','user-branch')")
        .execute(pool.raw()).await.unwrap();
    sqlx::query("UPDATE social_posts SET linked_module='pms',linked_record_id='reservation',linked_record_label='Reservation' WHERE id='post-linked'")
        .execute(pool.raw()).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO social_comments(id,post_id,author_id,author_name,body,state,created_at,updated_at,version) VALUES\
         ('c-1','post-comments','user-holding','Holding','First',\
         'published',100,100,1),\
         ('c-2','post-comments','user-branch','Branch','Second','published',101,101,1),\
         ('c-3','post-comments','user-branch','Branch','Gone','tombstoned',102,102,1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn post(
    pool: &DatabasePool,
    id: &str,
    branch: Option<&str>,
    department: Option<&str>,
    audience_kind: &str,
    audience_id: Option<&str>,
    purpose: &str,
    source: Option<(&str, &str)>,
) {
    sqlx::query(
        "INSERT INTO social_posts(id,kind,author_id,author_name,company_id,branch_id,department_id,body,state,version,created_at,updated_at,audience_kind,audience_id,purpose) \
         VALUES($1,'team','user-holding','Holding','company',$2,$3,'Body of $1','published',1,100,100,$4,$5,$6)",
    )
    .bind(id)
    .bind(branch)
    .bind(department)
    .bind(audience_kind)
    .bind(audience_id)
    .bind(purpose)
    .execute(pool.raw())
    .await
    .unwrap();
    if let Some((kind, source_id)) = source {
        sqlx::query(
            "INSERT INTO social_post_sources(post_id,ordinal,source_kind,source_id) VALUES($1,0,$2,$3)",
        )
        .bind(id)
        .bind(kind)
        .bind(source_id)
        .execute(pool.raw())
        .await
        .unwrap();
    }
}

async fn read(
    pool: &DatabasePool,
    user: &str,
    branch: Option<&str>,
    department: Option<&str>,
    assignment: Option<&str>,
    post_id: &str,
) -> Result<PublishedPost, BusinessError> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    let result = read_published_post(
        &mut tx,
        PostRead {
            company_id: "company",
            user_id: user,
            branch_id: branch,
            department_id: department,
            assignment_id: assignment,
            post_id,
            now: NOW,
        },
    )
    .await;
    match result {
        Ok(post) => {
            tx.commit().await.unwrap();
            Ok(post)
        }
        Err(error) => {
            tx.rollback().await.ok();
            Err(into_business(error))
        }
    }
}

async fn denied(
    pool: &DatabasePool,
    user: &str,
    branch: Option<&str>,
    department: Option<&str>,
    post_id: &str,
) {
    let error = read(pool, user, branch, department, None, post_id)
        .await
        .expect_err("post must be denied");
    assert_eq!(error.code, "POST_NOT_FOUND", "{post_id} for {user}");
}

async fn allowed(
    pool: &DatabasePool,
    user: &str,
    branch: Option<&str>,
    department: Option<&str>,
    post_id: &str,
) -> PublishedPost {
    read(pool, user, branch, department, None, post_id)
        .await
        .unwrap_or_else(|e| panic!("{post_id} must allow {user}: {}", e.code))
}

#[tokio::test]
async fn audiences_and_actor_scopes_decide_like_the_oracle() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        // Company audience: any scoped assignment, actor tail is branch-kind.
        let post = allowed(&pool, "user-holding", None, None, "post-company").await;
        assert_eq!(post.audience_kind.as_deref(), Some("company"));
        assert_eq!(post.purpose, "update");
        // Branch post: branch actor in branch passes; other branch denied by
        // the actor tail; department actor in the same branch passes via
        // department-in-branch.
        allowed(&pool, "user-branch", Some("branch-1"), None, "post-branch1").await;
        denied(
            &pool,
            "user-branch2",
            Some("branch-2"),
            None,
            "post-branch1",
        )
        .await;
        allowed(
            &pool,
            "user-dept",
            Some("branch-1"),
            Some("dept-1"),
            "post-branch1",
        )
        .await;
        denied(
            &pool,
            "user-dept2",
            Some("branch-2"),
            Some("dept-2"),
            "post-branch1",
        )
        .await;
        // Department post: only the matching department assignment passes.
        allowed(
            &pool,
            "user-dept",
            Some("branch-1"),
            Some("dept-1"),
            "post-dept1",
        )
        .await;
        denied(&pool, "user-branch", Some("branch-1"), None, "post-dept1").await;
        denied(&pool, "user-holding", None, None, "post-dept1").await;
        denied(
            &pool,
            "user-dept2",
            Some("branch-2"),
            Some("dept-2"),
            "post-dept1",
        )
        .await;
        // Participants and team arms.
        allowed(
            &pool,
            "user-branch",
            Some("branch-1"),
            None,
            "post-participants",
        )
        .await;
        denied(&pool, "user-holding", None, None, "post-participants").await;
        allowed(&pool, "user-branch", Some("branch-1"), None, "post-team").await;
        denied(&pool, "user-holding", None, None, "post-team").await;
        denied(
            &pool,
            "user-branch",
            Some("branch-1"),
            None,
            "post-team-org",
        )
        .await;
        // Project audience: owner and member pass, non-member denied.
        let project = allowed(&pool, "user-holding", None, None, "post-project").await;
        assert_eq!(project.audience_id.as_deref(), Some("pr-1"));
        allowed(&pool, "user-branch", Some("branch-1"), None, "post-project").await;
        denied(
            &pool,
            "user-branch2",
            Some("branch-2"),
            None,
            "post-project",
        )
        .await;
        denied(
            &pool,
            "user-dept",
            Some("branch-1"),
            Some("dept-1"),
            "post-project",
        )
        .await;
        // Missing post and actor without any assignment both read as absent.
        denied(&pool, "user-holding", None, None, "post-missing").await;
        denied(&pool, "user-outsider", None, None, "post-company").await;
    })
    .await;
}

#[tokio::test]
async fn pms_sources_and_the_current_assignment_fence() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        // Readable PMS source (pms.read + frontdesk on the same assignment).
        allowed(&pool, "user-reader", None, None, "post-pms").await;
        allowed(&pool, "user-holding", None, None, "post-pms").await;
        // Unreadable PMS source fails closed although the audience is company.
        denied(&pool, "user-viewer", None, None, "post-pms").await;
        // Pinning the readable assignment passes; pinning the viewer
        // assignment or an unknown assignment fails the fence.
        let pinned = read(
            &pool,
            "user-multi",
            None,
            None,
            Some("a-multi-mgr"),
            "post-pms",
        )
        .await
        .expect("manager pin must pass");
        assert_eq!(pinned.id, "post-pms");
        for pin in ["a-multi-viewer", "a-nope"] {
            let error = read(&pool, "user-multi", None, None, Some(pin), "post-pms")
                .await
                .expect_err("wrong assignment pin must fail");
            assert_eq!(error.code, "POST_NOT_FOUND", "pin {pin}");
        }
        // Without a pin the manager assignment satisfies the readable fence.
        allowed(&pool, "user-multi", None, None, "post-pms").await;
    })
    .await;
}

#[tokio::test]
async fn handover_purpose_fences_unreadable_sources() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        // Task creator and assignee can read the handover post.
        allowed(&pool, "user-holding", None, None, "post-handover-task").await;
        allowed(
            &pool,
            "user-branch",
            Some("branch-1"),
            None,
            "post-handover-task",
        )
        .await;
        // The same task under a non-handover purpose is not fenced.
        allowed(
            &pool,
            "user-branch",
            Some("branch-1"),
            None,
            "post-update-task",
        )
        .await;
        // Unrelated reader loses the handover post entirely.
        denied(
            &pool,
            "user-branch",
            Some("branch-1"),
            None,
            "post-handover-task-denied",
        )
        .await;
        denied(&pool, "user-reader", None, None, "post-handover-task").await;
        // Staff-project handover source: owner passes, non-member denied.
        allowed(
            &pool,
            "user-branch",
            Some("branch-1"),
            None,
            "post-handover-project",
        )
        .await;
        denied(&pool, "user-holding", None, None, "post-handover-project").await;
    })
    .await;
}

async fn snapshot(
    pool: &DatabasePool,
    user: &str,
    branch: Option<&str>,
    department: Option<&str>,
    post_id: &str,
    ids: &[&str],
) -> Result<SourceSnapshot, BusinessError> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    let owned: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
    let result = source_snapshot(
        &mut tx,
        SourceRead {
            company_id: "company",
            user_id: user,
            branch_id: branch,
            department_id: department,
            assignment_id: None,
            post_id,
            comment_ids: &owned,
            now: NOW,
        },
    )
    .await;
    match result {
        Ok(snapshot) => {
            tx.commit().await.unwrap();
            Ok(snapshot)
        }
        Err(error) => {
            tx.rollback().await.ok();
            Err(into_business(error))
        }
    }
}

#[tokio::test]
async fn snapshot_selects_comments_and_enforces_limits() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let done = snapshot(
            &pool,
            "user-holding",
            None,
            None,
            "post-comments",
            &["c-2", "c-1", "c-2"],
        )
        .await
        .expect("selected comments must snapshot");
        assert_eq!(done.comment_ids, vec!["c-1", "c-2"]);
        assert_eq!(done.sources.len(), 3);
        assert_eq!(done.sources[0].id, "post-comments");
        assert_eq!(done.sources[1].id, "c-1");
        let post_item = SourceItem {
            id: &done.sources[0].id,
            body: &done.sources[0].body,
            author: &done.sources[0].author,
            version: done.sources[0].version,
        };
        let comment_items: Vec<SourceItem> = done.sources[1..]
            .iter()
            .map(|source| SourceItem {
                id: &source.id,
                body: &source.body,
                author: &source.author,
                version: source.version,
            })
            .collect();
        assert_eq!(done.hash, source_hash(&post_item, &comment_items));
        let bare = snapshot(&pool, "user-holding", None, None, "post-comments", &[])
            .await
            .expect("empty selection must snapshot");
        assert_eq!(bare.sources.len(), 1);
        assert_eq!(bare.hash, source_hash(&post_item, &[]));
        for (ids, code) in [
            (vec!["c-9"], "SOURCE_CHANGED"),
            (vec!["c-3"], "SOURCE_CHANGED"),
        ] {
            let error = snapshot(&pool, "user-holding", None, None, "post-comments", &ids)
                .await
                .expect_err("missing or tombstoned comment must fail");
            assert_eq!(error.code, code);
        }
        let many: Vec<String> = (0..21).map(|n| format!("c-x{n}")).collect();
        let many_refs: Vec<&str> = many.iter().map(String::as_str).collect();
        let error = snapshot(
            &pool,
            "user-holding",
            None,
            None,
            "post-comments",
            &many_refs,
        )
        .await
        .expect_err("21 comments must fail the limit");
        assert_eq!(error.code, "SOURCE_LIMIT");
        let error = snapshot(&pool, "user-holding", None, None, "post-linked", &[])
            .await
            .expect_err("linked post must be unsupported");
        assert_eq!(error.code, "SOURCE_UNSUPPORTED");
        let error = snapshot(&pool, "user-viewer", None, None, "post-pms", &[])
            .await
            .expect_err("unreadable post must not snapshot");
        assert_eq!(error.code, "POST_NOT_FOUND");
    })
    .await;
}

#[tokio::test]
async fn guard_retains_only_current_sources() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        // command_assertions is a transaction-local view (migration 1039):
        // retention is observable only inside the guard transaction, so the
        // helper reads the retained ok flag before committing.
        assert_eq!(
            guard(&pool, "g-ok", "post-company", 1, "user-holding", None)
                .await
                .expect("current source must be retained"),
            1
        );
        // Stale version and unreadable PMS source retain no assertion; the
        // ok=0 insert violates the table check and collapses unavailable.
        for (key, post_id, version, user, pin) in [
            ("g-stale", "post-company", 99, "user-holding", None),
            ("g-pms", "post-pms", 1, "user-viewer", None),
            (
                "g-pms-pin",
                "post-pms",
                1,
                "user-multi",
                Some("a-multi-viewer"),
            ),
        ] {
            let error = guard(&pool, key, post_id, version, user, pin)
                .await
                .expect_err("stale source must not be retained");
            assert_eq!(error.code, "SOCIAL_SOURCE_POLICY_UNAVAILABLE", "{key}");
        }
        assert_eq!(
            guard(
                &pool,
                "g-pms-ok",
                "post-pms",
                1,
                "user-multi",
                Some("a-multi-mgr")
            )
            .await
            .expect("pinned readable PMS source must be retained"),
            1
        );
    })
    .await;
}

async fn guard(
    pool: &DatabasePool,
    key: &str,
    post_id: &str,
    version: i64,
    user: &str,
    assignment: Option<&str>,
) -> Result<i64, BusinessError> {
    let mut connection = pool.raw().acquire().await.unwrap();
    let mut tx = connection.begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    let result = source_guard(
        &mut tx,
        SourceGuard {
            key,
            step: "source-participant-0",
            post_id,
            company_id: "company",
            version,
            user_id: user,
            assignment_id: assignment,
            now: NOW,
        },
    )
    .await;
    match result {
        Ok(()) => {
            let ok: i64 = sqlx::query_scalar(
                "SELECT ok FROM command_assertions WHERE command_id=$1 AND step='source-participant-0'",
            )
            .bind(key)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            Ok(ok)
        }
        Err(error) => {
            tx.rollback().await.ok();
            Err(into_business(error))
        }
    }
}
