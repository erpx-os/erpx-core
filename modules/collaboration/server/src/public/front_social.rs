//! Front catch-all social executors (S5): the collab legs behind the
//! work-projection `social_*` ports and the PMS home read/write collab
//! halves. Composition binds [`SocialHttpFrontExecutor`] over the bare
//! feed-route backend plus the G13 suggestion sources.
pub use crate::adapters::front_social::{
    COMMENTS_PAGE_LIMIT, FrontSocialContext, FrontSuggestions, SocialFrontExecutor,
    SocialFrontFuture, SocialHttpFrontExecutor, front_assert_post_scope, front_create_comment,
    front_home_posts, front_post_action, front_post_comments, front_post_view, front_publish,
    front_publish_draft, front_publish_handover, front_save_draft, front_text_suggestions,
    front_update_draft, publish_key, suggestions_value,
};
