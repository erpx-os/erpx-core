//! Native HTTP ingress for Social posts, topics, comments, reactions and
//! follows.
//!
//! Transport facts only: exact registered Holding host/slug, browser origin,
//! one idempotency key, bounded JSON and error mapping. Session resolution,
//! current Company membership/editor authority and the serializable owner unit
//! belong to the composition backend, which must implement
//! [`SocialHttpBackend`]. The router never mints an actor, Company or permission.
use crate::adapters::collaboration_work_http::canonical_destination_links;
use crate::adapters::handover_view::{
    HandoverViewData, HandoverViewFacts, project as project_handover_view,
};
use crate::adapters::http_ingress::{
    BODY_LIMIT, bounded, command_key, content_invalid, error_response, json_body,
    json_body_with_source, unique_header, valid_origin,
};
use crate::adapters::social::{FeedFilter, FeedPost};
use crate::adapters::social_http_wire::{
    decode_beta_post_command, decode_public_post_action, decode_social_command,
};
use crate::domain::beta_reads::{MAX_BODY, command_key_required, valid_command_key};
use crate::domain::social::{Change, FeedCursor, Receipt};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, IntoResponse, Json, Path, Query, Request, Response, Router, State, StatusCode,
    body::to_bytes,
    header,
    routing::{get, post, put},
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

#[path = "social_handover_facts.rs"]
pub(crate) mod social_handover_facts;

pub use social_handover_facts::{
    HandoverActor, HandoverFactsFuture, PgSocialHandoverVersions, SocialHandoverBackend,
    SocialHandoverFactsSource, SocialHandoverVersionsSource, handover_actor, handover_view_facts,
    planned_ids_from_plan, read_planned_ids,
};

const DEFAULT_PAGE: usize = 50;

pub type SocialHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SocialFeedData {
    pub items: Vec<FeedPost>,
    #[serde(rename = "nextCursor")]
    pub next_cursor: Option<String>,
    #[serde(rename = "hasMore")]
    pub has_more: bool,
}

impl SocialFeedData {
    pub fn new(items: Vec<FeedPost>, has_more: bool) -> Self {
        let next_cursor = if has_more {
            items.last().map(|post| {
                FeedCursor {
                    at: post.created_at,
                    id: post.id.clone(),
                }
                .encode()
            })
        } else {
            None
        };
        Self {
            items,
            next_cursor,
            has_more,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SocialThreadData {
    pub posts: Vec<FeedPost>,
}

/// Audience options for the social composer. The cross-owner rows stay opaque
/// JSON so the composition owner can project them without duplicating types.
#[derive(Clone, Debug, Serialize)]
pub struct SocialAudienceOptionsData {
    pub branches: Vec<Value>,
    pub audiences: Vec<Value>,
    pub projects: Vec<Value>,
}

/// Purchase/context presentation carried by the page. `context` is the stable
/// home cache token; `purchase` is omitted until a purchase gate is bound.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SocialPresentationData {
    pub context: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purchase: Option<Value>,
}

/// Complete SSR page payload. Every field the Social home/document presenters
/// read is present; consumers never reconstruct a value from a partial native
/// projection merged over the retained TypeScript payload.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SocialPageData {
    pub posts: Vec<Value>,
    pub milestones: Vec<Value>,
    pub options: SocialAudienceOptionsData,
    pub source_only: bool,
    pub moderate: bool,
    pub presentation: Option<SocialPresentationData>,
    pub initial_day: Option<Value>,
    pub post: Option<Value>,
}

/// One bounded comment page. Item fields stay snake_case because the existing
/// conversation client renders them directly.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SocialCommentsData {
    pub items: Vec<crate::adapters::social::CommentPageRow>,
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

impl SocialCommentsData {
    pub fn new(
        items: Vec<crate::adapters::social::CommentPageRow>,
        next: Option<FeedCursor>,
    ) -> Self {
        let has_more = next.is_some();
        Self {
            items,
            next_cursor: next.map(|cursor| cursor.encode()),
            has_more,
        }
    }
}

#[derive(Clone)]
pub enum SocialReadKind {
    Feed {
        filter: FeedFilter,
        cursor: Option<FeedCursor>,
        limit: usize,
    },
    Thread {
        post_id: String,
    },
}

pub struct SocialHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: SocialReadKind,
}

pub struct SocialHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub change: Change,
    pub input: Value,
    pub ordered_input: Option<String>,
    pub key: CommandKey,
}

/// One paged comment read for a retained post.
pub struct SocialHttpCommentsRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub post_id: &'a str,
    pub cursor: Option<FeedCursor>,
    pub limit: usize,
}

/// One author-only revision-history read.
pub struct SocialHttpRevisionsRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub post_id: &'a str,
}

/// One post-detail read (`GET /posts/{post_id}`), mirroring the retained
/// `betaHandler("post")` view branch (`postView`).
pub struct SocialHttpPostDetailRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub post_id: &'a str,
}

/// One published-stories list read (`GET /stories`).
pub struct SocialHttpStoriesRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// One handover-view read (`GET /feed/handovers`). Composition supplies
/// the snapshot/plan/directory facts; the retained projection runs here.
pub struct SocialHttpHandoverViewRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// One aggregate SSR page read. The owner returns every field in one reply so
/// the Next transport cannot accidentally render a half-native page.
pub struct SocialHttpPageRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub post_id: Option<&'a str>,
    pub tag: Option<&'a str>,
    pub skip_day: bool,
    pub skip_milestones: bool,
    pub source_only: bool,
}

/// Account-scoped admission for a proposed role, before selection.
pub struct SocialHttpSourceEntryRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub post_id: &'a str,
    pub company_id: &'a str,
    pub assignment_id: &'a str,
    pub assignment_version: i64,
}

#[derive(Serialize)]
pub struct SocialSourceEntryData {
    pub eligible: bool,
}

pub enum SocialHttpReadReply {
    Feed(Box<SocialFeedData>),
    Thread(Box<SocialThreadData>),
}

/// Composition-owned session, scope and owner-unit adapter. The router never
/// resolves a session or invents Company/member authority.
pub trait SocialHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: SocialHttpReadRequest<'a>,
    ) -> SocialHttpFuture<'a, SocialHttpReadReply>;
    fn command<'a>(
        &'a self,
        request: SocialHttpCommandRequest<'a>,
    ) -> SocialHttpFuture<'a, Receipt>;

    /// Paged comments. Composition overrides this once its owner unit is
    /// bound; the default fails closed instead of inventing rows.
    fn comments_page<'a>(
        &'a self,
        _request: SocialHttpCommentsRequest<'a>,
    ) -> SocialHttpFuture<'a, SocialCommentsData> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "SOCIAL_COMMENTS_PORT_UNAVAILABLE",
                "The native Social comment reader is unavailable.",
            ))
        })
    }

    /// Author-only revision history, with the same fail-closed default.
    fn revisions<'a>(
        &'a self,
        _request: SocialHttpRevisionsRequest<'a>,
    ) -> SocialHttpFuture<'a, Vec<crate::adapters::social::RevisionRow>> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "SOCIAL_REVISIONS_PORT_UNAVAILABLE",
                "The native Social revision reader is unavailable.",
            ))
        })
    }

    /// One post-detail card for `GET /posts/{post_id}`, with the same
    /// fail-closed default as the other auxiliary reads.
    fn post_detail<'a>(
        &'a self,
        _request: SocialHttpPostDetailRequest<'a>,
    ) -> SocialHttpFuture<'a, Value> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "SOCIAL_POST_DETAIL_PORT_UNAVAILABLE",
                "The native Social post detail reader is unavailable.",
            ))
        })
    }

    /// Published stories for `GET /stories`, with the same fail-closed
    /// default as the other auxiliary reads.
    fn stories<'a>(
        &'a self,
        _request: SocialHttpStoriesRequest<'a>,
    ) -> SocialHttpFuture<'a, Vec<crate::adapters::social::StoryRow>> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "SOCIAL_STORIES_PORT_UNAVAILABLE",
                "The native Social story reader is unavailable.",
            ))
        })
    }

    /// Handover-view facts for `GET /feed/handovers`, with the same
    /// fail-closed default as the other auxiliary reads. Bound
    /// backends override through `social_handover_facts`:
    /// `SocialHandoverBackend` wraps a bound backend and answers from
    /// the facts port instead of this default.
    fn handover_view<'a>(
        &'a self,
        _request: SocialHttpHandoverViewRequest<'a>,
    ) -> SocialHttpFuture<'a, HandoverViewFacts> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "SOCIAL_HANDOVER_VIEW_PORT_UNAVAILABLE",
                "The native handover view reader is unavailable.",
            ))
        })
    }

    fn source_entry<'a>(
        &'a self,
        _request: SocialHttpSourceEntryRequest<'a>,
    ) -> SocialHttpFuture<'a, SocialSourceEntryData> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "SOCIAL_SOURCE_ENTRY_UNAVAILABLE",
                "Social role admission is unavailable.",
            ))
        })
    }

    /// Aggregate SSR page read. Composition binds the cross-owner audience,
    /// presentation and moderation ports; until then the default fails closed
    /// instead of returning an empty or partial page.
    fn page<'a>(
        &'a self,
        _request: SocialHttpPageRequest<'a>,
    ) -> SocialHttpFuture<'a, SocialPageData> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "SOCIAL_PAGE_PORT_UNAVAILABLE",
                "The native Social page reader is unavailable.",
            ))
        })
    }
}

#[derive(Clone)]
pub struct SocialHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn SocialHttpBackend>,
}

pub struct SocialHttpState {
    targets: BTreeMap<(String, String), SocialHttpTarget>,
}

impl SocialHttpState {
    /// Validate exact distinct registered Holding targets.
    pub fn new(targets: Vec<SocialHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.host, &target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "SOCIAL_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

#[derive(Deserialize)]
pub struct FeedQuery {
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
}

#[derive(Deserialize)]
pub struct ThreadQuery {
    #[serde(default)]
    pub limit: Option<String>,
}

#[derive(Deserialize)]
pub struct CommentsQuery {
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SocialPageQuery {
    #[serde(default, alias = "post_id")]
    pub post_id: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default, alias = "skip_day")]
    pub skip_day: Option<String>,
    #[serde(default, alias = "skip_milestones")]
    pub skip_milestones: Option<String>,
    #[serde(default, alias = "source_only")]
    pub source_only: Option<String>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// TS `new URL(request.url).searchParams` semantics: pairs keep request
/// order, the first value for a name wins, an empty value stays empty, and
/// malformed pairs never reject. (Axum's `Query` extractor would answer a
/// plain-text 400 for a repeated key, where TS reads the first value.)
fn ordered_query(request: &Request) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    if let Some(raw) = request.uri().query() {
        for (name, value) in url::form_urlencoded::parse(raw.as_bytes()) {
            pairs.push((name.into_owned(), value.into_owned()));
        }
    }
    pairs
}

fn query_value(pairs: &[(String, String)], names: &[&str]) -> Option<String> {
    pairs
        .iter()
        .find(|(name, _)| names.contains(&name.as_str()))
        .map(|(_, value)| value.clone())
}

async fn read_feed_http(
    State(state): State<Arc<SocialHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let values = ordered_query(&request);
    let query = FeedQuery {
        filter: query_value(&values, &["filter"]),
        cursor: query_value(&values, &["cursor"]),
        limit: query_value(&values, &["limit"]),
    };
    read_feed(State(state), Path(slug), Query(query), request).await
}

async fn read_thread_http(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let values = ordered_query(&request);
    let query = ThreadQuery {
        limit: query_value(&values, &["limit"]),
    };
    read_thread(State(state), Path((slug, post_id)), Query(query), request).await
}

async fn read_post_comments_http(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let values = ordered_query(&request);
    let query = CommentsQuery {
        cursor: query_value(&values, &["cursor"]),
        limit: query_value(&values, &["limit"]),
    };
    read_post_comments(State(state), Path((slug, post_id)), Query(query), request).await
}

async fn read_page_http(
    State(state): State<Arc<SocialHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let values = ordered_query(&request);
    let query = SocialPageQuery {
        post_id: query_value(&values, &["postId", "post_id"]),
        tag: query_value(&values, &["tag"]),
        skip_day: query_value(&values, &["skipDay", "skip_day"]),
        skip_milestones: query_value(&values, &["skipMilestones", "skip_milestones"]),
        source_only: query_value(&values, &["sourceOnly", "source_only"]),
    };
    read_page(State(state), Path(slug), Query(query), request).await
}

async fn read_source_entry_http(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let values = ordered_query(&request);
    let company_id = query_value(&values, &["companyId", "company_id"]);
    let assignment_id = query_value(&values, &["assignmentId", "assignment_id"]);
    let version_raw = query_value(&values, &["assignmentVersion", "assignment_version"]);
    let (Some(company_id), Some(assignment_id), Some(version_raw)) =
        (company_id, assignment_id, version_raw)
    else {
        return error_response(BusinessError::invalid(
            "SOCIAL_SOURCE_ENTRY_INVALID",
            "The proposed role assignment is invalid.",
        ));
    };
    let Ok(assignment_version) = version_raw.parse::<i64>() else {
        return error_response(BusinessError::invalid(
            "SOCIAL_SOURCE_ENTRY_VERSION_INVALID",
            "The proposed assignment version is invalid.",
        ));
    };
    read_source_entry(
        State(state),
        Path((slug, post_id)),
        Query(SourceEntryQuery {
            company_id,
            assignment_id,
            assignment_version,
        }),
        request,
    )
    .await
}

pub fn social_router(targets: Vec<SocialHttpTarget>) -> Result<Router, BusinessError> {
    let state = SocialHttpState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/feed",
            get(read_feed_http).post(create_post),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/{post_id}",
            get(read_thread_http),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/{post_id}/comments",
            get(read_post_comments_http).post(create_comment),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/posts/{post_id}/comments",
            get(read_post_comments_http).post(create_comment),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/{post_id}/revisions",
            get(read_post_revisions),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/{post_id}/comments/{comment_id}/actions",
            post(comment_action),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/{post_id}/reactions",
            post(set_reaction),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/{post_id}/follows",
            post(set_post_follow),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/posts/{post_id}/reaction",
            put(set_public_reaction),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/posts/{post_id}/follow",
            put(set_public_follow),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/topics/{tag}/follows",
            post(set_topic_follow),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/{post_id}/reports",
            post(report_post),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/{post_id}/actions",
            post(post_action),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/handovers",
            get(read_handover_view).post(publish_handover),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/handover",
            get(read_handover_view).post(publish_handover),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/drafts",
            post(save_draft),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/drafts/{draft_id}",
            post(update_draft),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/drafts/{draft_id}/publish",
            post(publish_draft),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/{post_id}/comment-uploads",
            post(create_comment_upload),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/comment-uploads/{draft_id}/cancel",
            post(cancel_comment_upload),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/{post_id}/edit-uploads",
            post(create_edit_upload),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/feed/edit-uploads/{draft_id}/cancel",
            post(cancel_edit_upload),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/stories",
            get(read_stories).post(create_story),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/stories/{story_id}/archive",
            post(archive_story),
        )
        .route("/api/v1/holdings/{holding_slug}/page", get(read_page_http))
        .route(
            "/api/v1/holdings/{holding_slug}/posts/{post_id}",
            get(read_post_detail).post(post_command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/posts/{post_id}/source-entry",
            get(read_source_entry_http),
        )
        .with_state(Arc::new(state)))
}

fn target<'a>(
    state: &'a SocialHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a SocialHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn check_origin(target: &SocialHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    match unique_header(headers, header::ORIGIN)? {
        Some(value) if value == target.origin => Ok(()),
        _ => Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        )),
    }
}

fn read_limit(value: Option<&str>) -> Result<usize, BusinessError> {
    match value {
        None => Ok(DEFAULT_PAGE),
        Some(raw) => raw
            .parse::<usize>()
            .ok()
            .filter(|value| (1..=100).contains(value))
            .ok_or_else(|| {
                BusinessError::invalid("SOCIAL_LIMIT_INVALID", "Choose a smaller page.")
            }),
    }
}

fn cursor(value: Option<&str>) -> Result<Option<FeedCursor>, BusinessError> {
    value.map(FeedCursor::decode).transpose()
}

/// SSR page flags are transported as `1`/`true` and default to false. An
/// unknown value is rejected instead of silently widening the page read.
fn page_flag(value: Option<&str>, name: &'static str) -> Result<bool, BusinessError> {
    match value {
        None => Ok(false),
        Some("1" | "true") => Ok(true),
        Some("0" | "false" | "") => Ok(false),
        Some(_) => Err(BusinessError::invalid(name, "Choose a valid page flag.")),
    }
}

pub async fn read_feed(
    State(state): State<Arc<SocialHttpState>>,
    Path(slug): Path<String>,
    Query(query): Query<FeedQuery>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let public = headers
        .get("x-erpx-api-transport")
        .is_some_and(|value| value == "public");
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let filter =
            FeedFilter::parse(query.filter.as_deref().unwrap_or("all")).map_err(|error| {
                if public {
                    BusinessError::invalid("INVALID_FILTER", "Choose a valid feed filter.")
                } else {
                    error
                }
            })?;
        target
            .backend
            .read(SocialHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: SocialReadKind::Feed {
                    filter,
                    cursor: cursor(query.cursor.as_deref())?,
                    limit: read_limit(if public { None } else { query.limit.as_deref() })?,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(SocialHttpReadReply::Feed(reply)) if public => (
            [(header::CACHE_CONTROL, "private, no-store")],
            Json(json!({"data": reply.items, "hasMore": reply.has_more, "nextCursor": reply.next_cursor})),
        ).into_response(),
        Ok(SocialHttpReadReply::Feed(reply)) => bounded(*reply),
        Ok(_) => error_response(BusinessError::invalid(
            "SOCIAL_HTTP_RESPONSE_INVALID",
            "The native Social reader returned the wrong shape.",
        )),
        Err(error) => error_response(error),
    }
}

pub async fn read_thread(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    Query(query): Query<ThreadQuery>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let _ = read_limit(query.limit.as_deref())?;
        target
            .backend
            .read(SocialHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: SocialReadKind::Thread { post_id },
            })
            .await
    }
    .await;
    match result {
        Ok(SocialHttpReadReply::Thread(reply)) => bounded(*reply),
        Ok(_) => error_response(BusinessError::invalid(
            "SOCIAL_HTTP_RESPONSE_INVALID",
            "The native Social reader returned the wrong shape.",
        )),
        Err(error) => error_response(error),
    }
}

/// Post detail for the current actor. Mirrors the retained
/// `GET /posts/{id}` -> `betaHandler("post")` -> `postView` contract: one
/// readable post card in the `{data}` envelope, `POST_NOT_FOUND` when the
/// post is absent or unreadable, and no idempotency key or origin check.
/// Success hrefs pass through the same `canonicalDestinationLinks`
/// rewriting the retained beta handler applies, so linked-source hrefs
/// arrive routed exactly as the TypeScript payload sends them.
pub async fn read_post_detail(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        target
            .backend
            .post_detail(SocialHttpPostDetailRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                post_id: &post_id,
            })
            .await
    }
    .await;
    match result {
        Ok(post) => bounded(canonical_destination_links(&post)),
        Err(error) => error_response(error),
    }
}

pub async fn read_post_comments(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    Query(query): Query<CommentsQuery>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let conversation = request.uri().path().split('/').nth(5) == Some("posts");
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let cursor = cursor(query.cursor.as_deref())?;
        let limit = read_limit(if conversation {
            None
        } else {
            query.limit.as_deref()
        })?;
        target
            .backend
            .comments_page(SocialHttpCommentsRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                post_id: &post_id,
                cursor,
                limit,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) if conversation => {
            let items = reply
                .items
                .into_iter()
                .map(|row| {
                    let rich_content = row.rich_content.clone();
                    let mut item = json!(row);
                    if let Some(fields) = item.as_object_mut() {
                        fields.remove("rich_content_json");
                        fields.insert("richContent".into(), rich_content.unwrap_or(Value::Null));
                    }
                    item
                })
                .collect::<Vec<_>>();
            bounded(
                json!({"items": items, "hasMore": reply.has_more, "nextCursor": reply.next_cursor}),
            )
        }
        Ok(reply) => bounded(reply),
        Err(error) => error_response(error),
    }
}

pub async fn read_post_revisions(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        target
            .backend
            .revisions(SocialHttpRevisionsRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                post_id: &post_id,
            })
            .await
    }
    .await;
    match result {
        Ok(rows) => bounded(rows),
        Err(error) => error_response(error),
    }
}

/// Published stories for the current actor. Mirrors the retained
/// `GET /stories` -> `listStories` contract in the `{data}` envelope.
pub async fn read_stories(
    State(state): State<Arc<SocialHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        target
            .backend
            .stories(SocialHttpStoriesRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
            })
            .await
    }
    .await;
    match result {
        Ok(rows) => bounded(rows),
        Err(error) => error_response(error),
    }
}

/// The public `GET|POST /handover` path segment (vs the native transport
/// `/feed/handovers`): public replies pass through
/// `canonicalDestinationLinks`, like the retained route wrapper.
fn is_public_handover(request: &Request) -> bool {
    request.uri().path().split('/').nth(5) == Some("handover")
}

/// TS `POST /handover` publish-key rule: `/^[a-f0-9-]{36}$/i`.
fn valid_publish_key(value: &str) -> bool {
    value.len() == 36
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

/// Handover view for the current actor. Mirrors the retained
/// `GET /handover` -> `handoverView` contract in the `{data}` envelope;
/// composition facts arrive through the backend port and the retained
/// projection runs in [`crate::adapters::handover_view`].
pub async fn read_handover_view(
    State(state): State<Arc<SocialHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let public = is_public_handover(&request);
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let facts = target
            .backend
            .handover_view(SocialHttpHandoverViewRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
            })
            .await?;
        Ok::<_, BusinessError>(project_handover_view(&facts))
    }
    .await;
    match result {
        Ok(view) if public => bounded(canonical_destination_links(
            &serde_json::to_value(&view).unwrap_or_else(|_| serde_json::json!(view)),
        )),
        Ok(view) => bounded::<HandoverViewData>(view),
        Err(error) => error_response(error),
    }
}

/// Aggregate SSR page read. Every field is produced by one owner call so the
/// Next transport never assembles a partial native page from retained state.
pub async fn read_page(
    State(state): State<Arc<SocialHttpState>>,
    Path(slug): Path<String>,
    Query(query): Query<SocialPageQuery>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let skip_day = page_flag(query.skip_day.as_deref(), "SOCIAL_SKIP_DAY_INVALID")?;
        let skip_milestones = page_flag(
            query.skip_milestones.as_deref(),
            "SOCIAL_SKIP_MILESTONES_INVALID",
        )?;
        let source_only = page_flag(query.source_only.as_deref(), "SOCIAL_SOURCE_ONLY_INVALID")?;
        target
            .backend
            .page(SocialHttpPageRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                post_id: query.post_id.as_deref(),
                tag: query.tag.as_deref(),
                skip_day,
                skip_milestones,
                source_only,
            })
            .await
    }
    .await;
    match result {
        Ok(page) => bounded(page),
        Err(error) => error_response(error),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SourceEntryQuery {
    company_id: String,
    assignment_id: String,
    assignment_version: i64,
}

async fn read_source_entry(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    Query(query): Query<SourceEntryQuery>,
    request: Request,
) -> Response {
    let headers = request.headers();
    let result = async {
        let target = target(&state, headers, &slug)?;
        if !(1..=9_007_199_254_740_991).contains(&query.assignment_version) {
            return Err(BusinessError::invalid(
                "SOCIAL_SOURCE_ENTRY_VERSION_INVALID",
                "The proposed assignment version is invalid.",
            ));
        }
        target
            .backend
            .source_entry(SocialHttpSourceEntryRequest {
                host: &target.host,
                headers,
                post_id: &post_id,
                company_id: &query.company_id,
                assignment_id: &query.assignment_id,
                assignment_version: query.assignment_version,
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

struct PreparedSocialCommand {
    target: SocialHttpTarget,
    change: Change,
    input: Value,
    ordered_input: Option<String>,
    key: CommandKey,
    /// Public-route replies pass through `canonicalDestinationLinks`
    /// (the retained beta/stories/handover wrappers); native transport
    /// replies keep the bare receipt the Next caller unwraps.
    canonical: bool,
}

async fn prepare_command(
    state: Arc<SocialHttpState>,
    slug: String,
    request: Request,
    operation: &str,
    post_id: Option<String>,
    comment_id: Option<String>,
) -> Result<PreparedSocialCommand, BusinessError> {
    let target = target(&state, request.headers(), &slug)?.clone();
    check_origin(&target, request.headers())?;
    let headers = request.headers().clone();
    let key = command_key(&headers)?;
    let (raw, ordered_input) =
        json_body_with_source(request, operation == "social.draft.save").await?;
    if !raw.is_object() {
        return Err(content_invalid());
    }
    let decoded =
        decode_social_command(operation, post_id.as_deref(), comment_id.as_deref(), &raw)?;
    Ok(PreparedSocialCommand {
        target,
        change: decoded.change,
        input: decoded.input,
        ordered_input,
        key,
        canonical: false,
    })
}

async fn execute_command(prepared: PreparedSocialCommand, headers: HeaderMap) -> Response {
    let PreparedSocialCommand {
        target,
        change,
        input,
        ordered_input,
        key,
        canonical,
    } = prepared;
    match target
        .backend
        .command(SocialHttpCommandRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            change,
            input,
            ordered_input,
            key,
        })
        .await
    {
        Ok(receipt) if canonical => bounded(canonical_destination_links(
            &serde_json::to_value(&receipt).unwrap_or_else(|_| serde_json::json!(receipt)),
        )),
        Ok(receipt) => bounded(receipt),
        Err(error) => error_response(error),
    }
}

async fn command_response(
    prepared: Result<PreparedSocialCommand, BusinessError>,
    headers: HeaderMap,
) -> Response {
    match prepared {
        Ok(command) => execute_command(command, headers).await,
        Err(error) => error_response(error),
    }
}

pub async fn create_post(
    State(state): State<Arc<SocialHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let public = headers
        .get("x-erpx-api-transport")
        .is_some_and(|value| value == "public");
    let prepared = prepare_command(state, slug, request, "social.post.publish", None, None).await;
    let mut response = command_response(prepared, headers).await;
    if public && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::CREATED;
    }
    response
}

pub async fn create_story(
    State(state): State<Arc<SocialHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(state, slug, request, "social.story.publish", None, None).await;
    let mut response = command_response(prepared, headers).await;
    // The public `POST /stories` route answers 201 for a created story;
    // the native transport caller only checks `response.ok`.
    if response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::CREATED;
    }
    response
}

pub async fn archive_story(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, story_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "social.story.archive",
        Some(story_id),
        None,
    )
    .await;
    command_response(prepared, headers).await
}

pub async fn create_comment(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let conversation = request.uri().path().split('/').nth(5) == Some("posts");
    let prepared = prepare_command(
        state,
        slug,
        request,
        "social.comment.publish",
        Some(post_id),
        None,
    )
    .await;
    let mut response = command_response(prepared, headers).await;
    if conversation && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::CREATED;
    }
    response
}

pub async fn comment_action(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id, comment_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = async {
        let target = target(&state, &headers, &slug)?.clone();
        check_origin(&target, &headers)?;
        let key = command_key(&headers)?;
        let raw = json_body(request).await?;
        let action = raw
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(content_invalid)?;
        let operation = match action {
            "edit" => "social.comment.edit",
            "remove" => "social.comment.remove",
            _ => return Err(content_invalid()),
        };
        let decoded = decode_social_command(operation, Some(&post_id), Some(&comment_id), &raw)?;
        Ok(PreparedSocialCommand {
            target,
            change: decoded.change,
            input: decoded.input,
            ordered_input: None,
            key,
            canonical: false,
        })
    }
    .await;
    command_response(prepared, headers).await
}

pub async fn set_reaction(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "social.post.appreciate",
        Some(post_id),
        None,
    )
    .await;
    command_response(prepared, headers).await
}

pub async fn set_post_follow(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "social.post.follow",
        Some(post_id),
        None,
    )
    .await;
    command_response(prepared, headers).await
}

async fn public_active_command(
    state: Arc<SocialHttpState>,
    slug: String,
    post_id: String,
    request: Request,
    operation: &'static str,
    message: &'static str,
) -> Response {
    let headers = request.headers().clone();
    let prepared = async {
        if unique_header(&headers, header::HeaderName::from_static("idempotency-key"))?
            .is_none_or(str::is_empty)
        {
            return Err(BusinessError::invalid(
                "IDEMPOTENCY_KEY_REQUIRED",
                "Idempotency-Key is required.",
            ));
        }
        let raw = json_body(request).await.map_err(|error| {
            if error.code == "COLLABORATION_INPUT_INVALID" {
                BusinessError::invalid("VALIDATION_FAILED", message)
            } else {
                error
            }
        })?;
        let active = raw
            .get("active")
            .and_then(Value::as_bool)
            .ok_or_else(|| BusinessError::invalid("VALIDATION_FAILED", message))?;
        let target = target(&state, &headers, &slug)?.clone();
        check_origin(&target, &headers)?;
        let key = command_key(&headers)?;
        // Next's Zod object strips unknown keys before calling the native POST.
        let normalized = json!({ "active": active });
        let decoded = decode_social_command(operation, Some(&post_id), None, &normalized)?;
        Ok(PreparedSocialCommand {
            target,
            change: decoded.change,
            input: decoded.input,
            ordered_input: None,
            key,
            canonical: false,
        })
    }
    .await;
    command_response(prepared, headers).await
}

pub async fn set_public_reaction(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    public_active_command(
        state,
        slug,
        post_id,
        request,
        "social.post.appreciate",
        "Invalid appreciation state.",
    )
    .await
}

pub async fn set_public_follow(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    public_active_command(
        state,
        slug,
        post_id,
        request,
        "social.post.follow",
        "Invalid follow state.",
    )
    .await
}

pub async fn set_topic_follow(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, tag)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared =
        prepare_command(state, slug, request, "social.topic.follow", Some(tag), None).await;
    command_response(prepared, headers).await
}

pub async fn report_post(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "social.post.report",
        Some(post_id),
        None,
    )
    .await;
    command_response(prepared, headers).await
}

pub async fn post_action(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = async {
        let target = target(&state, &headers, &slug)?.clone();
        check_origin(&target, &headers)?;
        let key = command_key(&headers)?;
        let raw = json_body(request).await?;
        let action = raw
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(content_invalid)?;
        let operation = match action {
            "edit" => "social.post.edit",
            "retract" => "social.post.retract",
            "hide" => "social.post.hide",
            _ => return Err(content_invalid()),
        };
        let decoded = decode_social_command(operation, Some(&post_id), None, &raw)?;
        Ok(PreparedSocialCommand {
            target,
            change: decoded.change,
            input: decoded.input,
            ordered_input: None,
            key,
            canonical: false,
        })
    }
    .await;
    command_response(prepared, headers).await
}

pub async fn save_draft(
    State(state): State<Arc<SocialHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(state, slug, request, "social.draft.save", None, None).await;
    command_response(prepared, headers).await
}

pub async fn update_draft(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, draft_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "social.draft.save",
        Some(draft_id),
        None,
    )
    .await;
    command_response(prepared, headers).await
}

pub async fn publish_handover(
    State(state): State<Arc<SocialHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let public = is_public_handover(&request);
    let mut prepared = async {
        if public {
            // TS `POST /handover`: strict origin, then the UUID
            // publish-key rule, before body parsing and the native call.
            let target = target(&state, &headers, &slug)?;
            check_origin(target, &headers)?;
            let key = unique_header(&headers, header::HeaderName::from_static("idempotency-key"))?
                .unwrap_or("");
            if !valid_publish_key(key) {
                return Err(BusinessError::invalid(
                    "COMMAND_KEY_REQUIRED",
                    "Provide a valid publish key.",
                ));
            }
        }
        prepare_command(state, slug, request, "social.handover.publish", None, None).await
    }
    .await;
    if let Ok(command) = &mut prepared {
        command.canonical = public;
    }
    command_response(prepared, headers).await
}

/// TS beta fall-through errors keep their status: the 24000-byte cap
/// answers `413 INPUT_TOO_LARGE`, which no `FailureKind` maps to.
fn beta_error_response(error: BusinessError) -> Response {
    if error.code == "INPUT_TOO_LARGE" {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({"error": {"code": error.code, "message": error.message}})),
        )
            .into_response();
    }
    error_response(error)
}

/// Public post command for `POST /posts/{post_id}`. Mirrors the retained
/// `workSocialPost` route: a present Idempotency-Key plus a string `action`
/// in the native set dispatches to the native owner operations (strict
/// origin, bounded key); every other call falls through to the beta
/// handler order (origin-if-present, 24000-byte cap, `INVALID_JSON`, key
/// rule, command schema) and its canonical-linked envelope.
pub async fn post_command(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let key_header = header::HeaderName::from_static("idempotency-key");
    let prepared = async {
        let target = target(&state, &headers, &slug)?.clone();
        let key_present =
            unique_header(&headers, key_header.clone())?.is_some_and(|value| !value.is_empty());
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("INPUT_TOO_LARGE", "Shorten the content before saving.")
            })?;
        let parsed: Option<Value> = serde_json::from_slice(&bytes)
            .ok()
            .filter(|value: &Value| value.is_object());
        let action = parsed
            .as_ref()
            .and_then(|value| value.get("action"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        let native = matches!(
            action.as_deref(),
            Some("comment" | "edit" | "retract" | "hide" | "appreciate" | "follow" | "report")
        );
        if key_present && native {
            check_origin(&target, &headers)?;
            let key = command_key(&headers)?;
            let decoded = decode_public_post_action(
                action.as_deref().unwrap_or_default(),
                &post_id,
                parsed.as_ref().unwrap_or(&Value::Null),
            )?;
            return Ok(PreparedSocialCommand {
                target,
                change: decoded.change,
                input: decoded.input,
                ordered_input: None,
                key,
                canonical: false,
            });
        }
        // Beta fall-through (`betaBody` order first, then the key rule and
        // the command schema in `decode_beta_post_command`).
        if let Some(origin) = unique_header(&headers, header::ORIGIN)?
            && origin != target.origin
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        if bytes.len() > MAX_BODY {
            return Err(BusinessError::invalid(
                "INPUT_TOO_LARGE",
                "Please shorten your request.",
            ));
        }
        let raw = parsed
            .ok_or_else(|| BusinessError::invalid("INVALID_JSON", "Provide a JSON request."))?;
        let key_text = unique_header(&headers, key_header)?
            .unwrap_or("")
            .to_owned();
        if !valid_command_key(&key_text) {
            return Err(command_key_required());
        }
        let decoded = decode_beta_post_command(&raw, &post_id)?;
        let key = CommandKey::new(key_text).map_err(|_| command_key_required())?;
        Ok(PreparedSocialCommand {
            target,
            change: decoded.change,
            input: decoded.input,
            ordered_input: None,
            key,
            canonical: true,
        })
    }
    .await;
    match prepared {
        Ok(command) => execute_command(command, headers).await,
        Err(error) => beta_error_response(error),
    }
}

pub async fn create_comment_upload(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "social.comment.upload.create",
        Some(post_id),
        None,
    )
    .await;
    command_response(prepared, headers).await
}

pub async fn cancel_comment_upload(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, draft_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "social.comment.upload.cancel",
        Some(draft_id),
        None,
    )
    .await;
    command_response(prepared, headers).await
}

pub async fn create_edit_upload(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, post_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "social.post.edit-upload.create",
        Some(post_id),
        None,
    )
    .await;
    command_response(prepared, headers).await
}

pub async fn cancel_edit_upload(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, draft_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "social.post.edit-upload.cancel",
        Some(draft_id),
        None,
    )
    .await;
    command_response(prepared, headers).await
}

pub async fn publish_draft(
    State(state): State<Arc<SocialHttpState>>,
    Path((slug, draft_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let prepared = prepare_command(
        state,
        slug,
        request,
        "social.draft.publish",
        Some(draft_id),
        None,
    )
    .await;
    command_response(prepared, headers).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::social::FeedComment;
    use erpx_platform_runtime_server::public::http_support::{
        StatusCode,
        body::{Body, to_bytes},
    };
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        reads: Mutex<Vec<(String, String, &'static str)>>,
        commands: Mutex<Vec<(String, String, Change)>>,
        command_inputs: Mutex<Vec<Value>>,
        pages: Mutex<Vec<(String, String, bool, bool, bool)>>,
        story_reads: Mutex<Vec<(String, String)>>,
        post_detail_reads: Mutex<Vec<(String, String, String)>>,
        handover_reads: Mutex<Vec<(String, String)>>,
        source_entries: Mutex<Vec<(String, String, String, i64)>>,
        comment_cursors: Mutex<Vec<Option<String>>>,
        failure: Option<BusinessError>,
    }

    impl FakeBackend {
        fn failing(kind: FailureKind, code: &'static str) -> Self {
            Self {
                failure: Some(BusinessError::new(kind, code, "denied")),
                ..Self::default()
            }
        }
    }

    fn post_row(id: &str) -> FeedPost {
        FeedPost {
            id: id.into(),
            kind: "team".into(),
            author_id: "user".into(),
            author_name: "User".into(),
            body: "Body".into(),
            audience: "Holding",
            branch_id: None,
            linked_record: None,
            version: 1,
            created_at: 10,
            appreciation_count: 0,
            comment_count: 0,
            appreciated: false,
            followed: false,
            topics: vec![],
            comments: vec![FeedComment {
                id: "comment-1".into(),
                post_id: id.into(),
                author_id: "user".into(),
                author_name: "User".into(),
                body: "Reply".into(),
                created_at: 11,
            }],
        }
    }

    impl SocialHttpBackend for FakeBackend {
        fn read<'a>(
            &'a self,
            request: SocialHttpReadRequest<'a>,
        ) -> SocialHttpFuture<'a, SocialHttpReadReply> {
            let kind = match &request.kind {
                SocialReadKind::Feed { .. } => "feed",
                SocialReadKind::Thread { .. } => "thread",
            };
            self.reads.lock().unwrap().push((
                request.host.into(),
                request.holding_slug.into(),
                kind,
            ));
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                match request.kind {
                    SocialReadKind::Feed { .. } => Ok(SocialHttpReadReply::Feed(Box::new(
                        SocialFeedData::new(vec![post_row("post-1")], true),
                    ))),
                    SocialReadKind::Thread { post_id } => {
                        Ok(SocialHttpReadReply::Thread(Box::new(SocialThreadData {
                            posts: vec![post_row(&post_id)],
                        })))
                    }
                }
            })
        }

        fn command<'a>(
            &'a self,
            request: SocialHttpCommandRequest<'a>,
        ) -> SocialHttpFuture<'a, Receipt> {
            self.command_inputs
                .lock()
                .unwrap()
                .push(request.input.clone());
            self.commands.lock().unwrap().push((
                request.host.into(),
                request.holding_slug.into(),
                request.change.clone(),
            ));
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                Ok(Receipt {
                    id: "post-key".into(),
                    version: 1,
                    status: "published",
                })
            })
        }

        fn post_detail<'a>(
            &'a self,
            request: SocialHttpPostDetailRequest<'a>,
        ) -> SocialHttpFuture<'a, Value> {
            self.post_detail_reads.lock().unwrap().push((
                request.host.into(),
                request.holding_slug.into(),
                request.post_id.into(),
            ));
            let post_id = request.post_id.to_owned();
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                Ok(json!({
                    "id": post_id,
                    "version": 1,
                    "audienceLabel": "Everyone in the company",
                    "aiName": "AI",
                    "commentCount": 1,
                    "appreciationCount": 0,
                    "appreciated": false,
                    "followed": false,
                    "mentions": [],
                    "title": "/staff-tasks/t1",
                    "linkedSources": [
                        {"kind": "staff_task", "available": true, "id": "t1", "href": "/staff-tasks/t1"},
                        {"kind": "staff_project", "available": true, "id": "p9", "href": "/projects/p9"},
                        {"kind": "api", "available": true, "id": "home", "href": "/api/v1/holdings/acme/beta/home"},
                    ],
                    "comments": [{"id": "comment-1"}],
                    "files": [],
                    "agentReplies": [],
                    "task": null,
                    "trackingState": null,
                    "hasTask": false,
                }))
            })
        }

        fn stories<'a>(
            &'a self,
            request: SocialHttpStoriesRequest<'a>,
        ) -> SocialHttpFuture<'a, Vec<crate::adapters::social::StoryRow>> {
            self.story_reads
                .lock()
                .unwrap()
                .push((request.host.into(), request.holding_slug.into()));
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                Ok(vec![crate::adapters::social::StoryRow {
                    id: "story-1".into(),
                    author_id: "user-2".into(),
                    author_name: "Two".into(),
                    title: "Launch".into(),
                    body: "Hello".into(),
                    theme: "sage".into(),
                    audience: "Holding",
                    version: 1,
                    created_at: 42,
                }])
            })
        }

        fn handover_view<'a>(
            &'a self,
            request: SocialHttpHandoverViewRequest<'a>,
        ) -> SocialHttpFuture<'a, HandoverViewFacts> {
            self.handover_reads
                .lock()
                .unwrap()
                .push((request.host.into(), request.holding_slug.into()));
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                use crate::adapters::handover_view::{
                    HandoverPerson, HandoverSnapshotItem, HandoverStaffPerson,
                };
                Ok(HandoverViewFacts {
                    company_id: "acme:001".into(),
                    user_id: "u-1".into(),
                    now_ms: 1_767_225_600_000,
                    snapshot: vec![HandoverSnapshotItem {
                        id: "task-1".into(),
                        item_type: "staff_task".into(),
                        title: "Task".into(),
                        status: "open".into(),
                        updated_at: 10,
                        href: "/staff-tasks/task-1".into(),
                        queue: "todo".into(),
                        ..HandoverSnapshotItem::default()
                    }],
                    versions: vec![("task-1".into(), 3)],
                    staff_people: vec![HandoverStaffPerson {
                        user_id: "u-2".into(),
                        legal_name: "Two".into(),
                        ..HandoverStaffPerson::default()
                    }],
                    pms_people: vec![HandoverPerson {
                        id: "u-3".into(),
                        name: "Three".into(),
                    }],
                    ..HandoverViewFacts::default()
                })
            })
        }

        fn source_entry<'a>(
            &'a self,
            request: SocialHttpSourceEntryRequest<'a>,
        ) -> SocialHttpFuture<'a, SocialSourceEntryData> {
            self.source_entries.lock().unwrap().push((
                request.host.into(),
                request.company_id.into(),
                request.assignment_id.into(),
                request.assignment_version,
            ));
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                Ok(SocialSourceEntryData { eligible: true })
            })
        }

        fn comments_page<'a>(
            &'a self,
            request: SocialHttpCommentsRequest<'a>,
        ) -> SocialHttpFuture<'a, SocialCommentsData> {
            self.comment_cursors
                .lock()
                .unwrap()
                .push(request.cursor.as_ref().map(|cursor| cursor.encode()));
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                Ok(SocialCommentsData::new(vec![], None))
            })
        }

        fn page<'a>(
            &'a self,
            request: SocialHttpPageRequest<'a>,
        ) -> SocialHttpFuture<'a, SocialPageData> {
            self.pages.lock().unwrap().push((
                request.host.into(),
                request.holding_slug.into(),
                request.skip_day,
                request.skip_milestones,
                request.source_only,
            ));
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                Ok(SocialPageData {
                    posts: vec![serde_json::json!({"id": "post-1", "version": 1})],
                    milestones: vec![],
                    options: SocialAudienceOptionsData {
                        branches: vec![],
                        audiences: vec![],
                        projects: vec![],
                    },
                    source_only: request.source_only,
                    moderate: false,
                    presentation: Some(SocialPresentationData {
                        context: "home-token".into(),
                        purchase: None,
                    }),
                    initial_day: None,
                    post: None,
                })
            })
        }
    }

    #[tokio::test]
    async fn public_active_aliases_strip_unknown_fields_and_preserve_validation_errors() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone()));
        for (follow, active) in [(false, true), (true, false)] {
            let request = post_request(
                &format!(r#"{{"active":{active},"ignored":"value"}}"#),
                Some("https://acme.example.test"),
                Some("social-key-0004"),
            );
            let response = if follow {
                set_public_follow(
                    State(state.clone()),
                    Path(("acme".into(), "post-1".into())),
                    request,
                )
                .await
            } else {
                set_public_reaction(
                    State(state.clone()),
                    Path(("acme".into(), "post-1".into())),
                    request,
                )
                .await
            };
            assert_eq!(body(response).await.0, StatusCode::OK);
        }
        assert_eq!(
            *backend.command_inputs.lock().unwrap(),
            vec![json!({"active":true}), json!({"active":false})]
        );
        for (payload, key, code) in [
            (
                r#"{"active":"true"}"#,
                Some("social-key-0004"),
                "VALIDATION_FAILED",
            ),
            (r#"{"active":true}"#, None, "IDEMPOTENCY_KEY_REQUIRED"),
        ] {
            let response = set_public_reaction(
                State(state.clone()),
                Path(("acme".into(), "post-1".into())),
                post_request(payload, Some("https://acme.example.test"), key),
            )
            .await;
            let (status, value) = body(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(value["error"]["code"], code);
        }
        assert_eq!(backend.commands.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn public_put_aliases_are_registered_on_the_social_router() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let backend = Arc::new(FakeBackend::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = social_router(vec![make_target(backend.clone())]).unwrap();
        let task = tokio::spawn(async move {
            erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await
                .unwrap();
        });
        for suffix in ["reaction", "follow"] {
            let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
            let body = r#"{"active":true}"#;
            let request = format!(
                "PUT /api/v1/holdings/acme/posts/post-1/{suffix} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: social-key-0004\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(request.as_bytes()).await.unwrap();
            let mut reply = String::new();
            stream.read_to_string(&mut reply).await.unwrap();
            assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        }
        assert_eq!(backend.commands.lock().unwrap().len(), 2);
        task.abort();
    }

    fn make_target(backend: Arc<FakeBackend>) -> SocialHttpTarget {
        SocialHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    fn http_state(target: SocialHttpTarget) -> Arc<SocialHttpState> {
        Arc::new(SocialHttpState {
            targets: BTreeMap::from([((target.host.clone(), target.holding_slug.clone()), target)]),
        })
    }

    fn query(filter: Option<&str>) -> FeedQuery {
        FeedQuery {
            filter: filter.map(str::to_owned),
            cursor: None,
            limit: None,
        }
    }

    fn post_request(body: &str, origin: Option<&str>, key: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("content-type", "application/json");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    fn get_request() -> Request {
        Request::builder()
            .method("GET")
            .header("host", "acme.example.test")
            .body(Body::empty())
            .unwrap()
    }

    async fn body(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn router_rejects_ambiguous_or_unregistered_targets() {
        let backend = Arc::new(FakeBackend::default());
        let mut target = make_target(backend.clone());
        target.origin = "http://acme.example.test".into();
        assert!(social_router(vec![target]).is_err());
        assert!(social_router(vec![make_target(backend.clone()), make_target(backend)]).is_err());
        assert!(social_router(vec![make_target(Arc::new(FakeBackend::default()))]).is_ok());
    }

    #[tokio::test]
    async fn feed_reads_bind_the_exact_host_and_holding() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone()));
        let response = read_feed(
            State(state.clone()),
            Path("acme".into()),
            Query(query(Some("following"))),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["items"][0]["id"], "post-1");
        assert_eq!(value["data"]["nextCursor"], "10:post-1");
        assert_eq!(value["data"]["hasMore"], true);
        assert_eq!(
            backend.reads.lock().unwrap().as_slice(),
            [("acme.example.test".into(), "acme".into(), "feed".into())]
        );
        let response = read_feed(
            State(state.clone()),
            Path("other".into()),
            Query(query(None)),
            get_request(),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);
        let response = read_feed(
            State(state.clone()),
            Path("acme".into()),
            Query(query(Some("bogus"))),
            get_request(),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(backend.reads.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn public_feed_preserves_the_existing_list_and_created_response() {
        let state = http_state(make_target(Arc::new(FakeBackend::default())));
        let mut request = get_request();
        request
            .headers_mut()
            .insert("x-erpx-api-transport", "public".parse().unwrap());
        let (status, value) = body(
            read_feed(
                State(state.clone()),
                Path("acme".into()),
                Query(query(None)),
                request,
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"][0]["id"], "post-1");
        assert_eq!(value["nextCursor"], "10:post-1");
        assert_eq!(value["hasMore"], true);
        let mut request = post_request(
            r#"{"body":"Hello","audience":"holding"}"#,
            Some("https://acme.example.test"),
            Some("social-key-0001"),
        );
        request
            .headers_mut()
            .insert("x-erpx-api-transport", "public".parse().unwrap());
        assert_eq!(
            body(create_post(State(state), Path("acme".into()), request).await)
                .await
                .0,
            StatusCode::CREATED
        );
    }

    #[tokio::test]
    async fn commands_require_origin_and_a_bounded_key_before_the_owner() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone()));
        let payload = r#"{"body":"Hello","audience":"holding"}"#;
        for request in [
            post_request(payload, None, Some("social-key-0001")),
            post_request(payload, Some("https://evil.test"), Some("social-key-0001")),
            post_request(payload, Some("https://acme.example.test"), None),
            post_request(payload, Some("https://acme.example.test"), Some("short")),
        ] {
            let response = create_post(State(state.clone()), Path("acme".into()), request).await;
            assert!(matches!(
                body(response).await.0,
                StatusCode::FORBIDDEN | StatusCode::UNPROCESSABLE_ENTITY
            ));
        }
        assert!(backend.commands.lock().unwrap().is_empty());
        let response = create_post(
            State(state),
            Path("acme".into()),
            post_request(
                payload,
                Some("https://acme.example.test"),
                Some("social-key-0001"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["id"], "post-key");
        assert_eq!(
            backend.commands.lock().unwrap()[0].2,
            Change::PublishPost {
                body: "Hello".into(),
                audience: crate::domain::social::Audience::Holding,
                tags: vec![],
                mentions: vec![],
                linked_record: None,
            }
        );
    }

    #[tokio::test]
    async fn comment_actions_follow_the_path_action_and_owner_failures_pass_through() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone()));
        let response = comment_action(
            State(state.clone()),
            Path(("acme".into(), "post-1".into(), "comment-1".into())),
            post_request(
                r#"{"action":"remove","expectedVersion":2}"#,
                Some("https://acme.example.test"),
                Some("social-key-0002"),
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        assert!(matches!(
            backend.commands.lock().unwrap()[0].2,
            Change::TombstoneComment {
                expected_version: 2,
                ..
            }
        ));
        let response = comment_action(
            State(state),
            Path(("acme".into(), "post-1".into(), "comment-1".into())),
            post_request(
                r#"{"action":"unknown","expectedVersion":2}"#,
                Some("https://acme.example.test"),
                Some("social-key-0003"),
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::UNPROCESSABLE_ENTITY);

        let denied = Arc::new(FakeBackend::failing(
            FailureKind::Forbidden,
            "COMMENT_AUTHOR_REQUIRED",
        ));
        let response = set_reaction(
            State(http_state(make_target(denied))),
            Path(("acme".into(), "post-1".into())),
            post_request(
                r#"{"active":true}"#,
                Some("https://acme.example.test"),
                Some("social-key-0004"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "COMMENT_AUTHOR_REQUIRED");
    }

    #[tokio::test]
    async fn responses_are_private_and_thread_reads_select_the_path_post() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone()));
        let response = read_thread(
            State(state),
            Path(("acme".into(), "post-9".into())),
            Query(ThreadQuery { limit: None }),
            get_request(),
        )
        .await;
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["posts"][0]["id"], "post-9");
        assert_eq!(backend.reads.lock().unwrap()[0].2, "thread");
    }

    fn page_query(
        post_id: Option<&str>,
        tag: Option<&str>,
        skip_day: Option<&str>,
        skip_milestones: Option<&str>,
        source_only: Option<&str>,
    ) -> SocialPageQuery {
        SocialPageQuery {
            post_id: post_id.map(str::to_owned),
            tag: tag.map(str::to_owned),
            skip_day: skip_day.map(str::to_owned),
            skip_milestones: skip_milestones.map(str::to_owned),
            source_only: source_only.map(str::to_owned),
        }
    }

    #[tokio::test]
    async fn page_read_returns_full_payload_and_forwards_every_flag() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone()));
        let response = read_page(
            State(state.clone()),
            Path("acme".into()),
            Query(page_query(
                Some("post-1"),
                Some("tag"),
                Some("1"),
                Some("true"),
                Some("0"),
            )),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["posts"][0]["id"], "post-1");
        assert_eq!(value["data"]["options"]["branches"], serde_json::json!([]));
        assert_eq!(value["data"]["sourceOnly"], false);
        assert_eq!(value["data"]["moderate"], false);
        assert_eq!(value["data"]["presentation"]["context"], "home-token");
        assert!(value["data"]["presentation"].get("purchase").is_none());
        assert_eq!(value["data"]["initialDay"], serde_json::Value::Null);
        assert_eq!(
            backend.pages.lock().unwrap().as_slice(),
            [("acme.example.test".into(), "acme".into(), true, true, false)]
        );

        let response = read_page(
            State(state),
            Path("other".into()),
            Query(page_query(None, None, None, None, None)),
            get_request(),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);

        let response = read_page(
            State(http_state(make_target(backend))),
            Path("acme".into()),
            Query(page_query(None, None, Some("bogus"), None, None)),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "SOCIAL_SKIP_DAY_INVALID");
    }

    #[tokio::test]
    async fn page_default_backend_fails_closed() {
        // A backend that only implements the required read/command ports (the
        // page method keeps its fail-closed default) must not serve a page.
        #[derive(Default)]
        struct MinimalBackend;
        impl SocialHttpBackend for MinimalBackend {
            fn read<'a>(
                &'a self,
                _request: SocialHttpReadRequest<'a>,
            ) -> SocialHttpFuture<'a, SocialHttpReadReply> {
                Box::pin(async { Err(BusinessError::new(FailureKind::Unavailable, "NO", "no")) })
            }
            fn command<'a>(
                &'a self,
                _request: SocialHttpCommandRequest<'a>,
            ) -> SocialHttpFuture<'a, Receipt> {
                Box::pin(async { Err(BusinessError::new(FailureKind::Unavailable, "NO", "no")) })
            }
        }
        let state = http_state(SocialHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(MinimalBackend),
        });
        let response = read_page(
            State(state),
            Path("acme".into()),
            Query(page_query(None, None, None, None, None)),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "SOCIAL_PAGE_PORT_UNAVAILABLE");
    }

    #[tokio::test]
    async fn stories_read_returns_camel_case_rows_for_the_bound_holding() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone()));
        let response = read_stories(State(state.clone()), Path("acme".into()), get_request()).await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"][0]["id"], "story-1");
        assert_eq!(value["data"][0]["authorId"], "user-2");
        assert_eq!(value["data"][0]["authorName"], "Two");
        assert_eq!(value["data"][0]["title"], "Launch");
        assert_eq!(value["data"][0]["theme"], "sage");
        assert_eq!(value["data"][0]["audience"], "Holding");
        assert_eq!(value["data"][0]["createdAt"], 42);
        assert!(value["data"][0].get("branchId").is_none());
        assert_eq!(
            backend.story_reads.lock().unwrap().as_slice(),
            [("acme.example.test".into(), "acme".into())]
        );

        let response = read_stories(State(state), Path("other".into()), get_request()).await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);
        assert_eq!(backend.story_reads.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn stories_default_backend_fails_closed() {
        #[derive(Default)]
        struct MinimalBackend;
        impl SocialHttpBackend for MinimalBackend {
            fn read<'a>(
                &'a self,
                _request: SocialHttpReadRequest<'a>,
            ) -> SocialHttpFuture<'a, SocialHttpReadReply> {
                Box::pin(async { Err(BusinessError::new(FailureKind::Unavailable, "NO", "no")) })
            }
            fn command<'a>(
                &'a self,
                _request: SocialHttpCommandRequest<'a>,
            ) -> SocialHttpFuture<'a, Receipt> {
                Box::pin(async { Err(BusinessError::new(FailureKind::Unavailable, "NO", "no")) })
            }
        }
        let state = http_state(SocialHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(MinimalBackend),
        });
        let response = read_stories(State(state), Path("acme".into()), get_request()).await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "SOCIAL_STORIES_PORT_UNAVAILABLE");
    }

    #[tokio::test]
    async fn handover_view_returns_projected_view_for_the_bound_holding() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone()));
        let response =
            read_handover_view(State(state.clone()), Path("acme".into()), get_request()).await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["date"], "2026-01-01");
        assert_eq!(value["data"]["ownerKey"], "[\"acme:001\",\"u-1\"]");
        assert_eq!(value["data"]["items"][0]["id"], "task-1");
        assert_eq!(value["data"]["items"][0]["sourceVersion"], 3);
        assert_eq!(value["data"]["items"][0]["sourceKind"], "staff_task");
        assert_eq!(value["data"]["defaultIds"], serde_json::json!(["task-1"]));
        assert_eq!(value["data"]["people"][0]["id"], "u-2");
        assert_eq!(value["data"]["people"][1]["id"], "u-3");
        assert_eq!(value["data"]["unavailable"], false);
        assert_eq!(
            backend.handover_reads.lock().unwrap().as_slice(),
            [("acme.example.test".into(), "acme".into())]
        );

        let response = read_handover_view(State(state), Path("other".into()), get_request()).await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);
        assert_eq!(backend.handover_reads.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn handover_view_default_backend_fails_closed() {
        #[derive(Default)]
        struct MinimalBackend;
        impl SocialHttpBackend for MinimalBackend {
            fn read<'a>(
                &'a self,
                _request: SocialHttpReadRequest<'a>,
            ) -> SocialHttpFuture<'a, SocialHttpReadReply> {
                Box::pin(async { Err(BusinessError::new(FailureKind::Unavailable, "NO", "no")) })
            }
            fn command<'a>(
                &'a self,
                _request: SocialHttpCommandRequest<'a>,
            ) -> SocialHttpFuture<'a, Receipt> {
                Box::pin(async { Err(BusinessError::new(FailureKind::Unavailable, "NO", "no")) })
            }
        }
        let state = http_state(SocialHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(MinimalBackend),
        });
        let response = read_handover_view(State(state), Path("acme".into()), get_request()).await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "SOCIAL_HANDOVER_VIEW_PORT_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn post_detail_returns_single_card_for_the_bound_holding() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone()));
        let response = read_post_detail(
            State(state.clone()),
            Path(("acme".into(), "post-9".into())),
            get_request(),
        )
        .await;
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["id"], "post-9");
        assert_eq!(value["data"]["audienceLabel"], "Everyone in the company");
        assert_eq!(value["data"]["comments"][0]["id"], "comment-1");
        assert_eq!(value["data"]["hasTask"], false);
        assert!(value["data"].get("posts").is_none());
        // betaHandler canonicalDestinationLinks parity: href-like keys are
        // routed, /api/ hrefs and non-href strings are untouched.
        assert_eq!(value["data"]["title"], "/staff-tasks/t1");
        assert_eq!(
            value["data"]["linkedSources"][0]["href"],
            "/projects-routines/tasks/t1/overview"
        );
        assert_eq!(
            value["data"]["linkedSources"][1]["href"],
            "/projects-routines/projects/p9/overview"
        );
        assert_eq!(
            value["data"]["linkedSources"][2]["href"],
            "/api/v1/holdings/acme/beta/home"
        );
        assert_eq!(
            backend.post_detail_reads.lock().unwrap().as_slice(),
            [("acme.example.test".into(), "acme".into(), "post-9".into())]
        );

        let response = read_post_detail(
            State(state),
            Path(("other".into(), "post-9".into())),
            get_request(),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);
        assert_eq!(backend.post_detail_reads.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn post_detail_passes_owner_not_found_through() {
        let backend = Arc::new(FakeBackend::failing(
            FailureKind::NotFound,
            "POST_NOT_FOUND",
        ));
        let state = http_state(make_target(backend));
        let response = read_post_detail(
            State(state),
            Path(("acme".into(), "post-missing".into())),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "POST_NOT_FOUND");
    }

    #[tokio::test]
    async fn post_detail_default_backend_fails_closed() {
        #[derive(Default)]
        struct MinimalBackend;
        impl SocialHttpBackend for MinimalBackend {
            fn read<'a>(
                &'a self,
                _request: SocialHttpReadRequest<'a>,
            ) -> SocialHttpFuture<'a, SocialHttpReadReply> {
                Box::pin(async { Err(BusinessError::new(FailureKind::Unavailable, "NO", "no")) })
            }
            fn command<'a>(
                &'a self,
                _request: SocialHttpCommandRequest<'a>,
            ) -> SocialHttpFuture<'a, Receipt> {
                Box::pin(async { Err(BusinessError::new(FailureKind::Unavailable, "NO", "no")) })
            }
        }
        let state = http_state(SocialHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(MinimalBackend),
        });
        let response = read_post_detail(
            State(state),
            Path(("acme".into(), "post-1".into())),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "SOCIAL_POST_DETAIL_PORT_UNAVAILABLE"
        );
    }

    async fn start_router(backend: Arc<FakeBackend>) -> std::net::SocketAddr {
        let router = social_router(vec![make_target(backend)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn raw_http(addr: std::net::SocketAddr, raw: String) -> String {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn raw_status(resp: &str) -> u16 {
        resp.lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    }

    fn raw_body(resp: &str) -> &str {
        resp.split("\r\n\r\n").nth(1).unwrap_or("")
    }

    fn raw_json(resp: &str) -> Value {
        serde_json::from_str(raw_body(resp)).unwrap()
    }

    fn raw_get(path: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n")
    }

    const BOUNDED_HEADERS: [&str; 4] = [
        "cache-control: private, no-store",
        "referrer-policy: no-referrer",
        "x-content-type-options: nosniff",
        "content-type: application/json",
    ];

    /// TS `URLSearchParams.get` reads the first repeated value; the native
    /// router must answer the same JSON, never axum's plain-text 400.
    #[tokio::test]
    async fn repeated_query_keys_read_the_first_value_like_url_search_params() {
        let backend = Arc::new(FakeBackend::default());
        let addr = start_router(backend.clone()).await;

        let resp = raw_http(
            addr,
            raw_get("/api/v1/holdings/acme/feed?filter=following&filter=bogus"),
        )
        .await;
        assert_eq!(raw_status(&resp), 200, "{resp}");
        let lowered = resp.to_lowercase();
        for header in BOUNDED_HEADERS {
            assert!(lowered.contains(header), "{header} in {resp}");
        }
        assert_eq!(raw_json(&resp)["data"]["items"][0]["id"], "post-1");

        let resp = raw_http(
            addr,
            raw_get("/api/v1/holdings/acme/feed?filter=bogus&filter=following"),
        )
        .await;
        assert_eq!(raw_status(&resp), 422, "{resp}");
        assert_eq!(raw_json(&resp)["error"]["code"], "INVALID_FILTER");

        let resp = raw_http(addr, raw_get("/api/v1/holdings/acme/feed?limit=0&limit=10")).await;
        assert_eq!(raw_status(&resp), 422, "{resp}");
        assert_eq!(raw_json(&resp)["error"]["code"], "SOCIAL_LIMIT_INVALID");

        let resp = raw_http(
            addr,
            raw_get("/api/v1/holdings/acme/page?skipDay=1&skipDay=bogus"),
        )
        .await;
        assert_eq!(raw_status(&resp), 200, "{resp}");
        assert_eq!(
            backend.pages.lock().unwrap().as_slice(),
            [(
                "acme.example.test".into(),
                "acme".into(),
                true,
                false,
                false
            )]
        );

        let resp = raw_http(
            addr,
            raw_get("/api/v1/holdings/acme/feed/post-1/comments?cursor=11:comment-0&cursor=bad"),
        )
        .await;
        assert_eq!(raw_status(&resp), 200, "{resp}");
        assert_eq!(
            backend.comment_cursors.lock().unwrap().as_slice(),
            [Some("11:comment-0".to_string())]
        );

        let resp = raw_http(
            addr,
            format!(
                "HEAD /api/v1/holdings/acme/feed HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 200, "{resp}");
        assert!(raw_body(&resp).is_empty(), "{resp}");
    }

    /// The retained TS transport sends camelCase source-entry params
    /// (`native-social-page.ts`); the router reads the first value of each
    /// and answers the `{data}` envelope, never plain text.
    #[tokio::test]
    async fn source_entry_reads_the_ts_camel_case_query_over_the_router() {
        let backend = Arc::new(FakeBackend::default());
        let addr = start_router(backend.clone()).await;

        let resp = raw_http(
            addr,
            raw_get(
                "/api/v1/holdings/acme/posts/post-1/source-entry?companyId=co-1&assignmentId=as-1&assignmentVersion=3&assignmentVersion=0&ignored=x",
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 200, "{resp}");
        let lowered = resp.to_lowercase();
        for header in BOUNDED_HEADERS {
            assert!(lowered.contains(header), "{header} in {resp}");
        }
        assert_eq!(raw_json(&resp)["data"]["eligible"], true);
        assert_eq!(
            backend.source_entries.lock().unwrap().as_slice(),
            [(
                "acme.example.test".to_string(),
                "co-1".to_string(),
                "as-1".to_string(),
                3
            )]
        );

        let resp = raw_http(
            addr,
            raw_get("/api/v1/holdings/acme/posts/post-1/source-entry?assignmentId=as-1&assignmentVersion=3"),
        )
        .await;
        assert_eq!(raw_status(&resp), 422, "{resp}");
        assert_eq!(
            raw_json(&resp)["error"]["code"],
            "SOCIAL_SOURCE_ENTRY_INVALID"
        );

        let resp = raw_http(
            addr,
            raw_get(
                "/api/v1/holdings/acme/posts/post-1/source-entry?companyId=co-1&assignmentId=as-1&assignmentVersion=fast",
            ),
        )
        .await;
        assert_eq!(raw_status(&resp), 422, "{resp}");
        assert_eq!(
            raw_json(&resp)["error"]["code"],
            "SOCIAL_SOURCE_ENTRY_VERSION_INVALID"
        );
        assert_eq!(backend.source_entries.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn post_detail_is_registered_on_the_social_router() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let backend = Arc::new(FakeBackend::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = social_router(vec![make_target(backend.clone())]).unwrap();
        let task = tokio::spawn(async move {
            erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await
                .unwrap();
        });
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        let request = "GET /api/v1/holdings/acme/posts/post-9 HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n";
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).await.unwrap();
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        assert!(reply.contains("\"id\":\"post-9\""), "{reply}");
        assert_eq!(
            backend.post_detail_reads.lock().unwrap().as_slice(),
            [("acme.example.test".into(), "acme".into(), "post-9".into())]
        );
        task.abort();
    }

    #[tokio::test]
    async fn post_command_dispatches_native_actions_to_the_owner() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone()));
        let origin = Some("https://acme.example.test");
        for payload in [
            r#"{"action":"comment","body":"Reply","parentCommentId":"c1","mentions":[],"ignored":1}"#,
            r#"{"action":"edit","body":"Edited","expectedVersion":2,"mentions":[]}"#,
            r#"{"action":"appreciate","active":true}"#,
            r#"{"action":"follow","active":false}"#,
            r#"{"action":"report","body":"spam"}"#,
            r#"{"action":"retract","expectedVersion":2}"#,
            r#"{"action":"hide"}"#,
        ] {
            let response = post_command(
                State(state.clone()),
                Path(("acme".into(), "post-1".into())),
                post_request(payload, origin, Some("social-key-0007")),
            )
            .await;
            assert_eq!(body(response).await.0, StatusCode::OK);
        }
        let changes: Vec<String> = backend
            .commands
            .lock()
            .unwrap()
            .iter()
            .map(|(_, _, change)| format!("{change:?}"))
            .collect();
        assert!(changes[0].starts_with("PublishComment"), "{}", changes[0]);
        assert!(changes[1].starts_with("EditPost"), "{}", changes[1]);
        assert!(changes[2].starts_with("SetReaction"), "{}", changes[2]);
        assert!(changes[3].starts_with("SetFollow"), "{}", changes[3]);
        assert!(changes[4].starts_with("ReportPost"), "{}", changes[4]);
        assert!(changes[5].starts_with("RetractPost"), "{}", changes[5]);
        assert!(changes[6].starts_with("ModeratePost"), "{}", changes[6]);
        // The comment branch forwards only the picked comment fields.
        assert_eq!(
            backend.command_inputs.lock().unwrap()[0],
            json!({"body":"Reply","parentCommentId":"c1","mentions":[]})
        );
        // The report branch forwards `{reason}` from `body`, not the raw body.
        assert_eq!(
            backend.command_inputs.lock().unwrap()[4],
            json!({"reason":"spam"})
        );
        // A native action without the exact origin never reaches the owner.
        let response = post_command(
            State(state.clone()),
            Path(("acme".into(), "post-1".into())),
            post_request(
                r#"{"action":"hide"}"#,
                Some("https://evil.test"),
                Some("social-key-0007"),
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::FORBIDDEN);
        assert_eq!(backend.commands.lock().unwrap().len(), 7);
    }

    #[tokio::test]
    async fn post_command_fall_through_mirrors_beta_body_order() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone()));
        let origin = Some("https://acme.example.test");
        // No key: the dispatch is skipped and the beta key rule answers.
        let response = post_command(
            State(state.clone()),
            Path(("acme".into(), "post-1".into())),
            post_request(r#"{"action":"comment","body":"Reply"}"#, origin, None),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(value["error"]["message"], "Provide an Idempotency-Key.");
        // Invalid JSON falls through to betaBody's INVALID_JSON.
        let response = post_command(
            State(state.clone()),
            Path(("acme".into(), "post-1".into())),
            post_request("not-json", origin, Some("social-key-0007")),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "INVALID_JSON");
        // Unknown actions fail the beta command schema.
        let response = post_command(
            State(state.clone()),
            Path(("acme".into(), "post-1".into())),
            post_request(r#"{"action":"explode"}"#, origin, Some("social-key-0007")),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "VALIDATION_FAILED");
        // A mismatched present origin is forbidden on the fall-through too.
        let response = post_command(
            State(state.clone()),
            Path(("acme".into(), "post-1".into())),
            post_request(
                r#"{"action":"delete_comment","commentId":"c1","expectedVersion":3}"#,
                Some("https://evil.test"),
                Some("social-key-0007"),
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::FORBIDDEN);
        assert!(backend.commands.lock().unwrap().is_empty());
        // Delete-comment maps to the owner tombstone; origin may be absent.
        let response = post_command(
            State(state.clone()),
            Path(("acme".into(), "post-1".into())),
            post_request(
                r#"{"action":"delete_comment","commentId":"c1","expectedVersion":3}"#,
                None,
                Some("social-key-0007"),
            ),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);
        let commands = backend.commands.lock().unwrap();
        assert!(format!("{:?}", commands[0].2).starts_with("TombstoneComment"));
    }

    #[tokio::test]
    async fn create_story_answers_201_and_validates_the_public_schema() {
        let backend = Arc::new(FakeBackend::default());
        let state = http_state(make_target(backend.clone()));
        let response = create_story(
            State(state.clone()),
            Path("acme".into()),
            post_request(
                r#"{"title":"Launch","body":"Hello"}"#,
                Some("https://acme.example.test"),
                Some("social-key-0009"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(value["data"]["id"], "post-key");
        let response = create_story(
            State(state),
            Path("acme".into()),
            post_request(
                r#"{"title":"Launch","body":"Hello","theme":"neon"}"#,
                Some("https://acme.example.test"),
                Some("social-key-0009"),
            ),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "VALIDATION_FAILED");
        assert_eq!(backend.commands.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn public_post_and_handover_paths_route_on_the_social_router() {
        let backend = Arc::new(FakeBackend::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let router = social_router(vec![make_target(backend.clone())]).unwrap();
        let task = tokio::spawn(async move {
            erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await
                .unwrap();
        });
        async fn raw(address: std::net::SocketAddr, request: &str) -> String {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
            stream.write_all(request.as_bytes()).await.unwrap();
            let mut reply = String::new();
            stream.read_to_string(&mut reply).await.unwrap();
            reply
        }
        // Public post dispatch: comment action reaches the owner.
        let payload = r#"{"action":"comment","body":"Reply","mentions":[]}"#;
        let reply = raw(
            address,
            &format!(
                "POST /api/v1/holdings/acme/posts/post-1 HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: social-key-0010\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            ),
        )
        .await;
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        assert_eq!(backend.commands.lock().unwrap().len(), 1);
        // Public handover view: canonical destination rewriting applies.
        let reply = raw(
            address,
            "GET /api/v1/holdings/acme/handover HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        assert!(
            reply.contains("/projects-routines/tasks/task-1/overview"),
            "{reply}"
        );
        // Public handover publish: a non-UUID key fails before the owner.
        let payload = r#"{"date":"2024-02-29","body":"Handover","recipientIds":["u-1"],"sources":[{"id":"task-1","sourceVersion":4}]}"#;
        let reply = raw(
            address,
            &format!(
                "POST /api/v1/holdings/acme/handover HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: shortkey1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            ),
        )
        .await;
        assert!(reply.starts_with("HTTP/1.1 422"), "{reply}");
        assert!(reply.contains("Provide a valid publish key."), "{reply}");
        assert_eq!(backend.commands.lock().unwrap().len(), 1);
        // A UUID-shaped publish key reaches the owner.
        let reply = raw(
            address,
            &format!(
                "POST /api/v1/holdings/acme/handover HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: 01234567-89ab-cdef-0123-456789abcdef\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            ),
        )
        .await;
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        assert_eq!(backend.commands.lock().unwrap().len(), 2);
        task.abort();
    }
}
