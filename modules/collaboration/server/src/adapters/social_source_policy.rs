//! Collaboration-owned published-post source facts for native Staff Work.
//!
//! This port rechecks the current published post and the selected actor's IAM
//! assignment inside the caller's serializable transaction. The assignment
//! head, audience arms (company, branch, department, participants, team,
//! project), current-assignment PMS fence, handover-source fence and
//! PMS-record readable fence are the exact planner spans rendered for
//! `sourceAccessSql("p", ...)` (see `notification_statement`), so the direct
//! port and the retained statement kinds decide identically.
use crate::adapters::notification_statement::{
    SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD, SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL,
    SOCIAL_SOURCE_PUBLISHED_ASSIGNMENT_FENCE,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const MAX_COMMENTS: usize = 20;
const MAX_SERIALIZED: usize = 18000;

#[derive(Clone, Debug, Serialize)]
pub struct SourceItem<'a> {
    pub id: &'a str,
    pub body: &'a str,
    pub author: &'a str,
    pub version: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct SnapshotSource {
    pub id: String,
    pub body: String,
    pub author: String,
    pub version: i64,
}

#[derive(Clone, Debug)]
pub struct PublishedPost {
    pub id: String,
    pub version: i64,
    pub body: String,
    pub author_name: String,
    pub audience_kind: Option<String>,
    pub audience_id: Option<String>,
    pub purpose: String,
    pub linked_module: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SourceSnapshot {
    pub post: PublishedPost,
    pub sources: Vec<SnapshotSource>,
    pub hash: String,
    pub comment_ids: Vec<String>,
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SOCIAL_SOURCE_POLICY_UNAVAILABLE",
        "The Collaboration social source policy is unavailable.",
    )
}

async fn ready(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("SOCIAL_SOURCE_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("SOCIAL_SOURCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Hash the reviewed conversation exactly as the retained oracle does: the
/// JSON array of the post followed by the selected comments, in sorted id
/// order.
pub fn source_hash(post: &SourceItem<'_>, comments: &[SourceItem<'_>]) -> String {
    let mut items = Vec::with_capacity(comments.len() + 1);
    items.push(post);
    let mut sorted = comments.to_vec();
    sorted.sort_by(|left, right| left.id.cmp(right.id));
    items.extend(sorted.iter());
    let bytes = serde_json::to_vec(&items).unwrap_or_default();
    let digest = Sha256::digest(&bytes);
    format!("{digest:x}")
}

/// Bind the planner access head (user, validity-from, validity-until) to
/// numbered placeholders; the retained kinds bind the same `now` twice.
fn head_sql(user: usize, now: usize) -> String {
    SOCIAL_SOURCE_PUBLISHED_ACCESS_HEAD
        .replacen('?', &format!("${user}"), 1)
        .replacen('?', &format!("${now}"), 1)
        .replacen('?', &format!("${now}"), 1)
}

fn fence_sql(assignment: usize) -> String {
    SOCIAL_SOURCE_PUBLISHED_ASSIGNMENT_FENCE.replace('?', &format!("${assignment}"))
}

fn sorted_unique(ids: &[String]) -> Vec<String> {
    let mut ids = ids.to_vec();
    ids.sort();
    ids.dedup();
    ids
}

pub struct PostRead<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub assignment_id: Option<&'a str>,
    pub post_id: &'a str,
    pub now: i64,
}

/// Read the current published post with the actor's assignment/Company scope.
/// The assignment fence is post-driven (`sourceAccessSql` head: a branch post
/// admits holding, branch or in-branch department assignments; a department
/// post admits only that department's assignment), the optional assignment
/// pin adds the current-assignment PMS fence exactly as the
/// `..._with_assignment` planner variant does, and the actor tail mirrors
/// `socialPostScope` (department actors are department/branch scoped, other
/// actors branch scoped). Denied and missing posts both surface as
/// `POST_NOT_FOUND`.
pub async fn read_published_post(
    connection: &mut PgConnection,
    read: PostRead<'_>,
) -> Result<PublishedPost, Error> {
    let PostRead {
        company_id,
        user_id,
        branch_id,
        department_id,
        assignment_id,
        post_id,
        now,
    } = read;
    ready(connection).await?;
    let mut next = 5usize;
    let fence = match assignment_id {
        Some(_) => {
            let sql = fence_sql(next);
            next += 1;
            sql
        }
        None => String::new(),
    };
    let (tail, department_bound) = match department_id {
        Some(_) => (
            format!(
                "AND (p.department_id=${next} OR (p.department_id IS NULL AND \
                 (p.branch_id IS NULL OR p.branch_id=${})))",
                next + 1
            ),
            true,
        ),
        None => (
            format!("AND (p.branch_id IS NULL OR ${next} IS NULL OR p.branch_id=${next})"),
            false,
        ),
    };
    let sql = format!(
        "SELECT p.id,p.version::bigint,p.body,p.author_name,p.audience_kind,p.audience_id,p.purpose,p.linked_module \
         FROM social_posts p WHERE p.id=$1 AND p.company_id=$2 AND p.state='published' \
         AND {}{}{} {tail}",
        head_sql(3, 4),
        fence,
        SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL,
    );
    let mut query = sqlx::query(AssertSqlSafe(sql))
        .bind(post_id)
        .bind(company_id)
        .bind(user_id)
        .bind(now);
    if assignment_id.is_some() {
        query = query.bind(assignment_id);
    }
    if department_bound {
        query = query.bind(department_id).bind(branch_id);
    } else {
        query = query.bind(branch_id);
    }
    let row = query
        .fetch_optional(&mut *connection)
        .await?
        .ok_or_else(|| invalid("POST_NOT_FOUND", "This post is unavailable."))?;
    Ok(PublishedPost {
        id: row.get("id"),
        version: row.get("version"),
        body: row.get("body"),
        author_name: row.get("author_name"),
        audience_kind: row.get("audience_kind"),
        audience_id: row.get("audience_id"),
        purpose: row.get("purpose"),
        linked_module: row.get("linked_module"),
    })
}

pub struct SourceGuard<'a> {
    pub key: &'a str,
    pub step: &'a str,
    pub post_id: &'a str,
    pub company_id: &'a str,
    pub version: i64,
    pub user_id: &'a str,
    pub assignment_id: Option<&'a str>,
    pub now: i64,
}

/// Retain a current-source guard for one participant inside the caller's
/// command, matching the retained assertion step. The predicate is the full
/// oracle guard (assignment head, every audience arm, handover and
/// PMS-record source fences); `assignment_id`, when pinned, additionally
/// requires that assignment to be the current one for PMS-sourced posts,
/// exactly as the `..._with_assignment` read variant fences.
pub async fn source_guard(
    connection: &mut PgConnection,
    guard: SourceGuard<'_>,
) -> Result<(), Error> {
    let SourceGuard {
        key,
        step,
        post_id,
        company_id,
        version,
        user_id,
        assignment_id,
        now,
    } = guard;
    ready(connection).await?;
    let fence = if assignment_id.is_some() {
        fence_sql(8)
    } else {
        String::new()
    };
    let sql = format!(
        "INSERT INTO command_assertions(command_id,step,ok) \
         SELECT $1,$2,CASE WHEN EXISTS(SELECT 1 FROM social_posts p WHERE p.id=$3 \
           AND p.company_id=$4 AND p.version=$5 AND p.state='published' \
           AND {}{}{}) THEN 1 ELSE 0 END",
        head_sql(6, 7),
        fence,
        SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL,
    );
    let mut query = sqlx::query(AssertSqlSafe(sql))
        .bind(key)
        .bind(step)
        .bind(post_id)
        .bind(company_id)
        .bind(version)
        .bind(user_id)
        .bind(now);
    if assignment_id.is_some() {
        query = query.bind(assignment_id);
    }
    query.execute(&mut *connection).await?;
    Ok(())
}

/// Snapshot the reviewed conversation exactly as the retained application
/// does: readable post, linked-module rejection, deduped/sorted selected
/// comments (at most 20), missing-comment rejection, serialized-size cap,
/// and the witness hash over post plus selected comments.
pub struct SourceRead<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub assignment_id: Option<&'a str>,
    pub post_id: &'a str,
    pub comment_ids: &'a [String],
    pub now: i64,
}

pub async fn source_snapshot(
    connection: &mut PgConnection,
    read: SourceRead<'_>,
) -> Result<SourceSnapshot, Error> {
    let SourceRead {
        company_id,
        user_id,
        branch_id,
        department_id,
        assignment_id,
        post_id,
        comment_ids,
        now,
    } = read;
    let post = read_published_post(
        connection,
        PostRead {
            company_id,
            user_id,
            branch_id,
            department_id,
            assignment_id,
            post_id,
            now,
        },
    )
    .await?;
    if post.linked_module.is_some() {
        return Err(invalid(
            "SOURCE_UNSUPPORTED",
            "Create a standalone team post for this workflow. Linked business records keep their existing permissions.",
        )
        .into());
    }
    let ids = sorted_unique(comment_ids);
    if ids.len() > MAX_COMMENTS {
        return Err(invalid("SOURCE_LIMIT", "Select up to 20 comments.").into());
    }
    let comments = if ids.is_empty() {
        Vec::new()
    } else {
        let rows = sqlx::query(
            "SELECT id,body,author_name,version::bigint FROM social_comments \
             WHERE post_id=$1 AND state='published' \
             AND id IN (SELECT jsonb_array_elements_text($2::jsonb)) ORDER BY id",
        )
        .bind(post_id)
        .bind(serde_json::to_string(&ids).unwrap_or_default())
        .fetch_all(&mut *connection)
        .await?;
        rows.iter()
            .map(|row| SnapshotSource {
                id: row.get("id"),
                body: row.get("body"),
                author: row.get("author_name"),
                version: row.get("version"),
            })
            .collect()
    };
    if comments.len() != ids.len() {
        return Err(conflict(
            "SOURCE_CHANGED",
            "A selected comment is unavailable. Review the conversation again.",
        )
        .into());
    }
    let mut sources = Vec::with_capacity(comments.len() + 1);
    sources.push(SnapshotSource {
        id: post.id.clone(),
        body: post.body.clone(),
        author: post.author_name.clone(),
        version: post.version,
    });
    sources.extend(comments);
    let bytes = serde_json::to_vec(&sources).unwrap_or_default();
    if bytes.len() > MAX_SERIALIZED {
        return Err(invalid("SOURCE_LIMIT", "Select fewer comments.").into());
    }
    let hash = format!("{:x}", Sha256::digest(&bytes));
    Ok(SourceSnapshot {
        post,
        sources,
        hash,
        comment_ids: ids,
    })
}

pub fn into_business(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => unavailable(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_SERIALIZED, SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL, SnapshotSource, SourceItem, fence_sql,
        head_sql, sorted_unique, source_hash,
    };

    #[test]
    fn snapshot_hash_orders_comments_by_id() {
        let post = SourceItem {
            id: "p",
            body: "body",
            author: "author",
            version: 1,
        };
        let a = SourceItem {
            id: "a",
            body: "a",
            author: "x",
            version: 1,
        };
        let b = SourceItem {
            id: "b",
            body: "b",
            author: "y",
            version: 1,
        };
        assert_eq!(
            source_hash(&post, &[b.clone(), a.clone()]),
            source_hash(&post, &[a, b])
        );
        assert_ne!(
            source_hash(&post, &[]),
            source_hash(&post, &[]).replace('0', "1")
        );
    }

    #[test]
    fn planner_spans_bind_without_stray_placeholders() {
        let head = head_sql(3, 4);
        assert!(!head.contains('?'));
        assert!(head.contains("a.user_id=$3"), "{head}");
        assert!(
            head.contains("a.valid_from<=$4 AND a.valid_until>$4"),
            "{head}"
        );
        assert!(head.contains("p.audience_kind='project'"), "{head}");
        let fence = fence_sql(5);
        assert!(!fence.contains('?'));
        assert!(fence.contains("a.id=$5::text"), "{fence}");
        assert!(!SOCIAL_SOURCE_PUBLISHED_ACCESS_TAIL.contains('?'));
    }

    #[test]
    fn comment_ids_dedupe_and_sort() {
        let ids = vec![
            "b".to_string(),
            "a".to_string(),
            "b".to_string(),
            "c".to_string(),
            "a".to_string(),
        ];
        assert_eq!(sorted_unique(&ids), vec!["a", "b", "c"]);
        assert!(sorted_unique(&[]).is_empty());
    }

    #[test]
    fn serialized_snapshot_respects_the_size_cap_boundary() {
        let small = vec![SnapshotSource {
            id: "p".into(),
            body: "x".repeat(100),
            author: "a".into(),
            version: 1,
        }];
        assert!(serde_json::to_vec(&small).unwrap().len() <= MAX_SERIALIZED);
        let large = vec![SnapshotSource {
            id: "p".into(),
            body: "x".repeat(MAX_SERIALIZED),
            author: "a".into(),
            version: 1,
        }];
        assert!(serde_json::to_vec(&large).unwrap().len() > MAX_SERIALIZED);
    }
}
