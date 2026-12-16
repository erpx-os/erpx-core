//! Lane 827 pins for the Rust `social_purchase_actor` fragment family,
//! converted from the TypeScript read-tail r39/r40 byte oracles
//! (`read-tail-r39-dedupe.test.ts`, `read-tail-r40-dedupe.test.ts`).
//! Each expected string is the original TS rendering, byte for byte.
use erpx_collaboration_server::public::read_tail_sql::{
    SOCIAL_TASK_ORIGIN_POST_EXISTS, project_purchase_source_absent, queued_social_reply_actor_exists,
    social_comment_head, social_follow_post_exists, social_pms_source_fact_exists,
    social_post_revisions_file_agg, social_post_source_pms_guard, social_purchase_actor_cte,
    social_purchase_actor_exists, social_purchase_actor_feature, social_task_origin_guard,
    workforce_actor_scope_exists,
};

// The three original CTE bodies from the pre-r39 call sites (r39 oracle).
const SELECTED_BODY: &str = "?::text user_id,?::text assignment_id,?::text role,?::text company_id,${clock} now_ms WHERE ${workforceActorScopeExists(current.where)}";
const CURRENT_BODY: &str = "g.user_id,g.id assignment_id,g.role,g.company_id,${clock} now_ms FROM assignments g WHERE g.user_id=? AND g.company_id=? AND (?::text IS NULL OR g.id=?) AND iam_assignment_active(g.id,${clock}) AND iam_principal_active(g.user_id,g.company_id,${clock})";
const QUEUED_BODY: &str = "${actor}->>'userId' user_id,${actor}->>'assignmentId' assignment_id,${actor}->>'role' role,pending.company_id,${now} now_ms WHERE ${queuedSocialReplyAuthorityPredicate()}";

#[test]
fn feature_renders_the_fixed_actor_probe_head() {
    assert_eq!(
        social_purchase_actor_feature("TRUE"),
        "SELECT 1 FROM social_purchase_actor WHERE TRUE"
    );
    assert_eq!(
        social_purchase_actor_feature(
            "scheduled('social_purchase_actor.company_id','collaboration')"
        )
        .matches("SELECT ")
        .count(),
        1
    );
}

#[test]
fn exists_wraps_the_feature_byte_identically() {
    for predicate in ["TRUE", "NOT (p.purpose='handover') OR TRUE", "a AND b"] {
        assert_eq!(
            social_purchase_actor_exists(predicate),
            format!("EXISTS({})", social_purchase_actor_feature(predicate))
        );
        assert_eq!(
            social_purchase_actor_exists(predicate),
            format!("EXISTS(SELECT 1 FROM social_purchase_actor WHERE {predicate})")
        );
    }
}

#[test]
fn cte_renders_all_three_original_bodies_byte_identically() {
    for body in [SELECTED_BODY, CURRENT_BODY, QUEUED_BODY] {
        assert_eq!(
            social_purchase_actor_cte(body),
            format!("WITH social_purchase_actor AS MATERIALIZED(SELECT {body}) ")
        );
    }
    assert!(social_purchase_actor_cte("x").ends_with(") "));
    assert_eq!(social_purchase_actor_cte("x").matches("SELECT ").count(), 1);
}

#[test]
fn queued_reply_guard_composes_the_ts_and_native_successor_bytes() {
    let rendered = queued_social_reply_actor_exists("QUESTION", QUEUED_BODY, "RUNTIME", "ACCESS");
    assert_eq!(
        rendered,
        format!(
            "EXISTS(SELECT 1 FROM social_posts p WHERE p.id=pending.post_id AND p.company_id=pending.company_id AND p.state='published' AND (QUESTION) AND EXISTS(WITH social_purchase_actor AS MATERIALIZED(SELECT {QUEUED_BODY}) SELECT 1 FROM social_purchase_actor WHERE RUNTIME AND ACCESS))"
        )
    );
    // The probe after the CTE keeps the TS call-site spacing: the CTE's
    // trailing space is the only separator before SELECT.
    assert!(rendered.contains(") SELECT 1 FROM social_purchase_actor WHERE RUNTIME AND ACCESS"));
}

#[test]
fn no_builder_adds_a_lock_write_or_extra_statement() {
    for rendered in [
        social_purchase_actor_feature("TRUE"),
        social_purchase_actor_exists("TRUE"),
        social_purchase_actor_cte("x"),
        queued_social_reply_actor_exists("q", "b", "r", "a"),
    ] {
        assert!(!rendered.contains("LOCK TABLE"));
        assert!(!rendered.contains("FOR UPDATE"));
        assert!(!rendered.contains("INSERT INTO"));
        assert!(!rendered.contains("UPDATE "));
        assert!(!rendered.contains(';'));
    }
}

// Lane 920: remaining read-tail-sql.ts fragment family, byte-identical
// to the TS builders (call-site args from work-task-purchase-source.ts,
// work-task-read-policy.ts, social.ts, social-home.ts,
// work-social-read-policy.ts, social-source-policy.ts, work-social-source.ts).

#[test]
fn task_origin_family_renders_byte_identically() {
    assert_eq!(
        SOCIAL_TASK_ORIGIN_POST_EXISTS,
        "EXISTS(SELECT 1 FROM social_task_origins origin WHERE origin.task_id=t.id AND origin.post_id=post.id)"
    );
    assert_eq!(
        social_task_origin_guard("EXISTS(", "origin", " JOIN social_posts post ON post.id=origin.post_id AND post.company_id=t.company_id WHERE origin.task_id=t.id AND PRED"),
        "EXISTS(SELECT 1 FROM social_task_origins origin JOIN social_posts post ON post.id=origin.post_id AND post.company_id=t.company_id WHERE origin.task_id=t.id AND PRED"
    );
    assert_eq!(
        social_task_origin_guard("NOT EXISTS(", "task_read_origin", " JOIN X WHERE Y"),
        "NOT EXISTS(SELECT 1 FROM social_task_origins task_read_origin JOIN X WHERE Y"
    );
}

#[test]
fn follow_and_scope_guards_render_byte_identically() {
    assert_eq!(
        social_follow_post_exists("'post'", "p.id"),
        "EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='post' AND f.target_id=p.id)"
    );
    assert_eq!(
        social_follow_post_exists("'person'", "p.author_id"),
        "EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type='person' AND f.target_id=p.author_id)"
    );
    assert_eq!(
        workforce_actor_scope_exists("workforce_actor_scope.company_id=?"),
        "EXISTS(SELECT 1 FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE workforce_actor_scope.company_id=?)"
    );
}

#[test]
fn comment_head_and_project_absence_render_byte_identically() {
    assert_eq!(social_comment_head("c.id,c.body"), "SELECT c.id,c.body,");
    assert_eq!(
        project_purchase_source_absent("ROWS", "PURCHASES", "PRED"),
        "SELECT 1 FROM (ROWS) source JOIN (PURCHASES) social_project_source ON social_project_source.source_kind=source.kind AND social_project_source.source_id=source.id AND social_project_source.company_id=p.company_id WHERE NOT (PRED)"
    );
}

#[test]
fn revisions_agg_and_pms_guards_render_byte_identically() {
    assert_eq!(
        social_post_revisions_file_agg("JOIN social_posts post ON post.id=revision.post_id WHERE post.company_id=t.company_id"),
        "(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision JOIN social_posts post ON post.id=revision.post_id WHERE post.company_id=t.company_id)"
    );
    assert_eq!(
        social_post_source_pms_guard("p", ""),
        "NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=p.id AND ps.source_kind='pms_record')"
    );
    assert_eq!(
        social_post_source_pms_guard("post", " AND X"),
        "NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id=post.id AND ps.source_kind='pms_record' AND X)"
    );
    assert_eq!(
        social_pms_source_fact_exists("FACTS", "included_pms", "native_source.source_id", "p.company_id"),
        "EXISTS(SELECT 1 FROM (FACTS) included_pms WHERE included_pms.id=native_source.source_id AND included_pms.company_id=p.company_id)"
    );
}

#[test]
fn lane920_builders_add_no_write_lock_or_extra_statement() {
    for rendered in [
        SOCIAL_TASK_ORIGIN_POST_EXISTS.to_owned(),
        social_task_origin_guard("EXISTS(", "origin", " WHERE X"),
        social_follow_post_exists("'post'", "p.id"),
        workforce_actor_scope_exists("X"),
        social_comment_head("c.id"),
        project_purchase_source_absent("R", "P", "X"),
        social_post_revisions_file_agg("WHERE X"),
        social_post_source_pms_guard("p", ""),
        social_pms_source_fact_exists("R", "a", "s", "c"),
    ] {
        assert!(!rendered.contains("LOCK TABLE"), "{rendered}");
        assert!(!rendered.contains("FOR UPDATE"), "{rendered}");
        assert!(!rendered.contains("INSERT INTO"), "{rendered}");
        assert!(!rendered.contains(';'), "{rendered}");
    }
}
