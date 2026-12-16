//! Identity-owned collaboration mention-principal reads: active
//! Control principal display names for a caller-visible id list,
//! ported from the retained TS `collaboration-mention-principals`
//! adapter.
pub use crate::adapters::collaboration_mention_principals::{
    MentionPrincipal, PRINCIPALS_SQL, collaboration_mention_principals,
    collaboration_mention_principals_on, principals_bind,
};
