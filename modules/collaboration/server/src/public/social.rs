//! Native Social owner port. No commit, purchase or cross-owner authority here.
pub const CONTRACT_VERSION: &str = "collaboration.social.v1";
pub use crate::domain::social_rich_content::{
    RichDocumentFacts, RichMention, validate_rich_content,
};

pub use crate::adapters::social::{
    CommentPageRow, CurrentSocialEffects, FeedComment, FeedFilter, FeedPost, FeedRecord,
    RevisionRow, StoryRow, apply_plan, lock_social_sources, read_comment, read_comment_page,
    read_comments, read_feed, read_feed_page, read_post, read_revisions, read_stories, read_thread,
    retain_effects,
};
pub use crate::adapters::social_home::{
    SocialHomeAdditions, SocialHomeCandidate, SocialHomePolicy, SocialHomePolicyFuture,
    SocialHomeSelection, read_social_thread_candidate, social_audience_teams,
};
pub use crate::adapters::social_pg::{
    PgSocialUnit, SocialRecordFuture, SocialRecordPort, SocialScope, UnavailableSocialRecords,
};
pub use crate::adapters::social_upload_files::{
    SocialCommentDraftWitness, SocialUploadFilesFuture, SocialUploadFilesPort,
    UnavailableSocialUploadFiles, lock_social_comment_draft,
};
pub use crate::application::social::{Access, SocialUnit, authorize_read, execute};
pub use crate::domain::social::{
    Audience, Change, CommentSnapshot, CommentState, ContentBlock, ContentFacts, ContentImage,
    DraftSnapshot, FeedCursor, FollowTarget, HandoverAuthority, HandoverRecipientAuthority,
    HandoverSource, HandoverSourceAuthority, LinkedRecord, LinkedRecordInput, Mention,
    MentionInput, MentionKind, OwnerPlan, PostSnapshot, PostSource, PostState, Receipt,
    STORED_VERSION, SocialActor, attachment_limit, content_changed, handover_bangkok_date,
    hashtags, normalize_tag, normalize_tags, parse_post_content, plan_receipt, post_not_found,
    post_tags, require_content_matches, text, validate_post_sources,
};
