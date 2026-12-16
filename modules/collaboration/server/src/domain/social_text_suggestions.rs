//! Typed suggestion shapes and query validation for the social text
//! suggestions read (G13), ported from the retained TypeScript
//! `application/social-text.ts` (`textSuggestions`) and its
//! `domain/social-text-tokens.ts` (`Suggestion`, `ASSISTANT_ID`).
//!
//! Query validation mirrors the TS caller in
//! `modules/pms/server/src/application/home-api.ts` (`beta/suggestions`):
//! `trigger` is the enum `@`/`#` and `q` is at most 160 characters.
//! Invalid input fails closed here, before any read runs.

use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;

/// Assistant mention target, TS `ASSISTANT_ID`.
pub const ASSISTANT_ID: &str = "erpx-assistant";

/// Maximum accepted query length (`z.string().max(160)`).
pub const MAX_QUERY_CHARS: usize = 160;

pub const PEOPLE_LIMIT: usize = 8;
pub const RECORD_LIMIT: usize = 8;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "SOCIAL_TEXT_SUGGESTION_INVALID",
        "Review the suggestion query.",
    )
}

/// Suggestion trigger: `@` mentions or `#` hashtags.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SuggestionTrigger {
    Mention,
    Tag,
}

impl SuggestionTrigger {
    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        match value {
            "@" => Ok(Self::Mention),
            "#" => Ok(Self::Tag),
            _ => Err(invalid()),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Mention => "@",
            Self::Tag => "#",
        }
    }
}

/// Validate the raw query exactly as the TS enum/length parse does, and
/// return the parsed trigger. Fails closed on any other trigger or on a
/// query longer than 160 characters.
pub fn validate_suggestion_query(
    trigger: &str,
    q: &str,
) -> Result<SuggestionTrigger, BusinessError> {
    if q.chars().count() > MAX_QUERY_CHARS {
        return Err(invalid());
    }
    SuggestionTrigger::parse(trigger)
}

/// One mention/hashtag suggestion (`Suggestion` in TS).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Suggestion {
    pub kind: SuggestionKind,
    pub target_id: String,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SuggestionKind {
    Person,
    Agent,
    Record,
    Tag,
}

impl SuggestionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Agent => "agent",
            Self::Record => "record",
            Self::Tag => "tag",
        }
    }
}

/// The actor facts the read needs; the front ingress has already proven
/// authority for this actor (TS `WorkContext` subset actually read).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SuggestionActor {
    pub company_id: String,
    pub user_id: String,
}

/// LIKE pattern for the tag read: TS
/// `` `${q.normalize("NFC").toLowerCase().replace(/[\%_]/g, "\\$&")}%` ``.
/// The crate has no Unicode-normalization dependency (the existing Rust
/// `normalize_tag` also lowercases without NFC), so the query is
/// lowercased and `%`/`_` are backslash-escaped, then `%` is appended.
pub fn tag_pattern(q: &str) -> String {
    let mut out = String::with_capacity(q.len() + 4);
    for ch in q.to_lowercase().chars() {
        if ch == '%' || ch == '_' {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('%');
    out
}

/// Agent visibility test: TS
/// `["ai", "erpx assistant", aiName.toLowerCase()].some(n => n.includes(needle))`
/// with `needle = q.toLowerCase()`.
pub fn agent_matches(needle_lower: &str, ai_name: &str) -> bool {
    needle_lower.is_empty()
        || "ai".contains(needle_lower)
        || "erpx assistant".contains(needle_lower)
        || ai_name.to_lowercase().contains(needle_lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_parse_mirrors_ts_enum() {
        assert_eq!(SuggestionTrigger::parse("@").unwrap(), SuggestionTrigger::Mention);
        assert_eq!(SuggestionTrigger::parse("#").unwrap(), SuggestionTrigger::Tag);
        for bad in ["", "!", "@@", "tag", "person"] {
            assert!(SuggestionTrigger::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn query_length_fails_closed() {
        assert!(validate_suggestion_query("@", &"x".repeat(160)).is_ok());
        assert!(validate_suggestion_query("@", &"x".repeat(161)).is_err());
        assert!(validate_suggestion_query("#", &"é".repeat(161)).is_err());
        assert!(validate_suggestion_query("?", "ok").is_err());
    }

    #[test]
    fn tag_pattern_lowercases_and_escapes_like_ts() {
        assert_eq!(tag_pattern("HeLLo"), "hello%");
        assert_eq!(tag_pattern("a%b_c"), "a\\%b\\_c%");
        assert_eq!(tag_pattern(""), "%");
        assert_eq!(tag_pattern("100%"), "100\\%%");
    }

    #[test]
    fn agent_match_mirrors_ts_includes() {
        assert!(agent_matches("", "Zed"));
        assert!(agent_matches("ai", "Zed"));
        assert!(agent_matches("erpx", "Zed"));
        assert!(agent_matches("zed", "Zed"));
        assert!(!agent_matches("zed", "AI"));
        assert!(!agent_matches("nobody", "AI"));
    }
}
