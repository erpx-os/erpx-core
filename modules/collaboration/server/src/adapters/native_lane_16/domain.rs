//! Pure response types and validation for the collaboration sent-notice reads.
//! No SQL, no pool and no transport live in this module.

use serde::{Deserialize, Serialize};

pub const KIND_TASK_ORIGIN: &str = "task-origin";
pub const KIND_NOTICE_DELIVERY_COUNT: &str = "notice-delivery-count";
pub const KIND_PUSH_PREFERENCES: &str = "push-preferences";
pub const KIND_PUSH_SESSION_COUNT: &str = "push-session-count";
pub const KIND_PUSH_ENDPOINT_OWNER: &str = "push-endpoint-owner";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PushReadKind {
    Preferences,
    SessionCount,
    EndpointOwner,
}

impl PushReadKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            KIND_PUSH_PREFERENCES => Some(Self::Preferences),
            KIND_PUSH_SESSION_COUNT => Some(Self::SessionCount),
            KIND_PUSH_ENDPOINT_OWNER => Some(Self::EndpointOwner),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preferences => KIND_PUSH_PREFERENCES,
            Self::SessionCount => KIND_PUSH_SESSION_COUNT,
            Self::EndpointOwner => KIND_PUSH_ENDPOINT_OWNER,
        }
    }
}

/// Exact default the retired TypeScript `pushSettings` read returned when the
/// owner had no stored preference row. Kept as a pure value so the native query
/// produces byte-compatible field names and booleans.
pub fn default_preferences() -> serde_json::Value {
    serde_json::json!({
        "enabled": false,
        "work_enabled": true,
        "mention_enabled": true,
        "system_enabled": true,
        "calendar_enabled": false,
        "notice_enabled": false,
        "quiet_start_minute": null,
        "quiet_end_minute": null,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadKind {
    TaskOrigin,
    NoticeDeliveryCount,
}

impl ReadKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            KIND_TASK_ORIGIN => Some(Self::TaskOrigin),
            KIND_NOTICE_DELIVERY_COUNT => Some(Self::NoticeDeliveryCount),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TaskOrigin => KIND_TASK_ORIGIN,
            Self::NoticeDeliveryCount => KIND_NOTICE_DELIVERY_COUNT,
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub struct TaskOrigin {
    pub post_id: String,
}

pub fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'@'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_bounded_and_closed() {
        assert!(valid_identifier("company-1"));
        assert!(valid_identifier("notice:1"));
        assert!(!valid_identifier(""));
        assert!(!valid_identifier("x/y"));
        assert!(!valid_identifier(&"x".repeat(201)));
    }

    #[test]
    fn default_preferences_match_the_retired_typescript_shape() {
        assert_eq!(
            default_preferences(),
            serde_json::json!({
                "enabled": false,
                "work_enabled": true,
                "mention_enabled": true,
                "system_enabled": true,
                "calendar_enabled": false,
                "notice_enabled": false,
                "quiet_start_minute": null,
                "quiet_end_minute": null,
            })
        );
    }

    #[test]
    fn push_read_kinds_are_closed() {
        for kind in [
            PushReadKind::Preferences,
            PushReadKind::SessionCount,
            PushReadKind::EndpointOwner,
        ] {
            assert_eq!(PushReadKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(PushReadKind::parse("SELECT 1"), None);
    }

    #[test]
    fn retired_notice_kinds_are_rejected() {
        assert_eq!(ReadKind::parse("task-origin"), Some(ReadKind::TaskOrigin));
        assert_eq!(
            ReadKind::parse("notice-delivery-count"),
            Some(ReadKind::NoticeDeliveryCount)
        );
        for retired in ["notices", "notice", "delivery-count"] {
            assert_eq!(ReadKind::parse(retired), None);
        }
        assert_eq!(ReadKind::parse("SELECT 1"), None);
    }
}
