//! Social owner rows. No IAM, purchase, People or Records query is made here;
//! composition supplies the current authority result and readable mention labels.
use crate::adapters::social_upload_files::SocialUploadFilesPort;
use crate::domain::social::{
    Audience, CommentSnapshot, CommentState, FeedCursor, FollowTarget, Mention, MentionKind,
    OwnerPlan,
    PostSnapshot, PostState, Receipt, SocialActor, can_read_post, hashtags, normalize_tags,
    plan_receipt, post_not_found, require_published_post, story_conflict,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::Serialize;
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);

async fn unit(c: &mut PgConnection) -> Result<Unit, Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("SOCIAL_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_as(
        "SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text",
    )
    .fetch_one(c)
    .await?)
}

/// Acquire before the first selected IAM/People/Records snapshot.
pub async fn lock_social_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("SOCIAL_TRANSACTION_REQUIRED").into());
    }
    sqlx::query(
        "LOCK TABLE social_posts,social_comments,social_reactions,social_follows,social_topics,social_post_topics,social_comment_topics,social_mentions,staff_notifications IN SHARE ROW EXCLUSIVE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "SOCIAL_SOURCE_CHANGED",
        "The conversation changed. Refresh and retry.",
    )
    .into()
}

fn conflict() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "VERSION_CONFLICT",
        "Refresh the conversation before saving or removing this comment.",
    )
    .into()
}

fn audience(raw: Option<&str>, branch: Option<&str>) -> Result<Audience, Error> {
    match raw {
        Some("company") => Ok(Audience::Holding),
        None if branch.is_none() => Ok(Audience::Holding),
        Some("branch") | Some("department") | None => Ok(Audience::Branch),
        _ => Err(changed()),
    }
}

fn feed_audience(
    raw: Option<&str>,
    branch: Option<&str>,
    department: Option<&str>,
) -> &'static str {
    match audience(raw, branch) {
        Ok(Audience::Holding) => {
            if raw.is_none() && department.is_some() {
                "Branch"
            } else {
                "Holding"
            }
        }
        Ok(Audience::Branch) => "Branch",
        Err(_) => {
            if raw == Some("company") {
                "Holding"
            } else {
                "Branch"
            }
        }
    }
}

fn mention_rows(raw: &str) -> Result<Vec<Mention>, Error> {
    let rows: Vec<Value> = serde_json::from_str(raw).map_err(|_| changed())?;
    rows.into_iter()
        .map(|row| {
            let kind = MentionKind::parse(
                row.get("kind")
                    .and_then(Value::as_str)
                    .ok_or_else(changed)?,
            )?;
            Ok(Mention {
                kind,
                target_id: row
                    .get("targetId")
                    .and_then(Value::as_str)
                    .ok_or_else(changed)?
                    .into(),
                label: row
                    .get("label")
                    .and_then(Value::as_str)
                    .ok_or_else(changed)?
                    .into(),
            })
        })
        .collect()
}

pub async fn read_post(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
) -> Result<Option<PostSnapshot>, Error> {
    let row = sqlx::query(
        "SELECT id,author_id,author_name,company_id,branch_id,department_id,audience_kind,body,version,state,mentions_json,linked_module,linked_record_id,linked_record_label,created_at,content_json,rich_content_json FROM social_posts WHERE id=$1 AND company_id=$2",
    )
    .bind(id)
    .bind(company.as_str())
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let topics = sqlx::query_scalar::<_, String>(
        "SELECT tag FROM social_post_topics WHERE post_id=$1 ORDER BY tag",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    let linked_module: Option<String> = row.try_get(11)?;
    let linked_id: Option<String> = row.try_get(12)?;
    let linked_label: Option<String> = row.try_get(13)?;
    let linked_record = linked_module
        .zip(linked_id)
        .zip(linked_label)
        .map(|((module, id), label)| crate::domain::social::LinkedRecord { module, id, label });
    let branch_id: Option<String> = row.try_get(4)?;
    let audience = audience(
        row.try_get::<Option<String>, _>(6)?.as_deref(),
        branch_id.as_deref(),
    )?;
    Ok(Some(PostSnapshot {
        id: row.try_get(0)?,
        author_id: row.try_get(1)?,
        author_name: row.try_get(2)?,
        company_id: row.try_get(3)?,
        branch_id,
        department_id: row.try_get(5)?,
        audience,
        body: row.try_get(7)?,
        version: row.try_get(8)?,
        state: PostState::parse(&row.try_get::<String, _>(9)?)?,
        topics,
        mentions: mention_rows(&row.try_get::<String, _>(10)?)?,
        linked_record,
        content_json: row.try_get(15)?,
        rich_content_json: row.try_get(16)?,
        created_at: row.try_get(14)?,
    }))
}

pub async fn read_comment(
    c: &mut PgConnection,
    id: &str,
    post_id: &str,
) -> Result<Option<CommentSnapshot>, Error> {
    let row = sqlx::query(
        "SELECT id,post_id,author_id,state,version,body,created_at FROM social_comments WHERE id=$1 AND post_id=$2",
    )
    .bind(id)
    .bind(post_id)
    .fetch_optional(&mut *c)
    .await?;
    row.map(|row| {
        Ok(CommentSnapshot {
            id: row.try_get(0)?,
            post_id: row.try_get(1)?,
            author_id: row.try_get(2)?,
            state: CommentState::parse(&row.try_get::<String, _>(3)?)?,
            version: row.try_get(4)?,
            body: row.try_get(5)?,
            created_at: row.try_get(6)?,
        })
    })
    .transpose()
}

async fn topic(c: &mut PgConnection, tag: &str, user: &str, now: i64) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO social_topics(tag,created_by,created_at) VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
    )
    .bind(tag)
    .bind(user)
    .bind(now)
    .execute(&mut *c)
    .await?;
    Ok(())
}

async fn post_topics(
    c: &mut PgConnection,
    post_id: &str,
    tags: &[String],
    user: &str,
    now: i64,
) -> Result<(), Error> {
    for tag in tags {
        topic(c, tag, user, now).await?;
        sqlx::query(
            "INSERT INTO social_post_topics(post_id,tag) VALUES($1,$2) ON CONFLICT DO NOTHING",
        )
        .bind(post_id)
        .bind(tag)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

async fn comment_topics(
    c: &mut PgConnection,
    comment_id: &str,
    tags: &[String],
    user: &str,
    now: i64,
) -> Result<(), Error> {
    for tag in tags {
        topic(c, tag, user, now).await?;
        sqlx::query(
            "INSERT INTO social_comment_topics(comment_id,tag) VALUES($1,$2) ON CONFLICT DO NOTHING",
        )
        .bind(comment_id)
        .bind(tag)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

async fn mentions(
    c: &mut PgConnection,
    owner_type: &str,
    owner_id: &str,
    mentions: &[Mention],
    user: &str,
    actor_company: &str,
    now: i64,
) -> Result<(), Error> {
    for mention in mentions {
        sqlx::query(
            "INSERT INTO social_mentions(owner_type,owner_id,target_kind,target_id,target_label,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING",
        )
        .bind(owner_type)
        .bind(owner_id)
        .bind(mention.kind.as_str())
        .bind(&mention.target_id)
        .bind(&mention.label)
        .bind(user)
        .bind(now)
        .execute(&mut *c)
        .await?;
        if mention.kind == MentionKind::Person {
            let (record_type, record_id, version) = if owner_type == "comment" {
                ("social_comment", owner_id, 1)
            } else {
                ("post", owner_id, 1)
            };
            sqlx::query(
                "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,'You were mentioned in a conversation',$7) ON CONFLICT DO NOTHING",
            )
            .bind(format!("mention-{owner_type}-{owner_id}-{}", mention.target_id))
            .bind(actor_company)
            .bind(&mention.target_id)
            .bind(record_type)
            .bind(record_id)
            .bind(version)
            .bind(now)
            .execute(&mut *c)
            .await?;
        }
    }
    Ok(())
}

async fn clear_mentions(
    c: &mut PgConnection,
    owner_type: &str,
    owner_id: &str,
) -> Result<(), Error> {
    sqlx::query("DELETE FROM social_mentions WHERE owner_type=$1 AND owner_id=$2")
        .bind(owner_type)
        .bind(owner_id)
        .execute(&mut *c)
        .await?;
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedComment {
    pub id: String,
    pub post_id: String,
    pub author_id: String,
    pub author_name: String,
    pub body: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedRecord {
    pub module: String,
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedPost {
    pub id: String,
    pub kind: String,
    pub author_id: String,
    pub author_name: String,
    pub body: String,
    pub audience: &'static str,
    pub branch_id: Option<String>,
    pub linked_record: Option<FeedRecord>,
    pub version: i64,
    pub created_at: i64,
    pub appreciation_count: i64,
    pub comment_count: i64,
    pub appreciated: bool,
    pub followed: bool,
    pub topics: Vec<String>,
    pub comments: Vec<FeedComment>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FeedFilter {
    All,
    Following,
    Team,
    Records,
}
impl FeedFilter {
    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        match value {
            "all" => Ok(Self::All),
            "following" => Ok(Self::Following),
            "team" => Ok(Self::Team),
            "records" => Ok(Self::Records),
            _ => Err(BusinessError::invalid(
                "INVALID_FILTER",
                "Choose a valid feed filter.",
            )),
        }
    }
}

fn comment_row(row: sqlx::postgres::PgRow) -> Result<FeedComment, sqlx::Error> {
    Ok(FeedComment {
        id: row.try_get(0)?,
        post_id: row.try_get(1)?,
        author_id: row.try_get(2)?,
        author_name: row.try_get(3)?,
        body: row.try_get(4)?,
        created_at: row.try_get(5)?,
    })
}

async fn comments(c: &mut PgConnection, post_id: &str) -> Result<Vec<FeedComment>, Error> {
    sqlx::query(
        "SELECT id,post_id,author_id,author_name,body,created_at FROM social_comments WHERE post_id=$1 AND state='published' ORDER BY created_at,id LIMIT 50",
    )
    .bind(post_id)
    .fetch_all(&mut *c)
    .await?
    .into_iter()
    .map(comment_row)
    .collect::<Result<Vec<_>, sqlx::Error>>()
    .map_err(Into::into)
}

/// Bounded Company feed. The caller must have authorized the actor first; this
/// function selects only Social-owned rows and never widens a branch audience.
pub async fn read_feed(
    c: &mut PgConnection,
    actor: &SocialActor,
    filter: FeedFilter,
    cursor: Option<&FeedCursor>,
    limit: usize,
) -> Result<Vec<FeedPost>, Error> {
    Ok(read_feed_page(c, actor, filter, cursor, limit).await?.0)
}

const FEED_PAGE_SQL: &str = "SELECT p.id,p.kind,p.author_id,p.author_name,p.body,p.branch_id,p.linked_module,p.linked_record_id,p.linked_record_label,p.version,p.created_at,
           (SELECT count(*) FROM social_reactions r WHERE r.post_id=p.id AND r.kind='appreciate') appreciation_count,
           (SELECT count(*) FROM social_comments c WHERE c.post_id=p.id AND c.state='published') comment_count,
           EXISTS(SELECT 1 FROM social_reactions r WHERE r.post_id=p.id AND r.principal_id=$2 AND r.kind='appreciate') appreciated,
           EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=$2 AND f.target_type='post' AND f.target_id=p.id) followed,
           COALESCE((SELECT string_agg(tag,',' ORDER BY tag) FROM social_post_topics pt WHERE pt.post_id=p.id),'') topic_list,
           p.audience_kind,p.department_id
         FROM social_posts p
         WHERE p.company_id=$1 AND p.state='published'
           AND (p.audience_kind='company' OR ($3::text IS NOT NULL AND p.branch_id=$3) OR ($4::text IS NOT NULL AND p.department_id=$4) OR (p.branch_id IS NULL AND p.department_id IS NULL AND p.author_id=$2))
           AND (NOT $5 OR EXISTS(SELECT 1 FROM social_follows f WHERE f.principal_id=$2 AND f.target_type='post' AND f.target_id=p.id))
           AND (NOT $6 OR p.linked_record_id IS NOT NULL)
           AND ($7::bigint IS NULL OR (p.created_at,p.id)<($7,$8))
           AND ($10::text IS NULL OR p.id=$10)
         ORDER BY p.created_at DESC,p.id DESC LIMIT $9";

pub async fn read_feed_page(
    c: &mut PgConnection,
    actor: &SocialActor,
    filter: FeedFilter,
    cursor: Option<&FeedCursor>,
    limit: usize,
) -> Result<(Vec<FeedPost>, bool), Error> {
    read_feed_page_inner(c, actor, filter, cursor, limit, None).await
}

async fn read_feed_page_inner(
    c: &mut PgConnection,
    actor: &SocialActor,
    filter: FeedFilter,
    cursor: Option<&FeedCursor>,
    limit: usize,
    only_id: Option<&str>,
) -> Result<(Vec<FeedPost>, bool), Error> {
    let limit = limit.clamp(1, 100);
    let following = filter == FeedFilter::Following;
    let records = filter == FeedFilter::Records;
    let rows = sqlx::query(FEED_PAGE_SQL)
    .bind(&actor.company_id)
    .bind(&actor.user_id)
    .bind(actor.branch_id.as_deref())
    .bind(actor.department_id.as_deref())
    .bind(following)
    .bind(records)
    .bind(cursor.map(|value| value.at))
    .bind(cursor.map(|value| value.id.as_str()))
    .bind((limit + 1) as i64)
    .bind(only_id)
    .fetch_all(&mut *c)
    .await?;
    let mut posts = Vec::with_capacity(rows.len().min(limit));
    let has_more = rows.len() > limit;
    for row in rows.into_iter().take(limit) {
        let id: String = row.try_get(0)?;
        let linked_module: Option<String> = row.try_get(6)?;
        let linked_id: Option<String> = row.try_get(7)?;
        let linked_label: Option<String> = row.try_get(8)?;
        let topic_list: String = row.try_get(15)?;
        let branch_id: Option<String> = row.try_get(5)?;
        let audience = feed_audience(
            row.try_get::<Option<String>, _>(16)?.as_deref(),
            branch_id.as_deref(),
            row.try_get::<Option<String>, _>(17)?.as_deref(),
        );
        let comments = comments(c, &id).await?;
        posts.push(FeedPost {
            id: id.clone(),
            kind: row.try_get(1)?,
            author_id: row.try_get(2)?,
            author_name: row.try_get(3)?,
            body: row.try_get(4)?,
            audience,
            branch_id,
            linked_record: linked_module
                .zip(linked_id)
                .zip(linked_label)
                .map(|((module, id), label)| FeedRecord { module, id, label }),
            version: row.try_get(9)?,
            created_at: row.try_get(10)?,
            appreciation_count: row.try_get(11)?,
            comment_count: row.try_get(12)?,
            appreciated: row.try_get(13)?,
            followed: row.try_get(14)?,
            topics: topic_list
                .split(',')
                .filter(|tag| !tag.is_empty())
                .map(str::to_owned)
                .collect(),
            comments,
        });
    }
    Ok((posts, has_more))
}

pub async fn read_thread(
    c: &mut PgConnection,
    actor: &SocialActor,
    post_id: &str,
) -> Result<Vec<FeedPost>, Error> {
    Ok(
        read_feed_page_inner(c, actor, FeedFilter::All, None, 1, Some(post_id))
            .await?
            .0,
    )
}

pub async fn read_comments(
    c: &mut PgConnection,
    post_id: &str,
    limit: usize,
) -> Result<Vec<FeedComment>, Error> {
    let limit = limit.clamp(1, 100);
    sqlx::query(
        "SELECT id,post_id,author_id,author_name,body,created_at FROM social_comments WHERE post_id=$1 AND state='published' ORDER BY created_at,id LIMIT $2",
    )
    .bind(post_id)
    .bind(limit as i64)
    .fetch_all(&mut *c)
    .await?
    .into_iter()
    .map(comment_row)
    .collect::<Result<Vec<_>, sqlx::Error>>()
    .map_err(Into::into)
}

/// One retained revision row as the original reader returned it. Field names
/// stay snake_case because the existing client contract consumes them.
#[derive(Clone, Debug, Serialize)]
pub struct RevisionRow {
    pub prior_version: i64,
    pub action: String,
    pub body: String,
    pub created_at: i64,
}

/// One paged comment row including the parsed mention and rich-content
/// projections the existing comment client renders.
#[derive(Clone, Debug, Serialize)]
pub struct CommentPageRow {
    pub id: String,
    pub post_id: String,
    pub body: String,
    pub author_id: String,
    pub author_name: String,
    pub created_at: i64,
    pub mentions_json: String,
    pub rich_content_json: Option<String>,
    pub author_kind: String,
    pub parent_comment_id: Option<String>,
    pub parent_author_name: Option<String>,
    pub mentions: Value,
    pub rich_content: Option<Value>,
}

struct CommentRowInput {
    id: String,
    post_id: String,
    body: String,
    author_id: String,
    author_name: String,
    created_at: i64,
    mentions_json: String,
    rich_content_json: Option<String>,
    author_kind: Option<String>,
    parent_comment_id: Option<String>,
    parent_author_name: Option<String>,
}

impl CommentPageRow {
    fn new(input: CommentRowInput) -> Result<Self, Error> {
        let CommentRowInput {
            id,
            post_id,
            body,
            author_id,
            author_name,
            created_at,
            mentions_json,
            rich_content_json,
            author_kind,
            parent_comment_id,
            parent_author_name,
        } = input;
        let mentions: Value = serde_json::from_str(&mentions_json).map_err(|_| changed())?;
        let rich_content = match rich_content_json.as_deref() {
            Some(raw) => Some(serde_json::from_str(raw).map_err(|_| changed())?),
            None => None,
        };
        Ok(Self {
            id,
            post_id,
            body,
            author_id,
            author_name,
            created_at,
            mentions_json,
            rich_content_json,
            author_kind: author_kind.unwrap_or_else(|| "person".into()),
            parent_comment_id,
            parent_author_name,
            mentions,
            rich_content,
        })
    }
}

pub(super) fn comment_page_row(row: sqlx::postgres::PgRow) -> Result<CommentPageRow, Error> {
    CommentPageRow::new(CommentRowInput {
        id: row.try_get(0)?,
        post_id: row.try_get(1)?,
        body: row.try_get(2)?,
        author_id: row.try_get(3)?,
        author_name: row.try_get(4)?,
        created_at: row.try_get(5)?,
        mentions_json: row.try_get(6)?,
        rich_content_json: row.try_get(7)?,
        author_kind: row.try_get(8)?,
        parent_comment_id: row.try_get(9)?,
        parent_author_name: row.try_get(10)?,
    })
}

/// The retained revision history of one team post. The original reader only
/// exposed it to the author, so this function enforces the same author and
/// current-readability guard instead of trusting the caller.
pub async fn read_revisions(
    c: &mut PgConnection,
    actor: &SocialActor,
    post_id: &str,
) -> Result<Vec<RevisionRow>, Error> {
    let post = read_post(c, &CompanyId::new(actor.company_id.clone())?, post_id)
        .await?
        .ok_or_else(|| Error::from(post_not_found()))?;
    if !can_read_post(actor, &post) || post.author_id != actor.user_id {
        return Err(post_not_found().into());
    }
    sqlx::query(
        "SELECT prior_version,action,body,created_at FROM social_post_revisions \
         WHERE post_id=$1 ORDER BY prior_version DESC",
    )
    .bind(post_id)
    .fetch_all(&mut *c)
    .await?
    .into_iter()
    .map(|row| {
        Ok(RevisionRow {
            prior_version: row.try_get(0)?,
            action: row.try_get(1)?,
            body: row.try_get(2)?,
            created_at: row.try_get(3)?,
        })
    })
    .collect::<Result<Vec<_>, sqlx::Error>>()
    .map_err(Into::into)
}

/// One published story row as the retained `listStories` reader returned it:
/// camelCase fields, `Branch` audience only when a branch scopes the story.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoryRow {
    pub id: String,
    pub author_id: String,
    pub author_name: String,
    pub title: String,
    pub body: String,
    pub theme: String,
    pub audience: &'static str,
    pub version: i64,
    pub created_at: i64,
}

/// Retained `listStories` audience projection: `Branch` only when the
/// story row carries a non-empty branch id, otherwise `Holding`.
fn story_audience(branch_id: Option<&str>) -> &'static str {
    match branch_id {
        Some(id) if !id.is_empty() => "Branch",
        _ => "Holding",
    }
}

/// Published stories visible to the actor, newest first (the retained
/// `social_stories` owner read, LIMIT 20). The scope predicate mirrors the
/// retained `socialPostScope` split: department actors see their department
/// stories plus unscoped stories in their branch; other actors see stories
/// with no branch or their own branch. The caller must have authorized the
/// actor first.
pub async fn read_stories(
    c: &mut PgConnection,
    actor: &SocialActor,
) -> Result<Vec<StoryRow>, Error> {
    let rows = if actor.department_id.is_some() {
        sqlx::query(
            "SELECT id,author_id,author_name,title,body,theme,branch_id,version,created_at \
             FROM social_stories \
             WHERE company_id=$1 AND state='published' \
               AND (department_id=$2 OR (department_id IS NULL AND (branch_id IS NULL OR branch_id=$3))) \
             ORDER BY created_at DESC LIMIT 20",
        )
        .bind(&actor.company_id)
        .bind(actor.department_id.as_deref())
        .bind(actor.branch_id.as_deref())
        .fetch_all(&mut *c)
        .await?
    } else {
        sqlx::query(
            "SELECT id,author_id,author_name,title,body,theme,branch_id,version,created_at \
             FROM social_stories \
             WHERE company_id=$1 AND state='published' \
               AND (branch_id IS NULL OR $2::text IS NULL OR branch_id=$2) \
             ORDER BY created_at DESC LIMIT 20",
        )
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .fetch_all(&mut *c)
        .await?
    };
    rows.into_iter()
        .map(|row| {
            Ok(StoryRow {
                id: row.try_get(0)?,
                author_id: row.try_get(1)?,
                author_name: row.try_get(2)?,
                title: row.try_get(3)?,
                body: row.try_get(4)?,
                theme: row.try_get(5)?,
                audience: story_audience(row.try_get::<Option<String>, _>(6)?.as_deref()),
                version: row.try_get(7)?,
                created_at: row.try_get(8)?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(Into::into)
}

/// One bounded comment page plus the ancestors needed to render replies. The
/// cursor is the oldest returned `(created_at,id)` pair; callers treat it as
/// opaque. The caller must hold the same retained transaction that authorized
/// the post.
pub async fn read_comment_page(
    c: &mut PgConnection,
    actor: &SocialActor,
    post_id: &str,
    cursor: Option<&FeedCursor>,
    limit: usize,
    history_limit: usize,
) -> Result<(Vec<CommentPageRow>, Option<FeedCursor>), Error> {
    let post = read_post(c, &CompanyId::new(actor.company_id.clone())?, post_id)
        .await?
        .ok_or_else(|| Error::from(post_not_found()))?;
    require_published_post(actor, &post).map_err(Error::from)?;
    let limit = limit.clamp(1, 100);
    let history_limit = history_limit.clamp(1, 100);
    let rows = sqlx::query(
        "WITH ranked AS (
           SELECT c.id,c.post_id,c.body,c.author_id,c.author_name,c.created_at,c.mentions_json,
             c.rich_content_json,c.author_kind,c.parent_comment_id,
             row_number() OVER(PARTITION BY c.post_id ORDER BY c.created_at DESC,c.id DESC) ordinal
           FROM social_comments c WHERE c.post_id=$1 AND c.state='published'
         ), selected AS (
           SELECT * FROM ranked WHERE ordinal<=$2
             AND ($3::bigint IS NULL OR (created_at,id)<($3,$4))
         )
         SELECT s.id,s.post_id,s.body,s.author_id,s.author_name,s.created_at,s.mentions_json,
           s.rich_content_json,s.author_kind,s.parent_comment_id,
           parent.author_name AS parent_author_name
         FROM selected s
         LEFT JOIN social_comments parent ON parent.id=s.parent_comment_id AND parent.post_id=s.post_id
         ORDER BY s.created_at DESC,s.id DESC LIMIT $5",
    )
    .bind(post_id)
    .bind(history_limit as i64)
    .bind(cursor.map(|value| value.at))
    .bind(cursor.map(|value| value.id.as_str()))
    .bind((limit + 1) as i64)
    .fetch_all(&mut *c)
    .await?;
    let has_more = rows.len() > limit;
    let mut page = Vec::with_capacity(rows.len().min(limit));
    for row in rows.into_iter().take(limit) {
        page.push(comment_page_row(row)?);
    }
    let next = if has_more {
        page.last().map(|row| FeedCursor {
            at: row.created_at,
            id: row.id.clone(),
        })
    } else {
        None
    };
    let seeds: Vec<String> = page
        .iter()
        .filter(|row| row.parent_comment_id.is_some())
        .map(|row| row.id.clone())
        .collect();
    if !seeds.is_empty() {
        let ancestors = sqlx::query(
            "WITH RECURSIVE ancestors AS (
               SELECT parent.* FROM social_comments child JOIN social_comments parent
                 ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id
               WHERE child.post_id=$1 AND child.id=ANY($2) AND child.state='published'
               UNION
               SELECT parent.* FROM ancestors child JOIN social_comments parent
                 ON parent.id=child.parent_comment_id AND parent.post_id=child.post_id
               WHERE parent.state='published'
             )
             SELECT a.id,a.post_id,a.body,a.author_id,a.author_name,a.created_at,a.mentions_json,
               a.rich_content_json,a.author_kind,a.parent_comment_id,
               parent.author_name AS parent_author_name
             FROM ancestors a
             LEFT JOIN social_comments parent ON parent.id=a.parent_comment_id AND parent.post_id=a.post_id
             WHERE a.state='published'",
        )
        .bind(post_id)
        .bind(&seeds)
        .fetch_all(&mut *c)
        .await?;
        for row in ancestors {
            page.push(comment_page_row(row)?);
        }
    }
    Ok((page, next))
}

async fn require_post_readable(
    c: &mut PgConnection,
    actor: &SocialActor,
    post_id: &str,
) -> Result<(), Error> {
    let post = read_post(c, &CompanyId::new(actor.company_id.clone())?, post_id)
        .await?
        .ok_or_else(|| Error::from(post_not_found()))?;
    require_published_post(actor, &post).map_err(Error::from)
}

/// Stage only Social-owned rows in the caller's retained transaction. The
/// Files owner port performs the canceled-draft attachment revocation and
/// upload-intent expiry; this module never writes Files tables.
pub async fn apply_plan(
    c: &mut PgConnection,
    actor: &SocialActor,
    key: &CommandKey,
    plan: &OwnerPlan,
    now: i64,
    uploads: &mut dyn SocialUploadFilesPort,
) -> Result<Receipt, Error> {
    unit(c).await?;
    let expected = plan_receipt(key, plan)?;
    let result: Result<Receipt, Error> = match plan {
        OwnerPlan::CreatePost {
            id,
            author_name,
            company_id,
            branch_id,
            department_id,
            audience,
            body,
            tags,
            mentions: mention_rows,
            linked_record,
        } => {
            sqlx::query(
                "INSERT INTO social_posts(id,kind,author_id,author_name,company_id,branch_id,department_id,body,linked_module,linked_record_id,linked_record_label,state,version,last_command_id,created_at,updated_at,audience_kind,purpose,mentions_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,'published',1,$12,$13,$13,$14,'update',$15)",
            )
            .bind(id)
            .bind(if linked_record.is_some() { "record" } else { "team" })
            .bind(&actor.user_id)
            .bind(author_name)
            .bind(company_id)
            .bind(branch_id)
            .bind(department_id)
            .bind(body)
            .bind(linked_record.as_ref().map(|record| record.module.as_str()))
            .bind(linked_record.as_ref().map(|record| record.id.as_str()))
            .bind(linked_record.as_ref().map(|record| record.label.as_str()))
            .bind(key.as_str())
            .bind(now)
            .bind(audience.stored())
            .bind(serde_json::to_string(mention_rows).map_err(|_| changed())?)
            .execute(&mut *c)
            .await?;
            post_topics(c, id, tags, &actor.user_id, now).await?;
            mentions(
                c,
                "post",
                id,
                mention_rows,
                &actor.user_id,
                &actor.company_id,
                now,
            )
            .await?;
            Ok(expected.clone())
        }
        OwnerPlan::CreateStory {
            id,
            author_name,
            company_id,
            branch_id,
            department_id,
            title,
            body,
            theme,
        } => {
            sqlx::query(
                "INSERT INTO social_stories(id,author_id,author_name,company_id,branch_id,department_id,title,body,theme,state,version,last_command_id,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,'published',1,$10,$11,$11)",
            )
            .bind(id)
            .bind(&actor.user_id)
            .bind(author_name)
            .bind(company_id)
            .bind(branch_id)
            .bind(department_id)
            .bind(title)
            .bind(body)
            .bind(theme)
            .bind(key.as_str())
            .bind(now)
            .execute(&mut *c)
            .await?;
            Ok(expected.clone())
        }
        OwnerPlan::ArchiveStory {
            id,
            expected_version,
        } => {
            let changed = sqlx::query(
                "UPDATE social_stories SET state='archived',version=version+1,last_command_id=$1,updated_at=$2 WHERE id=$3 AND author_id=$4 AND version=$5 AND state='published' AND company_id=$6 AND ($7::text IS NULL OR branch_id=$7) AND ($8::text IS NULL OR department_id=$8)",
            )
            .bind(key.as_str())
            .bind(now)
            .bind(id)
            .bind(&actor.user_id)
            .bind(expected_version)
            .bind(&actor.company_id)
            .bind(&actor.branch_id)
            .bind(&actor.department_id)
            .execute(&mut *c)
            .await?
            .rows_affected();
            if changed != 1 {
                return Err(story_conflict().into());
            }
            Ok(expected.clone())
        }
        OwnerPlan::CreateComment {
            id,
            post_id,
            company_id: _,
            author_name,
            body,
            tags,
            mentions: mention_rows,
            parent_comment_id,
            comment_upload_id,
        } => {
            require_post_readable(c, actor, post_id).await?;
            sqlx::query(
                "INSERT INTO social_comments(id,post_id,author_id,author_name,body,state,last_command_id,created_at,updated_at,version,mentions_json,parent_comment_id,comment_upload_draft_id) VALUES($1,$2,$3,$4,$5,'published',$6,$7,$7,1,$8,$9,$10)",
            )
            .bind(id)
            .bind(post_id)
            .bind(&actor.user_id)
            .bind(author_name)
            .bind(body)
            .bind(key.as_str())
            .bind(now)
            .bind(serde_json::to_string(mention_rows).map_err(|_| changed())?)
            .bind(parent_comment_id)
            .bind(comment_upload_id)
            .execute(&mut *c)
            .await?;
            if let Some(parent_id) = parent_comment_id {
                let parent_author = sqlx::query_scalar::<_, String>(
                    "SELECT author_id FROM social_comments WHERE id=$1 AND post_id=$2 AND state='published'",
                )
                .bind(parent_id)
                .bind(post_id)
                .fetch_optional(&mut *c)
                .await?;
                if let Some(parent) = parent_author.filter(|author| author != &actor.user_id) {
                    // The comment insert trigger already advanced the post
                    // version, so the notice carries the same retained version
                    // the original reply effect used.
                    sqlx::query(
                        "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) \
                         SELECT $1,p.company_id,$2,'post',p.id,p.version,'Someone replied to your comment',$3 \
                         FROM social_posts p WHERE p.id=$4 ON CONFLICT DO NOTHING",
                    )
                    .bind(format!("reply-{id}"))
                    .bind(parent)
                    .bind(now)
                    .bind(post_id)
                    .execute(&mut *c)
                    .await?;
                }
            }
            if let Some(upload_id) = comment_upload_id {
                let bound = sqlx::query(
                    "UPDATE social_post_drafts SET published_comment_id=$1,version=version+1,updated_at=$2 WHERE id=$3 AND published_comment_id IS NULL",
                )
                .bind(id)
                .bind(now)
                .bind(upload_id)
                .execute(&mut *c)
                .await?;
                if bound.rows_affected() != 1 {
                    return Err(changed());
                }
            }
            comment_topics(c, id, tags, &actor.user_id, now).await?;
            mentions(
                c,
                "comment",
                id,
                mention_rows,
                &actor.user_id,
                &actor.company_id,
                now,
            )
            .await?;
            Ok(expected.clone())
        }
        OwnerPlan::UpdateComment {
            id,
            post_id,
            expected_version,
            body,
            tags,
            mentions: mention_rows,
        } => {
            require_post_readable(c, actor, post_id).await?;
            let changed_rows = sqlx::query(
                "UPDATE social_comments SET body=$1,mentions_json=$2,version=version+1,updated_at=$3,last_command_id=$4 WHERE id=$5 AND post_id=$6 AND author_id=$7 AND state='published' AND version=$8 AND rich_content_json IS NULL",
            )
            .bind(body)
            .bind(serde_json::to_string(mention_rows).map_err(|_| changed())?)
            .bind(now)
            .bind(key.as_str())
            .bind(id)
            .bind(post_id)
            .bind(&actor.user_id)
            .bind(expected_version)
            .execute(&mut *c)
            .await?
            .rows_affected();
            if changed_rows != 1 {
                return Err(conflict());
            }
            clear_mentions(c, "comment", id).await?;
            sqlx::query("DELETE FROM social_comment_topics WHERE comment_id=$1")
                .bind(id)
                .execute(&mut *c)
                .await?;
            comment_topics(c, id, tags, &actor.user_id, now).await?;
            mentions(
                c,
                "comment",
                id,
                mention_rows,
                &actor.user_id,
                &actor.company_id,
                now,
            )
            .await?;
            Ok(expected.clone())
        }
        OwnerPlan::TombstoneComment {
            id,
            post_id,
            expected_version,
        } => {
            require_post_readable(c, actor, post_id).await?;
            let changed_rows = sqlx::query(
                "UPDATE social_comments SET state='tombstoned',version=version+1,updated_at=$1,last_command_id=$2 WHERE id=$3 AND post_id=$4 AND state='published' AND version=$5",
            )
            .bind(now)
            .bind(key.as_str())
            .bind(id)
            .bind(post_id)
            .bind(expected_version)
            .execute(&mut *c)
            .await?
            .rows_affected();
            if changed_rows != 1 {
                return Err(conflict());
            }
            Ok(expected.clone())
        }
        OwnerPlan::SetReaction {
            post_id,
            version: _,
            active,
        } => {
            require_post_readable(c, actor, post_id).await?;
            if *active {
                sqlx::query(
                    "INSERT INTO social_reactions(post_id,principal_id,kind,created_at) VALUES($1,$2,'appreciate',$3) ON CONFLICT DO NOTHING",
                )
                .bind(post_id)
                .bind(&actor.user_id)
                .bind(now)
                .execute(&mut *c)
                .await?;
            } else {
                sqlx::query(
                    "DELETE FROM social_reactions WHERE post_id=$1 AND principal_id=$2 AND kind='appreciate'",
                )
                .bind(post_id)
                .bind(&actor.user_id)
                .execute(&mut *c)
                .await?;
            }
            Ok(expected.clone())
        }
        OwnerPlan::SetFollow {
            target,
            target_id,
            version: _,
            active,
        } => {
            if *target == FollowTarget::Post {
                require_post_readable(c, actor, target_id).await?;
            }
            if *active {
                sqlx::query(
                    "INSERT INTO social_follows(principal_id,target_type,target_id,created_at) VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
                )
                .bind(&actor.user_id)
                .bind(target.as_str())
                .bind(target_id)
                .bind(now)
                .execute(&mut *c)
                .await?;
            } else {
                sqlx::query(
                    "DELETE FROM social_follows WHERE principal_id=$1 AND target_type=$2 AND target_id=$3",
                )
                .bind(&actor.user_id)
                .bind(target.as_str())
                .bind(target_id)
                .execute(&mut *c)
                .await?;
            }
            Ok(expected.clone())
        }
        OwnerPlan::ReportPost {
            id,
            post_id,
            reporter_id,
            reason,
        } => {
            require_post_readable(c, actor, post_id).await?;
            sqlx::query(
                "INSERT INTO social_reports(id,post_id,reporter_id,reason,created_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(post_id,reporter_id) DO UPDATE SET reason=excluded.reason",
            )
            .bind(id)
            .bind(post_id)
            .bind(reporter_id)
            .bind(reason)
            .bind(now)
            .execute(&mut *c)
            .await?;
            Ok(expected.clone())
        }
        OwnerPlan::SaveDraft {
            id,
            author_id,
            company_id,
            branch_id,
            department_id,
            body,
            version,
            audience_kind,
            audience_id,
            participants_json,
            sources_json,
            purpose,
            mentions_json,
            content_json,
            rich_content_json,
        } => {
            let updated = sqlx::query(
                "INSERT INTO social_post_drafts(id,author_id,company_id,branch_id,body,version,created_at,updated_at,department_id,audience_kind,audience_id,participants_json,sources_json,purpose,mentions_json,content_json,rich_content_json) VALUES($1,$2,$3,$4,$5,$6,$7,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16) ON CONFLICT(id) DO UPDATE SET body=excluded.body,version=excluded.version,updated_at=excluded.updated_at,branch_id=excluded.branch_id,department_id=excluded.department_id,audience_kind=excluded.audience_kind,audience_id=excluded.audience_id,participants_json=excluded.participants_json,sources_json=excluded.sources_json,purpose=excluded.purpose,mentions_json=excluded.mentions_json,content_json=excluded.content_json,rich_content_json=excluded.rich_content_json WHERE social_post_drafts.version=$17",
            )
            .bind(id)
            .bind(author_id)
            .bind(company_id)
            .bind(branch_id)
            .bind(body)
            .bind(version)
            .bind(now)
            .bind(department_id)
            .bind(audience_kind)
            .bind(audience_id)
            .bind(participants_json)
            .bind(sources_json)
            .bind(purpose)
            .bind(mentions_json)
            .bind(content_json)
            .bind(rich_content_json)
            .bind(version - 1)
            .execute(&mut *c)
            .await?;
            if updated.rows_affected() != 1 {
                return Err(changed());
            }
            Ok(expected.clone())
        }
        OwnerPlan::EditPost {
            id,
            expected_version,
            body,
            content_json,
            rich_content_json,
            mentions_json,
            mentions: mention_rows,
            edit_upload_id,
        } => {
            require_post_readable(c, actor, id).await?;
            let prior = sqlx::query(
                "SELECT body,content_json,rich_content_json,mentions_json FROM social_posts WHERE id=$1 AND company_id=$2",
            )
            .bind(id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or_else(changed)?;
            sqlx::query(
                "INSERT INTO social_post_revisions(id,post_id,prior_version,action,body,content_json,rich_content_json,mentions_json,actor_id,created_at) VALUES($1,$2,$3,'edit',$4,$5,$6,$7,$8,$9)",
            )
            .bind(format!("revision-{}", key.as_str()))
            .bind(id)
            .bind(expected_version)
            .bind(prior.try_get::<String, _>(0)?)
            .bind(prior.try_get::<Option<String>, _>(1)?)
            .bind(prior.try_get::<Option<String>, _>(2)?)
            .bind(prior.try_get::<String, _>(3)?)
            .bind(&actor.user_id)
            .bind(now)
            .execute(&mut *c)
            .await?;
            sqlx::query("DELETE FROM social_mentions WHERE owner_type='post' AND owner_id=$1")
                .bind(id)
                .execute(&mut *c)
                .await?;
            sqlx::query("DELETE FROM social_post_topics WHERE post_id=$1")
                .bind(id)
                .execute(&mut *c)
                .await?;
            let updated = sqlx::query(
                "UPDATE social_posts SET body=$1,content_json=$2,rich_content_json=$3,mentions_json=$4,edited_at=$5,version=version+1,updated_at=$6 WHERE id=$7 AND author_id=$8 AND version=$9",
            )
            .bind(body)
            .bind(content_json)
            .bind(rich_content_json)
            .bind(mentions_json)
            .bind(now)
            .bind(now)
            .bind(id)
            .bind(&actor.user_id)
            .bind(expected_version)
            .execute(&mut *c)
            .await?;
            if updated.rows_affected() != 1 {
                return Err(changed());
            }
            let tags = normalize_tags(&hashtags(body))?;
            post_topics(c, id, &tags, &actor.user_id, now).await?;
            mentions(
                c,
                "post",
                id,
                mention_rows,
                &actor.user_id,
                &actor.company_id,
                now,
            )
            .await?;
            if let Some(upload_id) = edit_upload_id {
                let bound = sqlx::query(
                    "UPDATE social_post_drafts SET edit_saved_version=$1,version=version+1,updated_at=$2 WHERE id=$3 AND edit_saved_version IS NULL AND cancelled_at IS NULL",
                )
                .bind(expected_version + 1)
                .bind(now)
                .bind(upload_id)
                .execute(&mut *c)
                .await?;
                if bound.rows_affected() != 1 {
                    return Err(changed());
                }
            }
            Ok(expected.clone())
        }
        OwnerPlan::RetractPost {
            id,
            expected_version,
        } => {
            require_post_readable(c, actor, id).await?;
            let prior = sqlx::query(
                "SELECT body,content_json,rich_content_json,mentions_json FROM social_posts WHERE id=$1 AND company_id=$2",
            )
            .bind(id)
            .bind(&actor.company_id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or_else(changed)?;
            sqlx::query(
                "INSERT INTO social_post_revisions(id,post_id,prior_version,action,body,content_json,rich_content_json,mentions_json,actor_id,created_at) VALUES($1,$2,$3,'retract',$4,$5,$6,$7,$8,$9)",
            )
            .bind(format!("revision-{}", key.as_str()))
            .bind(id)
            .bind(expected_version)
            .bind(prior.try_get::<String, _>(0)?)
            .bind(prior.try_get::<Option<String>, _>(1)?)
            .bind(prior.try_get::<Option<String>, _>(2)?)
            .bind(prior.try_get::<String, _>(3)?)
            .bind(&actor.user_id)
            .bind(now)
            .execute(&mut *c)
            .await?;
            let updated = sqlx::query(
                "UPDATE social_posts SET state='archived',retracted_at=$1,version=version+1,updated_at=$2 WHERE id=$3 AND author_id=$4 AND version=$5",
            )
            .bind(now)
            .bind(now)
            .bind(id)
            .bind(&actor.user_id)
            .bind(expected_version)
            .execute(&mut *c)
            .await?;
            if updated.rows_affected() != 1 {
                return Err(changed());
            }
            Ok(expected.clone())
        }
        OwnerPlan::PublishHandoverPost {
            post_id,
            author_id,
            author_name,
            company_id,
            branch_id,
            department_id,
            body,
            participants,
            sources,
        } => {
            sqlx::query(
                "INSERT INTO social_posts(id,kind,author_id,author_name,company_id,branch_id,department_id,body,state,version,last_command_id,created_at,updated_at,audience_kind,audience_id,purpose,mentions_json,content_json,rich_content_json) VALUES($1,'team',$2,$3,$4,$5,$6,$7,'published',1,$8,$9,$9,'participants',NULL,'handover','[]',NULL,NULL)",
            )
            .bind(post_id)
            .bind(author_id)
            .bind(author_name)
            .bind(company_id)
            .bind(branch_id)
            .bind(department_id)
            .bind(body)
            .bind(key.as_str())
            .bind(now)
            .execute(&mut *c)
            .await?;
            let mut members = participants.clone();
            members.push(author_id.clone());
            members.sort();
            members.dedup();
            for user_id in members {
                sqlx::query(
                    "INSERT INTO social_post_participants(post_id,user_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
                )
                .bind(post_id)
                .bind(user_id)
                .execute(&mut *c)
                .await?;
            }
            for (ordinal, source) in sources.iter().enumerate() {
                sqlx::query(
                    "INSERT INTO social_post_sources(post_id,ordinal,source_kind,source_id) VALUES($1,$2,$3,$4)",
                )
                .bind(post_id)
                .bind(ordinal as i64)
                .bind(&source.kind)
                .bind(&source.id)
                .execute(&mut *c)
                .await?;
            }
            sqlx::query(
                "INSERT INTO social_follows(principal_id,target_type,target_id,created_at) VALUES($1,'post',$2,$3) ON CONFLICT DO NOTHING",
            )
            .bind(author_id)
            .bind(post_id)
            .bind(now)
            .execute(&mut *c)
            .await?;
            let bindings: Vec<serde_json::Value> = sources
                .iter()
                .map(|source| serde_json::json!({"kind": source.kind, "id": source.id}))
                .collect();
            let operation_result = serde_json::json!({
                "id": post_id,
                "version": 1,
                "sourceBindings": bindings,
            });
            sqlx::query(
                "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
            )
            .bind(format!("{}-operations", key.as_str()))
            .bind("work.handover.publish")
            .bind(author_id)
            .bind(format!("handover-operations:{}", key.as_str()))
            .bind(post_id)
            .bind(operation_result.to_string())
            .bind(now)
            .bind(serde_json::json!({"companyId": company_id}).to_string())
            .execute(&mut *c)
            .await?;
            Ok(expected.clone())
        }
        OwnerPlan::ModeratePost { id, version } => {
            require_post_readable(c, actor, id).await?;
            let updated = sqlx::query(
                "UPDATE social_posts SET state='moderated',version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4",
            )
            .bind(now)
            .bind(id)
            .bind(&actor.company_id)
            .bind(version - 1)
            .execute(&mut *c)
            .await?;
            if updated.rows_affected() != 1 {
                return Err(changed());
            }
            Ok(expected.clone())
        }
        OwnerPlan::UploadDraftCreate {
            id,
            author_id,
            company_id,
            branch_id,
            comment_parent_post_id,
            edit_post_id,
            edit_post_version,
        } => {
            if let Some(post_id) = comment_parent_post_id {
                require_post_readable(c, actor, post_id).await?;
            }
            if let Some(post_id) = edit_post_id {
                require_post_readable(c, actor, post_id).await?;
            }
            sqlx::query(
                "INSERT INTO social_post_drafts(id,author_id,company_id,branch_id,body,created_at,updated_at,comment_parent_post_id,edit_post_id,edit_post_version) VALUES($1,$2,$3,$4,'',$5,$5,$6,$7,$8)",
            )
            .bind(id)
            .bind(author_id)
            .bind(company_id)
            .bind(branch_id)
            .bind(now)
            .bind(comment_parent_post_id)
            .bind(edit_post_id)
            .bind(edit_post_version)
            .execute(&mut *c)
            .await?;
            Ok(expected.clone())
        }
        OwnerPlan::UploadDraftCancel { id, version } => {
            let updated = sqlx::query(
                "UPDATE social_post_drafts SET cancelled_at=$1,version=version+1,updated_at=$2 WHERE id=$3 AND version=$4",
            )
            .bind(now)
            .bind(now)
            .bind(id)
            .bind(version - 1)
            .execute(&mut *c)
            .await?;
            if updated.rows_affected() != 1 {
                return Err(changed());
            }
            uploads.revoke_draft_uploads(&mut *c, id, now).await?;
            Ok(expected.clone())
        }
        OwnerPlan::PublishDraftPost {
            draft_id,
            draft_version,
            post_id,
            author_id,
            author_name,
            company_id,
            branch_id,
            department_id,
            body,
            audience_kind,
            audience_id,
            participants,
            sources,
            mentions: mention_rows,
            content_json,
            rich_content_json,
            purpose,
        } => {
            sqlx::query(
                "INSERT INTO social_posts(id,kind,author_id,author_name,company_id,branch_id,department_id,body,state,version,last_command_id,created_at,updated_at,audience_kind,audience_id,purpose,mentions_json,content_json,rich_content_json) VALUES($1,'team',$2,$3,$4,$5,$6,$7,'published',1,$8,$9,$9,$10,$11,$12,$13,$14,$15)",
            )
            .bind(post_id)
            .bind(author_id)
            .bind(author_name)
            .bind(company_id)
            .bind(branch_id)
            .bind(department_id)
            .bind(body)
            .bind(key.as_str())
            .bind(now)
            .bind(audience_kind)
            .bind(audience_id)
            .bind(purpose)
            .bind(serde_json::to_string(mention_rows).map_err(|_| changed())?)
            .bind(content_json)
            .bind(rich_content_json)
            .execute(&mut *c)
            .await?;
            let tags = normalize_tags(&hashtags(body))?;
            post_topics(c, post_id, &tags, author_id, now).await?;
            mentions(c, "post", post_id, mention_rows, author_id, company_id, now).await?;
            if audience_kind == "participants" {
                let mut members = participants.clone();
                members.push(author_id.clone());
                members.sort();
                members.dedup();
                for user_id in members {
                    sqlx::query(
                        "INSERT INTO social_post_participants(post_id,user_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
                    )
                    .bind(post_id)
                    .bind(user_id)
                    .execute(&mut *c)
                    .await?;
                }
            }
            for (ordinal, source) in sources.iter().enumerate() {
                sqlx::query(
                    "INSERT INTO social_post_sources(post_id,ordinal,source_kind,source_id) VALUES($1,$2,$3,$4)",
                )
                .bind(post_id)
                .bind(ordinal as i64)
                .bind(&source.kind)
                .bind(&source.id)
                .execute(&mut *c)
                .await?;
            }
            sqlx::query(
                "INSERT INTO social_follows(principal_id,target_type,target_id,created_at) VALUES($1,'post',$2,$3) ON CONFLICT DO NOTHING",
            )
            .bind(author_id)
            .bind(post_id)
            .bind(now)
            .execute(&mut *c)
            .await?;
            let bound = sqlx::query(
                "UPDATE social_post_drafts SET published_post_id=$1,version=version+1,updated_at=$2 WHERE id=$3 AND version=$4 AND published_post_id IS NULL",
            )
            .bind(post_id)
            .bind(now)
            .bind(draft_id)
            .bind(draft_version)
            .execute(&mut *c)
            .await?;
            if bound.rows_affected() != 1 {
                return Err(changed());
            }
            Ok(expected.clone())
        }
    };
    let receipt = result?;
    if receipt != expected {
        return Err(changed());
    }
    Ok(receipt)
}

pub struct CurrentSocialEffects {
    unit: Unit,
    images: Vec<(String, String)>,
}
impl CurrentSocialEffects {
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit {
            return Err(changed());
        }
        for (key, expected) in &self.images {
            if image(c, key).await?.as_deref() != Some(expected.as_str()) {
                return Err(changed());
            }
        }
        Ok(())
    }
}

async fn image(c: &mut PgConnection, key: &str) -> Result<Option<String>, Error> {
    let (table, id) = key.split_once(':').ok_or_else(changed)?;
    let sql = match table {
        "post" => "SELECT to_jsonb(p)::text FROM social_posts p WHERE p.id=$1",
        "comment" => "SELECT to_jsonb(p)::text FROM social_comments p WHERE p.id=$1",
        "notice" => "SELECT to_jsonb(p)::text FROM staff_notifications p WHERE p.id=$1",
        "draft" => "SELECT to_jsonb(p)::text FROM social_post_drafts p WHERE p.id=$1",
        "story" => "SELECT to_jsonb(p)::text FROM social_stories p WHERE p.id=$1",
        "report" => {
            let (post_id, reporter_id) = id.split_once(':').ok_or_else(changed)?;
            return Ok(sqlx::query_scalar(
                "SELECT to_jsonb(p)::text FROM social_reports p WHERE p.post_id=$1 AND p.reporter_id=$2",
            )
            .bind(post_id)
            .bind(reporter_id)
            .fetch_optional(c)
            .await?);
        }
        _ => return Err(changed()),
    };
    Ok(sqlx::query_scalar(sql).bind(id).fetch_optional(c).await?)
}

async fn capture(
    c: &mut PgConnection,
    images: &mut Vec<(String, String)>,
    key: String,
) -> Result<(), Error> {
    let value = image(c, &key).await?.ok_or_else(changed)?;
    images.push((key, value));
    Ok(())
}

/// Retain the exact intended post/comment and person-mention notices. This does
/// not validate Workflow, IAM, purchase or another owner's source evidence.
pub async fn retain_effects(
    c: &mut PgConnection,
    plan: &OwnerPlan,
    receipt: &Receipt,
) -> Result<CurrentSocialEffects, Error> {
    let current_unit = unit(c).await?;
    let mut images = Vec::new();
    match plan {
        OwnerPlan::CreatePost { id, mentions, .. } => {
            if receipt.id != *id {
                return Err(changed());
            }
            capture(c, &mut images, format!("post:{id}")).await?;
            for mention in mentions
                .iter()
                .filter(|mention| mention.kind == MentionKind::Person)
            {
                capture(
                    c,
                    &mut images,
                    format!("notice:mention-post-{id}-{}", mention.target_id),
                )
                .await?;
            }
        }
        OwnerPlan::CreateStory { id, .. } | OwnerPlan::ArchiveStory { id, .. } => {
            if receipt.id != *id {
                return Err(changed());
            }
            capture(c, &mut images, format!("story:{id}")).await?;
        }
        OwnerPlan::CreateComment {
            id,
            post_id,
            company_id,
            mentions,
            ..
        } => {
            if receipt.id != *id {
                return Err(changed());
            }
            capture(c, &mut images, format!("comment:{id}")).await?;
            for mention in mentions
                .iter()
                .filter(|mention| mention.kind == MentionKind::Person)
            {
                capture(
                    c,
                    &mut images,
                    format!("notice:mention-comment-{id}-{}", mention.target_id),
                )
                .await?;
            }
            if read_post(c, &CompanyId::new(company_id.clone())?, post_id)
                .await?
                .is_none()
            {
                return Err(changed());
            }
            let reply = format!("notice:reply-{id}");
            if image(c, &reply).await?.is_some() {
                capture(c, &mut images, reply).await?;
            }
        }
        OwnerPlan::UpdateComment { id, .. } | OwnerPlan::TombstoneComment { id, .. } => {
            if receipt.id != *id {
                return Err(changed());
            }
            capture(c, &mut images, format!("comment:{id}")).await?;
        }
        OwnerPlan::SetReaction { post_id, .. }
        | OwnerPlan::SetFollow {
            target_id: post_id, ..
        } => {
            if receipt.id != *post_id {
                return Err(changed());
            }
        }
        OwnerPlan::ReportPost {
            post_id,
            reporter_id,
            ..
        } => {
            if receipt.id != *post_id {
                return Err(changed());
            }
            capture(c, &mut images, format!("report:{post_id}:{reporter_id}")).await?;
        }
        OwnerPlan::SaveDraft { id, .. } => {
            if receipt.id != *id {
                return Err(changed());
            }
            capture(c, &mut images, format!("draft:{id}")).await?;
        }

        OwnerPlan::EditPost { id, .. } | OwnerPlan::RetractPost { id, .. } => {
            if receipt.id != *id {
                return Err(changed());
            }
            capture(c, &mut images, format!("post:{id}")).await?;
        }
        OwnerPlan::ModeratePost { id, .. } => {
            if receipt.id != *id {
                return Err(changed());
            }
            capture(c, &mut images, format!("post:{id}")).await?;
        }
        OwnerPlan::PublishHandoverPost { post_id, .. } => {
            if receipt.id != *post_id {
                return Err(changed());
            }
            capture(c, &mut images, format!("post:{post_id}")).await?;
        }
        OwnerPlan::UploadDraftCreate { id, .. } | OwnerPlan::UploadDraftCancel { id, .. } => {
            if receipt.id != *id {
                return Err(changed());
            }
            capture(c, &mut images, format!("draft:{id}")).await?;
        }

        OwnerPlan::PublishDraftPost {
            post_id,
            draft_id,
            mentions,
            ..
        } => {
            if receipt.id != *post_id {
                return Err(changed());
            }
            capture(c, &mut images, format!("post:{post_id}")).await?;
            capture(c, &mut images, format!("draft:{draft_id}")).await?;
            for mention in mentions
                .iter()
                .filter(|mention| mention.kind == MentionKind::Person)
            {
                capture(
                    c,
                    &mut images,
                    format!("notice:mention-post-{post_id}-{}", mention.target_id),
                )
                .await?;
            }
        }
    }
    Ok(CurrentSocialEffects {
        unit: current_unit,
        images,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audience_and_mentions_round_trip_from_stored_json() {
        assert_eq!(audience(Some("company"), None).unwrap(), Audience::Holding);
        assert_eq!(audience(Some("company"), Some("b")).unwrap(), Audience::Holding);
        assert_eq!(feed_audience(Some("company"), Some("b"), None), "Holding");
        assert_eq!(
            audience(Some("branch"), Some("b")).unwrap(),
            Audience::Branch
        );
        assert_eq!(
            audience(Some("department"), Some("b")).unwrap(),
            Audience::Branch
        );
        let rows = mention_rows(r#"[{"kind":"person","targetId":"user","label":"User"}]"#).unwrap();
        assert_eq!(rows[0].kind, MentionKind::Person);
        assert_eq!(rows[0].label, "User");
    }

    #[test]
    fn department_post_lists_as_branch_like_detail_without_widening() {
        assert_eq!(
            audience(Some("department"), None).unwrap(),
            Audience::Branch
        );
        assert_eq!(
            feed_audience(Some("department"), None, Some("department-1")),
            "Branch"
        );
        assert_eq!(
            feed_audience(Some("department"), Some("branch-1"), Some("department-1")),
            "Branch"
        );
        for (kind, branch, department, expected) in [
            (Some("company"), None, None, "Holding"),
            (Some("company"), None, Some("department-1"), "Holding"),
            (Some("branch"), Some("branch-1"), None, "Branch"),
            (Some("branch"), None, None, "Branch"),
            (Some("department"), None, Some("department-1"), "Branch"),
            (None, None, None, "Holding"),
        ] {
            let detail = match audience(kind, None).unwrap() {
                Audience::Holding => "Holding",
                Audience::Branch => "Branch",
            };
            assert_eq!(detail, expected, "{kind:?}");
            assert_eq!(
                feed_audience(kind, branch, department),
                expected,
                "{kind:?}"
            );
        }
        assert_eq!(feed_audience(None, None, Some("department-1")), "Branch");
        assert_eq!(
            feed_audience(Some("participants"), None, Some("department-1")),
            "Branch"
        );
        assert_eq!(feed_audience(Some("team"), None, None), "Branch");
        assert_eq!(feed_audience(Some("project"), None, None), "Branch");
        assert!(FEED_PAGE_SQL.contains("p.audience_kind,p.department_id"));
        assert!(FEED_PAGE_SQL.contains(
            "(p.audience_kind='company' OR ($3::text IS NOT NULL AND p.branch_id=$3) OR ($4::text IS NOT NULL AND p.department_id=$4) OR (p.branch_id IS NULL AND p.department_id IS NULL AND p.author_id=$2))"
        ));
    }

    #[test]
    fn thread_read_binds_post_id_instead_of_filtering_a_feed_page() {
        assert!(FEED_PAGE_SQL.contains("p.company_id=$1"));
        assert!(FEED_PAGE_SQL.contains("AND ($10::text IS NULL OR p.id=$10)"));
        assert!(FEED_PAGE_SQL.contains("ORDER BY p.created_at DESC,p.id DESC LIMIT $9"));
        assert!(FEED_PAGE_SQL.starts_with("SELECT "));
        for write in ["INSERT", "UPDATE", "DELETE"] {
            assert!(!FEED_PAGE_SQL.contains(write), "{write}");
        }
    }

    #[test]
    fn story_audience_matches_retained_list_stories_truthiness() {
        assert_eq!(story_audience(Some("branch-1")), "Branch");
        assert_eq!(story_audience(None), "Holding");
        assert_eq!(story_audience(Some("")), "Holding");
    }

    #[test]
    fn story_row_serializes_with_list_stories_camel_case_keys() {
        let value = serde_json::to_value(StoryRow {
            id: "story-1".into(),
            author_id: "user-2".into(),
            author_name: "Two".into(),
            title: "Launch".into(),
            body: "Hello".into(),
            theme: "sage".into(),
            audience: "Branch",
            version: 3,
            created_at: 42,
        })
        .unwrap();
        let object = value.as_object().unwrap();
        let keys: Vec<&str> = object.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "audience",
                "authorId",
                "authorName",
                "body",
                "createdAt",
                "id",
                "theme",
                "title",
                "version",
            ]
        );
        assert_eq!(value["audience"], "Branch");
        assert_eq!(value["version"], 3);
        assert_eq!(value["createdAt"], 42);
    }

    #[test]
    fn post_and_comment_bounds_match_the_original_schema() {
        assert_eq!(
            FeedFilter::parse("following").unwrap(),
            FeedFilter::Following
        );
        assert_eq!(
            FeedFilter::parse("bogus").unwrap_err().code,
            "INVALID_FILTER"
        );
    }
}
