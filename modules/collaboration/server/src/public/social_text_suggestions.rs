//! Social text suggestions read port (G13): typed mention/hashtag
//! suggestions for an already-authorized actor, mirroring the retained TS
//! `textSuggestions`. Composition binds [`PgSuggestionSources`] (Holding +
//! Control pools, records search port) and calls [`text_suggestions`].
pub use crate::adapters::social_text_suggestions::{
    HOME_AI_NAME_SQL, MENTION_ACCOUNTS_SQL, PgSuggestionSources, RecordSearchPort,
    UnavailableRecordSearch,
};
pub use crate::application::social_text_suggestions::{
    SearchHit, SuggestionPrincipal, SuggestionSources, text_suggestions,
};
pub use crate::domain::social_text_suggestions::{
    ASSISTANT_ID, MAX_QUERY_CHARS, PEOPLE_LIMIT, RECORD_LIMIT, Suggestion, SuggestionActor,
    SuggestionKind, SuggestionTrigger, tag_pattern, validate_suggestion_query,
};
