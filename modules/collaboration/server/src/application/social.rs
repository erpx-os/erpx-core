//! Social command sequencing on one caller-owned owner unit.
//!
//! Composition supplies current membership/module/purchase authority and the
//! exact readable person/record targets. This module never opens, commits or
//! retries a transaction and never invents an access result or mention label.
use crate::domain::social::{
    Change, CommentSnapshot, CommentState, ContentBlock, ContentFacts, DraftSnapshot,
    FollowTarget, HandoverAuthority, HandoverSource, MAX_COMMENT_BODY, MAX_DRAFT_BODY,
    MAX_DRAFT_PARTICIPANTS, MAX_POST_BODY, MAX_REPORT_REASON, Mention, MentionInput,
    MentionKind, OwnerPlan, PostSnapshot, PostSource, Receipt, SocialActor, comment_not_found,
    draft_not_found, normalize_tags, parse_post_content, plan_receipt, post_not_found,
    post_tags, require_audience, require_comment_edit, require_comment_removal,
    require_content_matches, require_published_post, text, utf16_len,
    validate_expected_version, content_changed, validate_mentions, validate_post_sources,
    STORED_VERSION,
};
use crate::domain::social_rich_content::validate_rich_content;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::future::Future;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Access {
    Read,
    Write,
}

pub trait SocialUnit: Send {
    type Error: From<BusinessError> + Send;
    fn authorize(
        &mut self,
        access: Access,
    ) -> impl Future<Output = Result<SocialActor, Self::Error>> + Send;
    fn replay(
        &mut self,
        change: &Change,
    ) -> impl Future<Output = Result<Option<Receipt>, Self::Error>> + Send;
    fn post(&mut self, id: &str) -> impl Future<Output = Result<PostSnapshot, Self::Error>> + Send;
    fn comment(
        &mut self,
        id: &str,
        post_id: &str,
    ) -> impl Future<Output = Result<CommentSnapshot, Self::Error>> + Send;
    /// Resolve the current author's retained draft for update/publish.
    fn draft(
        &mut self,
        id: &str,
    ) -> impl Future<Output = Result<Option<DraftSnapshot>, Self::Error>> + Send;
    /// Resolve a current Company-readable person; composition supplies the label.
    fn resolve_person(
        &mut self,
        id: &str,
    ) -> impl Future<Output = Result<Option<String>, Self::Error>> + Send;
    /// Resolve a current readable record through its owning port, never SQL here.
    fn resolve_record(
        &mut self,
        module: &str,
        id: &str,
    ) -> impl Future<Output = Result<Option<String>, Self::Error>> + Send;
    /// Stage the exact owner rows; every failure must roll back the caller unit.
    fn apply(
        &mut self,
        actor: &SocialActor,
        key: &CommandKey,
        plan: OwnerPlan,
    ) -> impl Future<Output = Result<Receipt, Self::Error>> + Send;
    fn flush_deferred(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send;
    /// Resolve current Operations/PMS authority for one handover publish on the
    /// caller's unit: Bangkok date, exact source versions and recipient
    /// eligibility/access. Stored by the unit and rechecked after staging.
    fn handover_authority(
        &mut self,
        date: &str,
        recipient_ids: &[String],
        sources: &[HandoverSource],
    ) -> impl Future<Output = Result<HandoverAuthority, Self::Error>> + Send;
    /// Revalidate selected IAM/purchase and every retained owner row.
    fn require_unit_current(&mut self) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

fn invalid() -> BusinessError {
    BusinessError::invalid("SOCIAL_INPUT_INVALID", "Provide a valid collaboration value.")
}

fn conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "VERSION_CONFLICT",
        "Refresh the conversation before saving or removing this comment.",
    )
}

fn rich_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "RICH_CONTENT_INVALID",
        "Rich text and mentions differ from the message.",
    )
}

fn rich_required(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, "RICH_CONTENT_REQUIRED", message)
}

fn body_required() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "POST_BODY_REQUIRED",
        "Add a message before publishing.",
    )
}

/// Re-derive retained rich facts and require exact agreement with the plain
/// body, resolved mentions and (when present) ordered content images.
fn checked_rich(
    json: &str,
    body: &str,
    resolved: &[Mention],
    content: Option<&ContentFacts>,
    strict_images: bool,
) -> Result<(), BusinessError> {
    let value: serde_json::Value = serde_json::from_str(json).map_err(|_| rich_invalid())?;
    let facts = validate_rich_content(&value, 30_000)?;
    if facts.body != body {
        return Err(rich_invalid());
    }
    let derived: Vec<(&str, &str, &str)> = facts
        .mentions
        .iter()
        .map(|mention| {
            (
                mention.kind.as_str(),
                mention.target_id.as_str(),
                mention.label.as_str(),
            )
        })
        .collect();
    let current: Vec<(&str, &str, &str)> = resolved
        .iter()
        .map(|mention| {
            (
                mention.kind.as_str(),
                mention.target_id.as_str(),
                mention.label.as_str(),
            )
        })
        .collect();
    if derived != current {
        return Err(rich_invalid());
    }
    if let Some(content) = content {
        let blocks = value
            .get("blocks")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(rich_invalid)?;
        if blocks.len() != content.blocks.len() {
            return Err(rich_invalid());
        }
        for (block, expected) in blocks.iter().zip(&content.blocks) {
            let kind = block.get("type").and_then(serde_json::Value::as_str);
            match expected {
                ContentBlock::Text if kind == Some("text") => {}
                ContentBlock::Image(index) if kind == Some("image") => {
                    let image = &content.images[*index];
                    let text = |key: &str| block.get(key).and_then(serde_json::Value::as_str);
                    let attachment = match block.get("attachmentId") {
                        Some(serde_json::Value::Null) | None => None,
                        Some(value) => Some(value.as_str().ok_or_else(rich_invalid)?),
                    };
                    let width = block
                        .get("width")
                        .and_then(serde_json::Value::as_f64)
                        .map(|value| value as i64);
                    if text("slotId") != Some(image.slot_id.as_str())
                        || attachment != image.attachment_id.as_deref()
                        || width != image.width
                        || (strict_images
                            && (text("name") != Some(image.name.as_str())
                                || text("alt") != image.alt.as_deref()))
                    {
                        return Err(rich_invalid());
                    }
                }
                _ => return Err(rich_invalid()),
            }
        }
    }
    Ok(())
}

/// Re-resolve retained draft mentions against current Company people/records;
/// a vanished target fails publication exactly as a fresh mention would.
async fn revalidate_mentions<P: SocialUnit>(
    p: &mut P,
    stored: &[Mention],
) -> Result<Vec<Mention>, P::Error> {
    let mut resolved = Vec::with_capacity(stored.len());
    for mention in stored {
        let label = match mention.kind {
            MentionKind::Person => p.resolve_person(&mention.target_id).await?,
            MentionKind::Record => {
                let (module, id) = mention.target_id.split_once('/').ok_or_else(invalid)?;
                if module.is_empty() || id.is_empty() {
                    return Err(invalid().into());
                }
                p.resolve_record(module, id).await?
            }
        }
        .filter(|label| !label.is_empty())
        .ok_or_else(mention_missing)?;
        resolved.push(Mention {
            kind: mention.kind,
            target_id: mention.target_id.clone(),
            label,
        });
    }
    Ok(resolved)
}

fn mention_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MENTION_TARGET_NOT_FOUND",
        "That person or record is not available in this Company.",
    )
}

async fn mentions<P: SocialUnit>(
    p: &mut P,
    inputs: &[MentionInput],
) -> Result<Vec<Mention>, P::Error> {
    let inputs = validate_mentions(inputs)?;
    let mut resolved = Vec::with_capacity(inputs.len());
    for mention in inputs {
        match mention.kind {
            MentionKind::Person => {
                let label = p
                    .resolve_person(&mention.target_id)
                    .await?
                    .filter(|label| !label.is_empty())
                    .ok_or_else(mention_missing)?;
                resolved.push(Mention {
                    kind: MentionKind::Person,
                    target_id: mention.target_id,
                    label,
                });
            }
            MentionKind::Record => {
                let (module, id) = mention.target_id.split_once('/').ok_or_else(invalid)?;
                if module.is_empty() || id.is_empty() {
                    return Err(invalid().into());
                }
                let label = p
                    .resolve_record(module, id)
                    .await?
                    .filter(|label| !label.is_empty())
                    .ok_or_else(mention_missing)?;
                resolved.push(Mention {
                    kind: MentionKind::Record,
                    target_id: mention.target_id,
                    label,
                });
            }
        }
    }
    Ok(resolved)
}

/// Execute a Social change. The caller owns the serializable transaction and
/// the Workflow ledger; this function never opens or commits one. Exact replay
/// is resolved after current authority and still revalidates retained sources.
struct DraftAudienceScope {
    branch: Option<String>,
    department: Option<String>,
    audience_id: Option<String>,
}

fn draft_audience_scope(
    actor: &SocialActor,
    kind: Option<&str>,
    id: Option<&str>,
    participants: &mut Vec<String>,
) -> Result<DraftAudienceScope, BusinessError> {
    let forbidden = || BusinessError::new(
        FailureKind::Forbidden,
        "AUDIENCE_FORBIDDEN",
        "The selected role cannot share with this audience.",
    );
    let (branch, department, audience_id) = match kind {
        None => (None, None, None),
        Some("company") if actor.can_share_company => (None, None, None),
        Some("branch") if actor.can_share_company
            || (actor.department_id.is_none() && actor.branch_id.as_deref() == id) =>
        {
            (Some(id.ok_or_else(forbidden)?.to_owned()), None, None)
        }
        Some("department") if actor.department_id.is_some() && actor.department_id.as_deref() == id => {
            (actor.branch_id.clone(), actor.department_id.clone(), None)
        }
        Some("participants" | "team" | "project") => {
            let audience_id = if kind == Some("participants") {
                participants.retain(|id| id != &actor.user_id);
                participants.sort();
                participants.dedup();
                if participants.is_empty() {
                    return Err(BusinessError::invalid("AUDIENCE_REQUIRED", "Select at least one other person."));
                }
                None
            } else {
                Some(id.ok_or_else(forbidden)?.to_owned())
            };
            (actor.branch_id.clone(), actor.department_id.clone(), audience_id)
        }
        _ => return Err(forbidden()),
    };
    Ok(DraftAudienceScope { branch, department, audience_id })
}

pub async fn execute<P: SocialUnit>(
    p: &mut P,
    key: &CommandKey,
    change: Change,
) -> Result<Receipt, P::Error> {
    let actor = p.authorize(Access::Write).await?;
    if matches!(&change, Change::ModeratePost { .. }) && !actor.can_hide_posts {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "POST_MODERATOR_REQUIRED",
            "A Holding owner must moderate this post.",
        )
        .into());
    }
    let prior = p.replay(&change).await?;
    let mut plan = None;
    if prior.is_none() {
        match change {
            Change::PublishPost {
                body,
                audience,
                tags,
                mentions: mention_inputs,
                linked_record,
            } => {
                let branch_id = require_audience(&actor, audience)?;
                let body = text(&body, 1, MAX_POST_BODY)?;
                let tags = post_tags(&tags, &body)?;
                let mentions = mentions(p, &mention_inputs).await?;
                let linked_record = match linked_record {
                    None => None,
                    Some(record) => {
                        if record.module.is_empty() || record.id.is_empty() {
                            return Err(invalid().into());
                        }
                        let label = p
                            .resolve_record(&record.module, &record.id)
                            .await?
                            .filter(|label| !label.is_empty())
                            .ok_or_else(mention_missing)?;
                        Some(crate::domain::social::LinkedRecord {
                            module: record.module,
                            id: record.id,
                            label,
                        })
                    }
                };
                plan = Some(OwnerPlan::CreatePost {
                    id: format!("post-{}", key.as_str()),
                    author_name: actor.display_name.clone(),
                    company_id: actor.company_id.clone(),
                    branch_id,
                    department_id: actor.department_id.clone(),
                    audience,
                    body,
                    tags,
                    mentions,
                    linked_record,
                });
            }
            Change::PublishComment {
                post_id,
                body,
                parent_comment_id,
                mentions: mention_inputs,
                comment_upload_id,
            } => {
                let post = p.post(&post_id).await?;
                require_published_post(&actor, &post)?;
                if let Some(upload_id) = comment_upload_id.as_deref() {
                    let draft = p
                        .draft(upload_id)
                        .await?
                        .ok_or_else(draft_not_found)?;
                    if draft.author_id != actor.user_id
                        || draft.company_id != actor.company_id
                        || draft.comment_parent_post_id.as_deref() != Some(post_id.as_str())
                        || draft.published_comment_id.is_some()
                        || draft.published_post_id.is_some()
                        || draft.edit_post_id.is_some()
                        || draft.cancelled_at.is_some()
                    {
                        return Err(draft_not_found().into());
                    }
                }
                let body = text(&body, 1, MAX_COMMENT_BODY)?;
                if let Some(parent) = parent_comment_id.as_deref() {
                    let parent = p.comment(parent, &post_id).await?;
                    if parent.state != CommentState::Published {
                        return Err(comment_not_found().into());
                    }
                }
                let tags = normalize_tags(&crate::domain::social::hashtags(&body))?;
                let mentions = mentions(p, &mention_inputs).await?;
                plan = Some(OwnerPlan::CreateComment {
                    id: format!("comment-{}", key.as_str()),
                    post_id,
                    company_id: actor.company_id.clone(),
                    author_name: actor.display_name.clone(),
                    body,
                    tags,
                    mentions,
                    parent_comment_id,
                    comment_upload_id,
                });
            }
            Change::EditComment {
                post_id,
                id,
                expected_version,
                body,
                mentions: mention_inputs,
            } => {
                if expected_version != STORED_VERSION {
                    validate_expected_version(expected_version)?;
                }
                let post = p.post(&post_id).await?;
                require_published_post(&actor, &post)?;
                let comment = p.comment(&id, &post_id).await?;
                require_comment_edit(&actor, &comment)?;
                // TS `postAction` guards with the stored comment version
                // when the client sends no `expectedVersion`.
                let expected_version = if expected_version == STORED_VERSION {
                    comment.version
                } else {
                    expected_version
                };
                if comment.version != expected_version {
                    return Err(conflict().into());
                }
                let body = text(&body, 1, MAX_COMMENT_BODY)?;
                let tags = normalize_tags(&crate::domain::social::hashtags(&body))?;
                let mentions = mentions(p, &mention_inputs).await?;
                plan = Some(OwnerPlan::UpdateComment {
                    id,
                    post_id,
                    expected_version,
                    body,
                    tags,
                    mentions,
                });
            }
            Change::TombstoneComment {
                post_id,
                id,
                expected_version,
            } => {
                if expected_version != STORED_VERSION {
                    validate_expected_version(expected_version)?;
                }
                let post = p.post(&post_id).await?;
                require_published_post(&actor, &post)?;
                let comment = p.comment(&id, &post_id).await?;
                require_comment_removal(&actor, &comment)?;
                let expected_version = if expected_version == STORED_VERSION {
                    comment.version
                } else {
                    expected_version
                };
                if comment.version != expected_version {
                    return Err(conflict().into());
                }
                plan = Some(OwnerPlan::TombstoneComment {
                    id,
                    post_id,
                    expected_version,
                });
            }
            Change::SetReaction { post_id, active } => {
                let post = p.post(&post_id).await?;
                require_published_post(&actor, &post)?;
                plan = Some(OwnerPlan::SetReaction {
                    post_id,
                    version: post.version,
                    active,
                });
            }
            Change::SetFollow {
                target,
                target_id,
                active,
            } => {
                let (target_id, version) = match target {
                    FollowTarget::Post => {
                        let post = p.post(&target_id).await?;
                        require_published_post(&actor, &post)?;
                        (target_id, post.version)
                    }
                    FollowTarget::Topic => (
                        crate::domain::social::normalize_tag(&target_id)?,
                        1,
                    ),
                };
                plan = Some(OwnerPlan::SetFollow {
                    target,
                    target_id,
                    version,
                    active,
                });
            }
            Change::ReportPost { post_id, reason } => {
                let post = p.post(&post_id).await?;
                require_published_post(&actor, &post)?;
                let reason = text(&reason, 1, MAX_REPORT_REASON)?;
                plan = Some(OwnerPlan::ReportPost {
                    id: format!("report-{}", key.as_str()),
                    post_id,
                    reporter_id: actor.user_id.clone(),
                    reason,
                });
            }
            Change::EditPost {
                id,
                expected_version,
                body,
                mentions: mention_inputs,
                content_json,
                rich_content_json,
                edit_upload_id,
            } => {
                validate_expected_version(expected_version)?;
                let post = p.post(&id).await?;
                require_published_post(&actor, &post)?;
                if post.author_id != actor.user_id || post.linked_record.is_some() {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "POST_AUTHOR_REQUIRED",
                        "Only the author can change this team post.",
                    )
                    .into());
                }
                if post.version != expected_version {
                    return Err(conflict().into());
                }
                if let Some(upload_id) = edit_upload_id.as_deref() {
                    let draft = p
                        .draft(upload_id)
                        .await?
                        .ok_or_else(draft_not_found)?;
                    if draft.author_id != actor.user_id
                        || draft.company_id != actor.company_id
                        || draft.edit_post_id.as_deref() != Some(id.as_str())
                        || draft.edit_post_version != Some(expected_version)
                        || draft.edit_saved_version.is_some()
                        || draft.published_post_id.is_some()
                        || draft.published_comment_id.is_some()
                        || draft.comment_parent_post_id.is_some()
                        || draft.cancelled_at.is_some()
                    {
                        return Err(draft_not_found().into());
                    }
                }
                if post.rich_content_json.is_some() && rich_content_json.is_none() {
                    return Err(rich_required(
                        "Reload this post in the advanced editor before changing its text.",
                    )
                    .into());
                }
                let raw_body = body.clone();
                let body = text(&body, 0, MAX_DRAFT_BODY)?;
                let content_facts = match &content_json {
                    Some(json) => Some(parse_post_content(json)?),
                    None => None,
                };
                if content_facts.is_none() && body.trim().is_empty() {
                    return Err(body_required().into());
                }
                if let Some(facts) = &content_facts {
                    if body.trim().is_empty() && facts.images.is_empty() {
                        return Err(body_required().into());
                    }
                    require_content_matches(
                        facts,
                        &raw_body,
                        "POST_IMAGE_INVALID",
                        Some("POST_IMAGE_INVALID"),
                    )?;
                }
                let resolved = mentions(p, &mention_inputs).await?;
                if let Some(json) = &rich_content_json {
                    checked_rich(json, &raw_body, &resolved, content_facts.as_ref(), true)?;
                }
                plan = Some(OwnerPlan::EditPost {
                    id,
                    expected_version,
                    body,
                    content_json,
                    rich_content_json,
                    mentions_json: serde_json::to_string(&resolved).map_err(|_| invalid())?,
                    mentions: resolved,
                    edit_upload_id,
                });
            }
            Change::RetractPost {
                id,
                expected_version,
            } => {
                if expected_version != STORED_VERSION {
                    validate_expected_version(expected_version)?;
                }
                let post = p.post(&id).await?;
                require_published_post(&actor, &post)?;
                // TS `postAction` retract guards with the stored post
                // version; the client sends no `expectedVersion`.
                let expected_version = if expected_version == STORED_VERSION {
                    post.version
                } else {
                    expected_version
                };
                if post.author_id != actor.user_id || post.linked_record.is_some() {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "POST_AUTHOR_REQUIRED",
                        "Only the author can change this team post.",
                    )
                    .into());
                }
                if post.version != expected_version {
                    return Err(conflict().into());
                }
                plan = Some(OwnerPlan::RetractPost {
                    id,
                    expected_version,
                });
            }
            Change::CommentUploadCreate { post_id } => {
                let post = p.post(&post_id).await?;
                require_published_post(&actor, &post)?;
                plan = Some(OwnerPlan::UploadDraftCreate {
                    id: format!("comment-upload-{}", key.as_str()),
                    author_id: actor.user_id.clone(),
                    company_id: actor.company_id.clone(),
                    branch_id: actor.branch_id.clone(),
                    comment_parent_post_id: Some(post_id),
                    edit_post_id: None,
                    edit_post_version: None,
                });
            }
            Change::CommentUploadCancel { id } => {
                let draft = p.draft(&id).await?.ok_or_else(draft_not_found)?;
                if draft.author_id != actor.user_id
                    || draft.company_id != actor.company_id
                    || draft.cancelled_at.is_some()
                    || draft.published_post_id.is_some()
                    || draft.published_comment_id.is_some()
                    || draft.edit_post_id.is_some()
                    || draft.comment_parent_post_id.is_none()
                {
                    return Err(draft_not_found().into());
                }
                plan = Some(OwnerPlan::UploadDraftCancel {
                    id,
                    version: draft.version + 1,
                });
            }
            Change::PostEditUploadCreate {
                post_id,
                expected_version,
            } => {
                let post = p.post(&post_id).await?;
                require_published_post(&actor, &post)?;
                if post.author_id != actor.user_id || post.linked_record.is_some() {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "POST_AUTHOR_REQUIRED",
                        "Only the author can edit this team post.",
                    )
                    .into());
                }
                if post.version != expected_version {
                    return Err(conflict().into());
                }
                plan = Some(OwnerPlan::UploadDraftCreate {
                    id: format!("post-edit-upload-{}", key.as_str()),
                    author_id: actor.user_id.clone(),
                    company_id: actor.company_id.clone(),
                    branch_id: actor.branch_id.clone(),
                    comment_parent_post_id: None,
                    edit_post_id: Some(post_id),
                    edit_post_version: Some(expected_version),
                });
            }
            Change::PublishHandoverPost {
                date,
                body,
                recipient_ids,
                sources,
            } => {
                // Retained publish selection bounds, validated before any
                // authority read exactly as the publish schema parsed first.
                if recipient_ids.is_empty()
                    || recipient_ids.len() > 20
                    || sources.is_empty()
                    || sources.len() > 5
                    || recipient_ids
                        .iter()
                        .any(|id| id.is_empty() || utf16_len(id) > 160)
                    || sources.iter().any(|source| {
                        source.id.is_empty()
                            || utf16_len(&source.id) > 160
                            || !matches!(source.kind.as_str(), "staff_task" | "pms_record")
                    })
                {
                    return Err(invalid().into());
                }
                for (index, source) in sources.iter().enumerate() {
                    if sources[..index].iter().any(|prior| prior.id == source.id) {
                        return Err(invalid().into());
                    }
                    validate_expected_version(source.source_version)?;
                }
                for (index, recipient) in recipient_ids.iter().enumerate() {
                    if recipient_ids[..index].contains(recipient) {
                        return Err(invalid().into());
                    }
                }
                let body = text(&body, 1, MAX_POST_BODY)?;
                let authority = p
                    .handover_authority(&date, &recipient_ids, &sources)
                    .await?;
                if date != authority.bangkok_date {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "HANDOVER_DATE_CHANGED",
                        "Refresh your handover for today.",
                    )
                    .into());
                }
                if authority.sources.len() != sources.len()
                    || authority.recipients.len() != recipient_ids.len()
                {
                    return Err(invalid().into());
                }
                // Recipient eligibility precedes every source check, matching
                // the retained publish order (eligible set, then per source).
                for recipient in &authority.recipients {
                    if !recipient.eligible {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "HANDOVER_RECIPIENT_UNAVAILABLE",
                            "Choose current colleagues within your work scope.",
                        )
                        .into());
                    }
                }
                let mut post_sources = Vec::with_capacity(authority.sources.len());
                for current in &authority.sources {
                    if !current.available {
                        return Err(BusinessError::new(
                            match current.kind.as_str() {
                                "staff_task" => FailureKind::Forbidden,
                                _ => FailureKind::NotFound,
                            },
                            "HANDOVER_SOURCE_UNAVAILABLE",
                            match current.kind.as_str() {
                                "staff_task" => {
                                    "A selected task is no longer available to you."
                                }
                                _ => "This hotel work is unavailable.",
                            },
                        )
                        .into());
                    }
                    let selected = sources
                        .iter()
                        .find(|source| source.kind == current.kind && source.id == current.id)
                        .ok_or_else(invalid)?;
                    if selected.source_version != current.current_version {
                        return Err(BusinessError::new(
                            FailureKind::Conflict,
                            "HANDOVER_SOURCE_CHANGED",
                            match current.kind.as_str() {
                                "pms_record" => {
                                    "Selected hotel work changed. Refresh before publishing."
                                }
                                _ => {
                                    "A selected task changed. Refresh the handover before publishing."
                                }
                            },
                        )
                        .into());
                    }
                    if current.private {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "HANDOVER_SOURCE_PRIVATE",
                            "This task comes from a conversation and cannot be included in a handover.",
                        )
                        .into());
                    }
                    post_sources.push(PostSource {
                        kind: current.kind.clone(),
                        id: current.id.clone(),
                    });
                }
                for recipient in &authority.recipients {
                    if !recipient.access {
                        return Err(BusinessError::new(
                            FailureKind::Forbidden,
                            "HANDOVER_RECIPIENT_ACCESS",
                            "A colleague cannot open every linked handover item.",
                        )
                        .into());
                    }
                }
                plan = Some(OwnerPlan::PublishHandoverPost {
                    post_id: format!("post-post-draft-{}", key.as_str()),
                    author_id: actor.user_id.clone(),
                    author_name: actor.display_name.clone(),
                    company_id: actor.company_id.clone(),
                    branch_id: actor.branch_id.clone(),
                    department_id: actor.department_id.clone(),
                    body,
                    participants: recipient_ids,
                    sources: post_sources,
                });
            }
            Change::ModeratePost { id } => {
                let post = p.post(&id).await?;
                require_published_post(&actor, &post)?;
                plan = Some(OwnerPlan::ModeratePost {
                    id,
                    version: post.version + 1,
                });
            }
            Change::PostEditUploadCancel { id } => {
                let draft = p.draft(&id).await?.ok_or_else(draft_not_found)?;
                if draft.author_id != actor.user_id
                    || draft.company_id != actor.company_id
                    || draft.edit_post_id.is_none()
                    || draft.edit_saved_version.is_some()
                    || draft.cancelled_at.is_some()
                    || draft.published_post_id.is_some()
                    || draft.published_comment_id.is_some()
                    || draft.comment_parent_post_id.is_some()
                {
                    return Err(draft_not_found().into());
                }
                plan = Some(OwnerPlan::UploadDraftCancel {
                    id,
                    version: draft.version + 1,
                });
            }
            Change::PublishDraft { id, version } => {
                validate_expected_version(version)?;
                let draft = p.draft(&id).await?.ok_or_else(draft_not_found)?;
                if draft.author_id != actor.user_id
                    || draft.company_id != actor.company_id
                    || !draft.is_open_post_draft()
                {
                    return Err(draft_not_found().into());
                }
                if draft.version != version {
                    return Err(conflict().into());
                }
                let audience_kind = draft.audience_kind.clone().ok_or_else(invalid)?;
                if !matches!(
                    audience_kind.as_str(),
                    "company" | "branch" | "department" | "participants" | "team" | "project"
                ) {
                    return Err(invalid().into());
                }
                let mut participants: Vec<String> =
                    serde_json::from_str(&draft.participants_json).map_err(|_| invalid())?;
                if participants.len() > MAX_DRAFT_PARTICIPANTS {
                    return Err(invalid().into());
                }
                let audience_id = match audience_kind.as_str() {
                    "branch" => draft.branch_id.as_deref(),
                    "department" => draft.department_id.as_deref(),
                    _ => draft.audience_id.as_deref(),
                };
                let scope = draft_audience_scope(&actor, Some(&audience_kind), audience_id, &mut participants)?;
                if scope.branch != draft.branch_id || scope.department != draft.department_id {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "AUDIENCE_FORBIDDEN",
                        "The selected role cannot share with this audience.",
                    ).into());
                }
                let sources = validate_post_sources(&draft.sources_json)?;
                let stored: Vec<Mention> =
                    serde_json::from_str(&draft.mentions_json).map_err(|_| invalid())?;
                let body = text(&draft.body, 0, MAX_DRAFT_BODY)?;
                let content_facts = match &draft.content_json {
                    Some(json) => Some(parse_post_content(json)?),
                    None => None,
                };
                let image_count = content_facts
                    .as_ref()
                    .map(|facts| facts.images.len())
                    .unwrap_or(0);
                if body.trim().is_empty() && image_count == 0 {
                    return Err(body_required().into());
                }
                if let Some(facts) = &content_facts {
                    // Save trims the stored body; accept the retained raw
                    // content body or its trimmed form, never a changed text.
                    if facts.body != draft.body && facts.body.trim() != body {
                        return Err(content_changed().into());
                    }
                    let expected = if facts.body == draft.body {
                        &draft.body
                    } else {
                        &body
                    };
                    require_content_matches(
                        facts,
                        expected,
                        "POST_IMAGE_DUPLICATE",
                        Some("POST_IMAGE_PENDING"),
                    )?;
                }
                let resolved = revalidate_mentions(p, &stored).await?;
                plan = Some(OwnerPlan::PublishDraftPost {
                    draft_id: id.clone(),
                    draft_version: version,
                    post_id: format!("post-{id}"),
                    author_id: actor.user_id.clone(),
                    author_name: actor.display_name.clone(),
                    company_id: actor.company_id.clone(),
                    branch_id: draft.branch_id.clone(),
                    department_id: draft.department_id.clone(),
                    body,
                    audience_kind,
                    audience_id: scope.audience_id,
                    participants,
                    sources,
                    mentions: resolved,
                    content_json: draft.content_json.clone(),
                    rich_content_json: draft.rich_content_json.clone(),
                    purpose: draft.purpose.clone(),
                });
            }
            Change::SavePostDraft {
                id,
                body,
                audience_kind,
                audience_id,
                mut participants,
                sources_json,
                purpose,
                mentions: mention_inputs,
                content_json,
                rich_content_json,
                expected_version,
            } => {
                validate_expected_version(expected_version)?;
                let existing = match &id {
                    Some(current_id) => {
                        let draft = p.draft(current_id).await?.ok_or_else(draft_not_found)?;
                        if draft.author_id != actor.user_id
                            || draft.company_id != actor.company_id
                            || !draft.is_open_post_draft()
                        {
                            return Err(draft_not_found().into());
                        }
                        if draft.version != expected_version {
                            return Err(conflict().into());
                        }
                        Some(draft)
                    }
                    None => None,
                };
                if existing
                    .as_ref()
                    .is_some_and(|draft| draft.rich_content_json.is_some())
                    && rich_content_json.is_none()
                {
                    return Err(rich_required(
                        "Reload this draft in the advanced editor before saving changes.",
                    )
                    .into());
                }
                let raw_body = body.clone();
                let body = text(&body, 0, MAX_DRAFT_BODY)?;
                if participants.len() > MAX_DRAFT_PARTICIPANTS
                    || participants.iter().any(|user| !(1..=160).contains(&user.len()))
                {
                    return Err(invalid().into());
                }
                validate_post_sources(&sources_json)?;
                if let Some(kind) = audience_kind.as_deref() {
                    if !matches!(
                        kind,
                        "company" | "branch" | "department" | "participants" | "team" | "project"
                    ) {
                        return Err(invalid().into());
                    }
                }
                let content_facts = match &content_json {
                    Some(json) => Some(parse_post_content(json)?),
                    None => None,
                };
                if let Some(facts) = &content_facts {
                    require_content_matches(facts, &raw_body, "POST_IMAGE_DUPLICATE", None)?;
                }
                let scope = draft_audience_scope(
                    &actor, audience_kind.as_deref(), audience_id.as_deref(), &mut participants,
                )?;
                let mentions = mentions(p, &mention_inputs).await?;
                if let Some(json) = &rich_content_json {
                    checked_rich(json, &raw_body, &mentions, content_facts.as_ref(), false)?;
                }
                let record_id = id
                    .clone()
                    .unwrap_or_else(|| format!("post-draft-{}", key.as_str()));
                let version = if existing.is_some() {
                    expected_version + 1
                } else {
                    1
                };
                plan = Some(OwnerPlan::SaveDraft {
                    id: record_id,
                    author_id: actor.user_id.clone(),
                    company_id: actor.company_id.clone(),
                    branch_id: scope.branch,
                    department_id: scope.department,
                    body,
                    version,
                    audience_kind,
                    audience_id: scope.audience_id,
                    participants_json: serde_json::to_string(&participants)
                        .map_err(|_| invalid())?,
                    sources_json,
                    purpose,
                    mentions_json: serde_json::to_string(&mentions).map_err(|_| invalid())?,
                    content_json,
                    rich_content_json,
                });
            }
            Change::CreateStory {
                title,
                body,
                theme,
                audience,
            } => {
                let branch_id = require_audience(&actor, audience)?;
                let title = text(&title, 1, 80)?;
                let body = text(&body, 1, 500)?;
                if !matches!(theme.as_str(), "sage" | "sunset" | "sky" | "plum") {
                    return Err(invalid().into());
                }
                plan = Some(OwnerPlan::CreateStory {
                    id: format!("story-{}", key.as_str()),
                    author_name: actor.display_name.clone(),
                    company_id: actor.company_id.clone(),
                    branch_id,
                    department_id: actor.department_id.clone(),
                    title,
                    body,
                    theme,
                });
            }
            Change::ArchiveStory {
                id,
                expected_version,
            } => {
                validate_expected_version(expected_version)?;
                plan = Some(OwnerPlan::ArchiveStory {
                    id,
                    expected_version,
                });
            }
        }
    }
    let result = match prior {
        Some(receipt) => receipt,
        None => {
            let plan = plan.ok_or_else(invalid)?;
            plan_receipt(key, &plan)?;
            p.apply(&actor, key, plan).await?
        }
    };
    p.flush_deferred().await?;
    p.require_unit_current().await?;
    Ok(result)
}

/// Read-side authorization. The caller must already hold the same Company
/// transaction it will use for the returned native rows.
pub async fn authorize_read<P: SocialUnit>(p: &mut P) -> Result<SocialActor, P::Error> {
    let actor = p.authorize(Access::Read).await?;
    if actor.company_id.is_empty() {
        return Err(post_not_found().into());
    }
    Ok(actor)
}

