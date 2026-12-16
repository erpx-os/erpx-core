//! Owner-local Front catch-all executors for the collaboration legs (S5):
//! `social_save_draft`/`social_publish_draft` (P5), `social_create_comment`
//! (P6), `social_post_action` (P7), `social_publish_handover` (P8), the
//! retained TS-fallback collab halves of `pms_home_write` (P10/P11), and
//! the `pms_home_read` collab legs `postView` (G10), `postComments` (G11),
//! the readable-post scope assert, home feed posts (G9) and text
//! suggestions (G13, delivered in `social_text_suggestions`).
//!
//! These bind the existing [`SocialHttpBackend`] command/read ports and
//! the [`SuggestionSources`] application port exactly as the bare
//! `/holdings/{slug}/feed/...` routes do, decoding bodies with the same
//! `social_http_wire` decoders those routes use. Composition (lead S0)
//! adapts the work-projection `FrontCatchAllBackend::social_*` ports to
//! [`SocialFrontExecutor`]/[`SocialHttpFrontExecutor`] and supplies the
//! verified Front request's host/holding/headers; the ingress already
//! applied the origin gate, the Front actor resolution and the
//! idempotency-key presence rule, and it derives the publish key as
//! `key + "-publish"` before calling `social_publish_draft` (mirrored
//! here by [`front_publish`]/[`publish_key`] for direct binds). This
//! module mints no session, scope, actor or permission.
use crate::adapters::social_http::{
    SocialCommentsData, SocialHttpBackend, SocialHttpCommandRequest, SocialHttpCommentsRequest,
    SocialHttpPageRequest, SocialHttpPostDetailRequest,
};
use crate::adapters::social_http_wire::{
    DecodedSocialCommand, decode_public_post_action, decode_social_command,
};
use crate::application::social_text_suggestions::{SuggestionSources, text_suggestions};
use crate::domain::social::{FeedCursor, Receipt};
use crate::domain::social_text_suggestions::{Suggestion, SuggestionActor};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use std::{future::Future, pin::Pin, sync::Arc};

pub type SocialFrontFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Verified transport facts for one Front social invocation, supplied by
/// composition from the matched ingress request: `host`/`headers` are the
/// registered Holding target and the request headers (composition's
/// `SocialHttpBackend` impl resolves the Account session/proof and scope
/// from them exactly as on the bare feed routes).
pub struct FrontSocialContext<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Retained comment page size (`postComments` limit 20 in TS).
pub const COMMENTS_PAGE_LIMIT: usize = 20;

/// The publish-leg key derivation (`key + "-publish"`, retained handler
/// and TS `pmsHomeWrite` alike).
pub fn publish_key(key: &str) -> String {
    format!("{key}-publish")
}

fn post_scope_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "POST_NOT_FOUND",
        "This conversation is unavailable in this workspace.",
    )
}

fn internal_error() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "INTERNAL_ERROR",
        "The request could not be completed.",
    )
}

/// Receipt reply shape of the bare feed command routes (`{id, version,
/// status}`); the front ingress returns it verbatim as `data`.
fn receipt_value(receipt: Receipt) -> Value {
    json!({
        "id": receipt.id,
        "version": receipt.version,
        "status": receipt.status,
    })
}

async fn run_command(
    backend: &dyn SocialHttpBackend,
    context: &FrontSocialContext<'_>,
    decoded: DecodedSocialCommand,
    key: &str,
) -> Result<Value, BusinessError> {
    let receipt = backend
        .command(SocialHttpCommandRequest {
            host: context.host,
            holding_slug: context.holding_slug,
            headers: context.headers,
            change: decoded.change,
            input: decoded.input,
            ordered_input: None,
            key: CommandKey::new(key)?,
        })
        .await?;
    Ok(receipt_value(receipt))
}

/// G10: one readable post card (`postView`), via the bare post-detail port.
pub async fn front_post_view(
    backend: &dyn SocialHttpBackend,
    context: &FrontSocialContext<'_>,
    post_id: &str,
) -> Result<Value, BusinessError> {
    backend
        .post_detail(SocialHttpPostDetailRequest {
            host: context.host,
            holding_slug: context.holding_slug,
            headers: context.headers,
            post_id,
        })
        .await
}

/// Retained `assertPostScope` (PMS home-api): the post must be readable
/// and inside the actor's branch/department when both sides carry one.
/// Readability itself is the bound backend's post-detail answer (404
/// `POST_NOT_FOUND` from the owner when unreadable); the branch/
/// department compare runs over the card's snake_case columns.
pub async fn front_assert_post_scope(
    backend: &dyn SocialHttpBackend,
    context: &FrontSocialContext<'_>,
    post_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<(), BusinessError> {
    let card = front_post_view(backend, context, post_id).await?;
    let post_branch = card.get("branch_id").and_then(Value::as_str);
    let post_department = card.get("department_id").and_then(Value::as_str);
    if branch_id.is_some_and(|actor| post_branch.is_some_and(|post| post != actor))
        || department_id.is_some_and(|actor| post_department.is_some_and(|post| post != actor))
    {
        return Err(post_scope_not_found());
    }
    Ok(())
}

/// G11: one descending comment page (`postComments`, limit 20) with the
/// TS `commentView` mapping: `mentions` already parsed by the row, and
/// `rich_content` renamed to the camelCase `richContent` (null when the
/// comment carries no rich document). Cursor decoding keeps the bare
/// comments route's `INVALID_CURSOR` surface.
pub async fn front_post_comments(
    backend: &dyn SocialHttpBackend,
    context: &FrontSocialContext<'_>,
    post_id: &str,
    cursor: Option<&str>,
) -> Result<Value, BusinessError> {
    let cursor = cursor.map(FeedCursor::decode).transpose()?;
    let page: SocialCommentsData = backend
        .comments_page(SocialHttpCommentsRequest {
            host: context.host,
            holding_slug: context.holding_slug,
            headers: context.headers,
            post_id,
            cursor,
            limit: COMMENTS_PAGE_LIMIT,
        })
        .await?;
    let mut items = Vec::with_capacity(page.items.len());
    for row in &page.items {
        let mut item = serde_json::to_value(row).map_err(|_| internal_error())?;
        if let Some(map) = item.as_object_mut() {
            let rich = map.remove("rich_content").unwrap_or(Value::Null);
            map.insert("richContent".to_owned(), rich);
        }
        items.push(item);
    }
    Ok(json!({
        "items": items,
        "nextCursor": page.next_cursor,
        "hasMore": page.has_more,
    }))
}

/// G9 feed leg: the retained `homePosts` first page as full post cards,
/// via the bare aggregate page port's `posts` (its first-page selection
/// is the same 8-card conversations read). The before/property/purpose
/// filters of the TS home read are not expressible on the current page
/// port; see the S5 report waiver.
pub async fn front_home_posts(
    backend: &dyn SocialHttpBackend,
    context: &FrontSocialContext<'_>,
) -> Result<Value, BusinessError> {
    let page = backend
        .page(SocialHttpPageRequest {
            host: context.host,
            holding_slug: context.holding_slug,
            headers: context.headers,
            post_id: None,
            tag: None,
            skip_day: true,
            skip_milestones: true,
            source_only: false,
        })
        .await?;
    Ok(Value::Array(page.posts))
}

/// P5: save a post draft (`social.draft.save`); the reply carries the
/// draft `id`/`version` fields the ingress publish leg reads.
pub async fn front_save_draft(
    backend: &dyn SocialHttpBackend,
    context: &FrontSocialContext<'_>,
    input: Value,
    key: &str,
) -> Result<Value, BusinessError> {
    let decoded = decode_social_command("social.draft.save", None, None, &input)?;
    run_command(backend, context, decoded, key).await
}

/// Update one draft (`social.draft.save` with the draft id from the path).
pub async fn front_update_draft(
    backend: &dyn SocialHttpBackend,
    context: &FrontSocialContext<'_>,
    draft_id: &str,
    input: Value,
    key: &str,
) -> Result<Value, BusinessError> {
    let decoded = decode_social_command("social.draft.save", Some(draft_id), None, &input)?;
    run_command(backend, context, decoded, key).await
}

/// P5 publish half: publish one saved draft. `key` is the publish key
/// (the ingress/combined [`front_publish`] derives it as
/// `key + "-publish"`).
pub async fn front_publish_draft(
    backend: &dyn SocialHttpBackend,
    context: &FrontSocialContext<'_>,
    draft_id: &str,
    version: i64,
    key: &str,
) -> Result<Value, BusinessError> {
    let input = json!({"version": version});
    let decoded = decode_social_command("social.draft.publish", Some(draft_id), None, &input)?;
    run_command(backend, context, decoded, key).await
}

/// Combined front publish (P5/P10): save the draft under `key`, then
/// publish it under [`publish_key`]. A saved reply without readable
/// `id`/`version` fails closed exactly like the ingress publish leg.
pub async fn front_publish(
    backend: &dyn SocialHttpBackend,
    context: &FrontSocialContext<'_>,
    input: Value,
    key: &str,
) -> Result<Value, BusinessError> {
    let saved = front_save_draft(backend, context, input, key).await?;
    let draft_id = saved
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(internal_error)?;
    let version = saved
        .get("version")
        .and_then(Value::as_i64)
        .ok_or_else(internal_error)?;
    let derived = publish_key(key);
    front_publish_draft(backend, context, draft_id, version, &derived).await
}

/// P6: create a comment; the input is the retained `{body,
/// parentCommentId, mentions}` picked by the public comment decoder.
pub async fn front_create_comment(
    backend: &dyn SocialHttpBackend,
    context: &FrontSocialContext<'_>,
    post_id: &str,
    input: Value,
    key: &str,
) -> Result<Value, BusinessError> {
    let decoded = decode_public_post_action("comment", post_id, &input)?;
    run_command(backend, context, decoded, key).await
}

/// P7/P11: one post action. `input.action` selects the public decoder
/// arm (`comment`, `appreciate`, `follow`, `edit`, `retract`, plus the
/// native-only `hide`/`report` the bare feed actions route accepts);
/// any other action fails closed in the decoder before the backend runs.
pub async fn front_post_action(
    backend: &dyn SocialHttpBackend,
    context: &FrontSocialContext<'_>,
    post_id: &str,
    input: Value,
    key: &str,
) -> Result<Value, BusinessError> {
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let decoded = decode_public_post_action(&action, post_id, &input)?;
    run_command(backend, context, decoded, key).await
}

/// P8: publish a handover post (`social.handover.publish`).
pub async fn front_publish_handover(
    backend: &dyn SocialHttpBackend,
    context: &FrontSocialContext<'_>,
    input: Value,
    key: &str,
) -> Result<Value, BusinessError> {
    let decoded = decode_social_command("social.handover.publish", None, None, &input)?;
    run_command(backend, context, decoded, key).await
}

/// Dyn-safe suggestion source (the [`SuggestionSources`] port is RPITIT,
/// so composition binds it through this boxable mirror).
pub trait FrontSuggestions: Send + Sync {
    fn text_suggestions<'a>(
        &'a self,
        actor: &'a SuggestionActor,
        trigger: &'a str,
        q: &'a str,
        cookie: Option<&'a str>,
        now_ms: i64,
    ) -> SocialFrontFuture<'a, Vec<Suggestion>>;
}

impl<S: SuggestionSources + Send + Sync> FrontSuggestions for S {
    fn text_suggestions<'a>(
        &'a self,
        actor: &'a SuggestionActor,
        trigger: &'a str,
        q: &'a str,
        cookie: Option<&'a str>,
        now_ms: i64,
    ) -> SocialFrontFuture<'a, Vec<Suggestion>> {
        Box::pin(async move { text_suggestions(self, actor, trigger, q, cookie, now_ms).await })
    }
}

/// G13 front reply: suggestions serialized with the TS wire casing
/// (`targetId`, not the typed `target_id`).
pub fn suggestions_value(suggestions: &[Suggestion]) -> Value {
    Value::Array(
        suggestions
            .iter()
            .map(|s| {
                json!({
                    "kind": serde_json::to_value(s.kind).unwrap_or(Value::Null),
                    "targetId": s.target_id,
                    "label": s.label,
                    "detail": s.detail,
                })
            })
            .collect(),
    )
}

/// G13: text suggestions for an already-authorized Front actor.
pub async fn front_text_suggestions<S: SuggestionSources>(
    sources: &S,
    actor: &SuggestionActor,
    trigger: &str,
    q: &str,
    cookie: Option<&str>,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    let suggestions = text_suggestions(sources, actor, trigger, q, cookie, now_ms).await?;
    Ok(suggestions_value(&suggestions))
}

/// Mirror of the work-projection social ports plus the `pms_home_read` /
/// `pms_home_write` collab legs, for lead S0 composition binding.
pub trait SocialFrontExecutor: Send + Sync {
    /// A bound executor exists only when the collab backend is bound, so
    /// the ingress `social_available` gate is true and the P9
    /// unavailable-handover branch is unreachable on Front.
    fn social_available(&self) -> bool {
        true
    }
    fn post_view<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        post_id: &'a str,
    ) -> SocialFrontFuture<'a, Value>;
    fn assert_post_scope<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        post_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> SocialFrontFuture<'a, ()>;
    fn post_comments<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        post_id: &'a str,
        cursor: Option<&'a str>,
    ) -> SocialFrontFuture<'a, Value>;
    fn home_posts<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
    ) -> SocialFrontFuture<'a, Value>;
    fn text_suggestions<'a>(
        &'a self,
        actor: &'a SuggestionActor,
        trigger: &'a str,
        q: &'a str,
        cookie: Option<&'a str>,
        now_ms: i64,
    ) -> SocialFrontFuture<'a, Value>;
    fn save_draft<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        input: Value,
        key: &'a str,
    ) -> SocialFrontFuture<'a, Value>;
    fn publish_draft<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        draft_id: &'a str,
        version: i64,
        key: &'a str,
    ) -> SocialFrontFuture<'a, Value>;
    fn create_comment<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        post_id: &'a str,
        input: Value,
        key: &'a str,
    ) -> SocialFrontFuture<'a, Value>;
    fn post_action<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        post_id: &'a str,
        input: Value,
        key: &'a str,
    ) -> SocialFrontFuture<'a, Value>;
    fn publish_handover<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        input: Value,
        key: &'a str,
    ) -> SocialFrontFuture<'a, Value>;
}

/// [`SocialFrontExecutor`] over the bound bare-route backend and the
/// suggestion sources. Free fns above carry the same shapes with
/// `&dyn SocialHttpBackend` first.
pub struct SocialHttpFrontExecutor {
    backend: Arc<dyn SocialHttpBackend>,
    suggestions: Arc<dyn FrontSuggestions>,
}

impl SocialHttpFrontExecutor {
    pub fn new(
        backend: Arc<dyn SocialHttpBackend>,
        suggestions: Arc<dyn FrontSuggestions>,
    ) -> Self {
        Self {
            backend,
            suggestions,
        }
    }
}

impl SocialFrontExecutor for SocialHttpFrontExecutor {
    fn post_view<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        post_id: &'a str,
    ) -> SocialFrontFuture<'a, Value> {
        Box::pin(async move { front_post_view(self.backend.as_ref(), context, post_id).await })
    }

    fn assert_post_scope<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        post_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> SocialFrontFuture<'a, ()> {
        Box::pin(async move {
            front_assert_post_scope(
                self.backend.as_ref(),
                context,
                post_id,
                branch_id,
                department_id,
            )
            .await
        })
    }

    fn post_comments<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        post_id: &'a str,
        cursor: Option<&'a str>,
    ) -> SocialFrontFuture<'a, Value> {
        Box::pin(async move {
            front_post_comments(self.backend.as_ref(), context, post_id, cursor).await
        })
    }

    fn home_posts<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
    ) -> SocialFrontFuture<'a, Value> {
        Box::pin(async move { front_home_posts(self.backend.as_ref(), context).await })
    }

    fn text_suggestions<'a>(
        &'a self,
        actor: &'a SuggestionActor,
        trigger: &'a str,
        q: &'a str,
        cookie: Option<&'a str>,
        now_ms: i64,
    ) -> SocialFrontFuture<'a, Value> {
        Box::pin(async move {
            let suggestions = self
                .suggestions
                .text_suggestions(actor, trigger, q, cookie, now_ms)
                .await?;
            Ok(suggestions_value(&suggestions))
        })
    }

    fn save_draft<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        input: Value,
        key: &'a str,
    ) -> SocialFrontFuture<'a, Value> {
        Box::pin(async move { front_save_draft(self.backend.as_ref(), context, input, key).await })
    }

    fn publish_draft<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        draft_id: &'a str,
        version: i64,
        key: &'a str,
    ) -> SocialFrontFuture<'a, Value> {
        Box::pin(async move {
            front_publish_draft(self.backend.as_ref(), context, draft_id, version, key).await
        })
    }

    fn create_comment<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        post_id: &'a str,
        input: Value,
        key: &'a str,
    ) -> SocialFrontFuture<'a, Value> {
        Box::pin(async move {
            front_create_comment(self.backend.as_ref(), context, post_id, input, key).await
        })
    }

    fn post_action<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        post_id: &'a str,
        input: Value,
        key: &'a str,
    ) -> SocialFrontFuture<'a, Value> {
        Box::pin(async move {
            front_post_action(self.backend.as_ref(), context, post_id, input, key).await
        })
    }

    fn publish_handover<'a>(
        &'a self,
        context: &'a FrontSocialContext<'a>,
        input: Value,
        key: &'a str,
    ) -> SocialFrontFuture<'a, Value> {
        Box::pin(
            async move { front_publish_handover(self.backend.as_ref(), context, input, key).await },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::social::CommentPageRow;
    use crate::adapters::social_http::{
        SocialHttpFuture, SocialHttpReadReply, SocialHttpReadRequest, SocialHttpRevisionsRequest,
        SocialHttpSourceEntryRequest, SocialHttpStoriesRequest, SocialPageData,
        SocialSourceEntryData,
    };
    use crate::application::social_text_suggestions::SuggestionPrincipal;
    use crate::domain::social::Change;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        commands: Mutex<Vec<(String, Change, String)>>,
        post_detail: Mutex<Vec<String>>,
        comments: Mutex<Vec<(String, Option<String>, usize)>>,
        fail: Option<BusinessError>,
        card_branch: Option<String>,
        card_department: Option<String>,
    }

    impl Fake {
        fn new() -> Self {
            Self::default()
        }
        fn failing(code: &'static str) -> Self {
            Self {
                fail: Some(BusinessError::invalid(code, "nope")),
                ..Self::default()
            }
        }
    }

    impl SocialHttpBackend for Fake {
        fn read<'a>(
            &'a self,
            _request: SocialHttpReadRequest<'a>,
        ) -> SocialHttpFuture<'a, SocialHttpReadReply> {
            Box::pin(async move {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "UNUSED",
                    "unused",
                ))
            })
        }

        fn command<'a>(
            &'a self,
            request: SocialHttpCommandRequest<'a>,
        ) -> SocialHttpFuture<'a, Receipt> {
            self.commands.lock().unwrap().push((
                request.key.as_str().to_owned(),
                request.change.clone(),
                format!("{:?}", request.input),
            ));
            let failed = self.fail.clone();
            Box::pin(async move {
                if let Some(error) = failed {
                    return Err(error);
                }
                Ok(Receipt {
                    id: "rec-1".into(),
                    version: 2,
                    status: "published",
                })
            })
        }

        fn post_detail<'a>(
            &'a self,
            request: SocialHttpPostDetailRequest<'a>,
        ) -> SocialHttpFuture<'a, Value> {
            self.post_detail
                .lock()
                .unwrap()
                .push(request.post_id.into());
            let (branch, department) = (self.card_branch.clone(), self.card_department.clone());
            Box::pin(async move {
                Ok(json!({
                    "id": "post-1",
                    "branch_id": branch,
                    "department_id": department,
                }))
            })
        }

        fn comments_page<'a>(
            &'a self,
            request: SocialHttpCommentsRequest<'a>,
        ) -> SocialHttpFuture<'a, SocialCommentsData> {
            self.comments.lock().unwrap().push((
                request.post_id.into(),
                request.cursor.as_ref().map(|c| c.encode()),
                request.limit,
            ));
            Box::pin(async move {
                Ok(SocialCommentsData {
                    items: vec![CommentPageRow {
                        id: "c1".into(),
                        post_id: "post-1".into(),
                        body: "hi".into(),
                        author_id: "u1".into(),
                        author_name: "Ada".into(),
                        created_at: 5,
                        mentions_json: "[]".into(),
                        rich_content_json: None,
                        author_kind: "person".into(),
                        parent_comment_id: None,
                        parent_author_name: None,
                        mentions: json!([]),
                        rich_content: None,
                    }],
                    next_cursor: None,
                    has_more: false,
                })
            })
        }

        fn page<'a>(
            &'a self,
            _request: SocialHttpPageRequest<'a>,
        ) -> SocialHttpFuture<'a, SocialPageData> {
            Box::pin(async move {
                Ok(SocialPageData {
                    posts: vec![json!({"id": "post-1"})],
                    milestones: vec![],
                    options: crate::adapters::social_http::SocialAudienceOptionsData {
                        branches: vec![],
                        audiences: vec![],
                        projects: vec![],
                    },
                    source_only: false,
                    moderate: false,
                    presentation: None,
                    initial_day: None,
                    post: None,
                })
            })
        }

        fn revisions<'a>(
            &'a self,
            _request: SocialHttpRevisionsRequest<'a>,
        ) -> SocialHttpFuture<'a, Vec<crate::adapters::social::RevisionRow>> {
            Box::pin(async move { Ok(vec![]) })
        }

        fn stories<'a>(
            &'a self,
            _request: SocialHttpStoriesRequest<'a>,
        ) -> SocialHttpFuture<'a, Vec<crate::adapters::social::StoryRow>> {
            Box::pin(async move { Ok(vec![]) })
        }

        fn source_entry<'a>(
            &'a self,
            _request: SocialHttpSourceEntryRequest<'a>,
        ) -> SocialHttpFuture<'a, SocialSourceEntryData> {
            Box::pin(async move { Ok(SocialSourceEntryData { eligible: true }) })
        }
    }

    fn context(headers: &HeaderMap) -> FrontSocialContext<'_> {
        FrontSocialContext {
            host: "acme.jesadakorn.com",
            holding_slug: "acme",
            headers,
        }
    }

    #[tokio::test]
    async fn publish_derives_publish_key_and_chains_save() {
        let fake = Fake::new();
        let headers = HeaderMap::new();
        let out = front_publish(
            &fake,
            &context(&headers),
            json!({"body": "hello", "audience": {"kind": "company"}}),
            "front-key-0001",
        )
        .await
        .unwrap();
        assert_eq!(
            out,
            json!({"id": "rec-1", "version": 2, "status": "published"})
        );
        let calls = fake.commands.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "front-key-0001");
        assert!(matches!(calls[0].1, Change::SavePostDraft { .. }));
        assert_eq!(calls[1].0, "front-key-0001-publish");
        assert!(matches!(calls[1].1, Change::PublishDraft { .. }));
        assert_eq!(publish_key("abc"), "abc-publish");
    }

    #[tokio::test]
    async fn comment_action_and_handover_decode_to_owner_changes() {
        let fake = Fake::new();
        let headers = HeaderMap::new();
        let ctx = context(&headers);
        front_create_comment(
            &fake,
            &ctx,
            "post-1",
            json!({"body": "reply", "parentCommentId": null, "mentions": []}),
            "front-key-0002",
        )
        .await
        .unwrap();
        front_post_action(
            &fake,
            &ctx,
            "post-1",
            json!({"action": "appreciate", "active": true}),
            "front-key-0003",
        )
        .await
        .unwrap();
        front_publish_handover(
            &fake,
            &ctx,
            json!({
                "date": "2026-11-04",
                "body": "shift notes",
                "recipientIds": ["u2"],
                "sources": [{"kind": "pms_record", "id": "task-1", "sourceVersion": 3}],
            }),
            "front-key-0004",
        )
        .await
        .unwrap();
        let calls = fake.commands.lock().unwrap();
        assert!(matches!(calls[0].1, Change::PublishComment { .. }));
        assert!(matches!(
            calls[1].1,
            Change::SetReaction { active: true, .. }
        ));
        assert!(matches!(calls[2].1, Change::PublishHandoverPost { .. }));
    }

    #[tokio::test]
    async fn unknown_action_and_bad_key_fail_before_backend() {
        let fake = Fake::new();
        let headers = HeaderMap::new();
        let ctx = context(&headers);
        let err = front_post_action(
            &fake,
            &ctx,
            "post-1",
            json!({"action": "explode"}),
            "front-key-0005",
        )
        .await
        .unwrap_err();
        assert!(err.code.starts_with("SOCIAL_") || err.code == "INVALID_INPUT");
        let err = front_save_draft(&fake, &ctx, json!({"body": "x"}), "short")
            .await
            .unwrap_err();
        assert_eq!(err.code, "COMMAND_KEY_REQUIRED");
        assert!(fake.commands.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn post_scope_compares_branch_and_department() {
        let mut fake = Fake::new();
        fake.card_branch = Some("branch-9".into());
        let headers = HeaderMap::new();
        let ctx = context(&headers);
        let err = front_assert_post_scope(&fake, &ctx, "post-1", Some("branch-1"), None)
            .await
            .unwrap_err();
        assert_eq!(err.code, "POST_NOT_FOUND");
        assert_eq!(
            err.message,
            "This conversation is unavailable in this workspace."
        );
        // Same branch, or actor without branch scope, passes.
        front_assert_post_scope(&fake, &ctx, "post-1", Some("branch-9"), None)
            .await
            .unwrap();
        front_assert_post_scope(&fake, &ctx, "post-1", None, None)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn comments_map_rich_content_and_use_limit_twenty() {
        let fake = Fake::new();
        let headers = HeaderMap::new();
        let out = front_post_comments(&fake, &context(&headers), "post-1", Some("42:c0"))
            .await
            .unwrap();
        assert_eq!(out["items"][0]["richContent"], Value::Null);
        assert_eq!(out["items"][0]["mentions"], json!([]));
        assert!(out["items"][0].get("rich_content").is_none());
        assert_eq!(out["nextCursor"], Value::Null);
        assert_eq!(out["hasMore"], false);
        let calls = fake.comments.lock().unwrap();
        assert_eq!(calls[0].2, 20);
        assert_eq!(calls[0].1.as_deref(), Some("42:c0"));
        let err = front_post_comments(&fake, &context(&headers), "post-1", Some("bogus"))
            .await
            .unwrap_err();
        assert_eq!(err.code, "INVALID_CURSOR");
    }

    struct MockSuggestions;

    impl SuggestionSources for MockSuggestions {
        async fn tag_suggestions(
            &self,
            _pattern: &str,
            _company_id: &str,
            _user_id: &str,
            _now_ms: i64,
        ) -> Result<Vec<String>, BusinessError> {
            Ok(vec!["alpha".into()])
        }
        async fn mention_account_ids(
            &self,
            _company_id: &str,
            _now_ms: i64,
        ) -> Result<Vec<String>, BusinessError> {
            Ok(vec![])
        }
        async fn mention_principals(
            &self,
            _ids: &[String],
        ) -> Result<Vec<SuggestionPrincipal>, BusinessError> {
            Ok(vec![])
        }
        async fn assistant_name(&self, _company_id: &str) -> Result<Option<String>, BusinessError> {
            Ok(None)
        }
        async fn search_references(
            &self,
            _query: &str,
            _cookie: Option<&str>,
        ) -> Result<Vec<crate::application::social_text_suggestions::SearchHit>, BusinessError>
        {
            Ok(vec![])
        }
    }

    #[tokio::test]
    async fn suggestions_use_camel_case_target_id() {
        let actor = SuggestionActor {
            company_id: "c1".into(),
            user_id: "u1".into(),
        };
        let out = front_text_suggestions(&MockSuggestions, &actor, "#", "al", None, 1)
            .await
            .unwrap();
        assert_eq!(out[0]["targetId"], "alpha");
        assert_eq!(out[0]["kind"], "tag");
        assert!(out[0].get("target_id").is_none());
    }

    #[tokio::test]
    async fn executor_reports_social_available() {
        let executor = SocialHttpFrontExecutor::new(
            Arc::new(Fake::new()),
            Arc::new(MockSuggestions) as Arc<dyn FrontSuggestions>,
        );
        assert!(executor.social_available());
        let headers = HeaderMap::new();
        let view = executor
            .post_view(
                &FrontSocialContext {
                    host: "acme.jesadakorn.com",
                    holding_slug: "acme",
                    headers: &headers,
                },
                "post-1",
            )
            .await
            .unwrap();
        assert_eq!(view["id"], "post-1");
        let _ = Fake::failing("X");
    }
}
