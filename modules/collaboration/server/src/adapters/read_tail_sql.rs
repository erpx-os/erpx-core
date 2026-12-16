//! Rust port of the `social_purchase_actor` fragment family from the
//! TypeScript `read-tail-sql.ts` (lane 827, largest remaining family:
//! 3 exports, 8 call sites across `work-social-read-policy.ts` and
//! `work-social-purchases.ts`).
//!
//! The Rust successor host is `notification_statement.rs`, which inlines
//! the same heads (`WORK_SOCIAL_QUEUE_PURCHASE_ACTOR_CTE` and the
//! `{prefix}SELECT 1 FROM social_purchase_actor WHERE {runtime}` arms).
//! These builders render byte-identical fragments; bind order, clock and
//! authority predicates stay at the call sites, exactly as in TypeScript.

/// `SELECT 1 FROM social_purchase_actor WHERE {predicate}` — TS
/// `socialPurchaseActorFeature`.
pub fn social_purchase_actor_feature(predicate: &str) -> String {
    format!("SELECT 1 FROM social_purchase_actor WHERE {predicate}")
}

/// `EXISTS(SELECT 1 FROM social_purchase_actor WHERE {predicate})` — TS
/// `socialPurchaseActorExists`, rendered through the feature builder so
/// the two stay byte-identical by construction.
pub fn social_purchase_actor_exists(predicate: &str) -> String {
    format!("EXISTS({})", social_purchase_actor_feature(predicate))
}

/// `WITH social_purchase_actor AS MATERIALIZED(SELECT {body}) ` (trailing
/// space) — TS `socialPurchaseActorCte`. Callers pass only their original
/// body fragment; the trailing space separates the CTE from the following
/// statement head at every call site.
pub fn social_purchase_actor_cte(body: &str) -> String {
    format!("WITH social_purchase_actor AS MATERIALIZED(SELECT {body}) ")
}

/// Queued-reply actor guard: the composed predicate from
/// `work-social-purchases.ts` (`queuedReplyRead`) and the Rust successor
/// arm `work_social_queue_claim_guard` in `notification_statement.rs`.
/// The question-source, runtime and access fragments are caller-owned
/// (native statement kinds / read-policy predicates); this helper owns
/// only the fixed post head, the actor CTE splice and the actor probe.
pub fn queued_social_reply_actor_exists(
    question_source: &str,
    cte_body: &str,
    runtime: &str,
    access: &str,
) -> String {
    format!(
        "EXISTS(SELECT 1 FROM social_posts p WHERE p.id=pending.post_id \
         AND p.company_id=pending.company_id AND p.state='published' \
         AND ({question_source}) AND EXISTS({cte}{probe}))",
        cte = social_purchase_actor_cte(cte_body),
        probe = social_purchase_actor_feature(&format!("{runtime} AND {access}")),
    )
}

/// `EXISTS(SELECT 1 FROM social_task_origins origin WHERE
/// origin.task_id=t.id AND origin.post_id=post.id)` — TS
/// `socialTaskOriginPostExists`. Fixed task alias `t` and post alias
/// `post` stay code-owned; no caller text is accepted.
pub const SOCIAL_TASK_ORIGIN_POST_EXISTS: &str =
    "EXISTS(SELECT 1 FROM social_task_origins origin WHERE origin.task_id=t.id AND origin.post_id=post.id)";

/// `{quantifier}SELECT 1 FROM social_task_origins {alias}{tail}` — TS
/// `socialTaskOriginGuard`. Only the quantifier, origin alias and joined
/// tail vary; the fixed head stays here.
pub fn social_task_origin_guard(quantifier: &str, alias: &str, tail: &str) -> String {
    format!("{quantifier}SELECT 1 FROM social_task_origins {alias}{tail}")
}

/// `EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND
/// f.target_type={target_type} AND f.target_id={target_id})` — TS
/// `socialFollowPostExists`. Callers pass only code-owned refs (quoted
/// literal / qualified column), as in TypeScript.
pub fn social_follow_post_exists(target_type: &str, target_id: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=? AND f.target_type={target_type} AND f.target_id={target_id})"
    )
}

const WORKFORCE_ACTOR_SCOPE_COLUMNS: &str =
    "(SELECT ?::text company_id,?::text branch_id,?::text department_id)";

/// `EXISTS(SELECT 1 FROM {columns} workforce_actor_scope WHERE {where})`
/// — TS `workforceActorScopeExists`. The three scope binds stay first,
/// ahead of the caller-owned authority tail.
pub fn workforce_actor_scope_exists(where_clause: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM {WORKFORCE_ACTOR_SCOPE_COLUMNS} workforce_actor_scope WHERE {where_clause})"
    )
}

/// `SELECT {cols},` — TS `socialCommentHead`. Only the qualified column
/// list is parameterized; each caller's tail, table and binds stay local.
pub fn social_comment_head(cols: &str) -> String {
    format!("SELECT {cols},")
}

/// `SELECT 1 FROM ({source_rows}) source JOIN ({purchase_sources})
/// social_project_source ON ... WHERE NOT ({predicate})` — TS
/// `projectPurchaseSourceAbsent`. Fixed `p.company_id` head; only the
/// trailing authorization predicate varies.
pub fn project_purchase_source_absent(
    source_rows: &str,
    purchase_sources: &str,
    predicate: &str,
) -> String {
    format!(
        "SELECT 1 FROM ({source_rows}) source JOIN ({purchase_sources}) social_project_source ON social_project_source.source_kind=source.kind AND social_project_source.source_id=source.id AND social_project_source.company_id=p.company_id WHERE NOT ({predicate})"
    )
}

/// `(SELECT jsonb_agg(to_jsonb({alias}) ORDER BY {alias}.id) FROM
/// social_post_revisions {alias} {tail})` — TS `socialPostRevisionsAggBy`
/// (module-private there; kept private here).
fn social_post_revisions_agg_by(alias: &str, tail: &str) -> String {
    format!(
        "(SELECT jsonb_agg(to_jsonb({alias}) ORDER BY {alias}.id) FROM social_post_revisions {alias} {tail})"
    )
}

/// TS `socialPostRevisionsFileAgg`: the `revision` alias rendering of
/// `social_post_revisions_agg_by`, byte-identical to the TS wrapper.
pub fn social_post_revisions_file_agg(tail: &str) -> String {
    social_post_revisions_agg_by("revision", tail)
}

/// `NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE
/// ps.post_id={post}.id AND ps.source_kind='pms_record'{tail})` — TS
/// `socialPostSourcePmsGuard`. Only the post alias and trailing
/// condition vary.
pub fn social_post_source_pms_guard(post: &str, tail: &str) -> String {
    format!(
        "NOT EXISTS(SELECT 1 FROM social_post_sources ps WHERE ps.post_id={post}.id AND ps.source_kind='pms_record'{tail})"
    )
}

/// `EXISTS(SELECT 1 FROM ({rows}) {alias} WHERE {alias}.id={source_ref}
/// AND {alias}.company_id={company_ref})` — TS `socialPmsSourceFactExists`.
/// Only the fact rows, alias and source/company references vary.
pub fn social_pms_source_fact_exists(
    rows: &str,
    alias: &str,
    source_ref: &str,
    company_ref: &str,
) -> String {
    format!(
        "EXISTS(SELECT 1 FROM ({rows}) {alias} WHERE {alias}.id={source_ref} AND {alias}.company_id={company_ref})"
    )
}
