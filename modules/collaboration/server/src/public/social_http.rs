//! Social owner HTTP ingress. No session, Company or member authority here.
pub const CONTRACT_VERSION: &str = "collaboration.social.http.v1";

pub use crate::adapters::handover_view::{
    HandoverPerson, HandoverSnapshotItem, HandoverStaffPerson, HandoverViewData, HandoverViewFacts,
    HandoverViewItem, read_handover_versions,
};
pub use crate::adapters::social_http::{
    CommentsQuery, FeedQuery, HandoverActor, HandoverFactsFuture, PgSocialHandoverVersions,
    SocialAudienceOptionsData, SocialCommentsData, SocialFeedData, SocialHandoverBackend,
    SocialHandoverFactsSource, SocialHandoverVersionsSource, SocialHttpBackend,
    SocialHttpCommandRequest, SocialHttpCommentsRequest, SocialHttpFuture,
    SocialHttpHandoverViewRequest, SocialHttpPageRequest, SocialHttpPostDetailRequest,
    SocialHttpReadReply, SocialHttpReadRequest, SocialHttpRevisionsRequest,
    SocialHttpSourceEntryRequest, SocialHttpState, SocialHttpStoriesRequest, SocialHttpTarget,
    SocialPageData, SocialPageQuery, SocialPresentationData, SocialReadKind, SocialSourceEntryData,
    SocialThreadData, ThreadQuery, cancel_comment_upload, cancel_edit_upload, comment_action,
    create_comment, create_comment_upload, create_edit_upload, create_post, create_story,
    handover_actor, handover_view_facts, planned_ids_from_plan, post_command, read_feed,
    read_handover_view, read_page, read_planned_ids, read_post_comments, read_post_detail,
    read_post_revisions, read_stories, read_thread, set_post_follow, set_reaction,
    set_topic_follow, social_router,
};
pub use crate::adapters::social_http_wire::{
    DecodedSocialCommand, decode_beta_post_command, decode_public_post_action,
    decode_social_command, js_string,
};
