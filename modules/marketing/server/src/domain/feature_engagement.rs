use crate::domain::lead_candidate::{
    HISTORY_LIMIT, MarketingEngagementRow, MarketingLeadActionInput, MarketingLeadCandidateRow,
    invalid, js_trim, source_invalid,
};
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const TIMELINE_DEFAULT_LIMIT: usize = 50;
pub const TIMELINE_MAX_LIMIT: usize = HISTORY_LIMIT;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EngagementTimelineQuery {
    pub candidate_id: String,
    pub limit: usize,
    pub cursor_version: Option<i64>,
}

impl EngagementTimelineQuery {
    pub fn new(candidate_id: &str, limit: usize, cursor_version: Option<i64>) -> Result<Self, BusinessError> {
        let query = Self {
            candidate_id: candidate_id.to_owned(),
            limit,
            cursor_version,
        };
        query.validate()?;
        Ok(query)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.candidate_id.is_empty()
            || self.candidate_id.chars().count() > 200
            || self.candidate_id.chars().any(char::is_control)
            || !(1..=TIMELINE_MAX_LIMIT).contains(&self.limit)
            || self
                .cursor_version
                .is_some_and(|version| !(1..=9_007_199_254_740_991).contains(&version))
        {
            return Err(invalid(
                "ENGAGEMENT_TIMELINE_QUERY_INVALID",
                "Review the engagement timeline request.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngagementTimelinePage {
    pub candidate_id: String,
    pub candidate_status: String,
    pub candidate_version: i64,
    pub items: Vec<MarketingEngagementRow>,
    pub next_cursor_version: Option<i64>,
}

pub fn engagement_timeline_page(
    candidate: &MarketingLeadCandidateRow,
    mut rows: Vec<MarketingEngagementRow>,
    query: &EngagementTimelineQuery,
) -> Result<EngagementTimelinePage, BusinessError> {
    query.validate()?;
    if candidate.id != query.candidate_id {
        return Err(source_invalid());
    }
    let mut seen = BTreeSet::new();
    for row in &rows {
        row.validate(&query.candidate_id)?;
        if !seen.insert(row.version) {
            return Err(source_invalid());
        }
    }
    rows.sort_by(|left, right| {
        right
            .version
            .cmp(&left.version)
            .then_with(|| right.created_at.cmp(&left.created_at))
            .then_with(|| right.id.cmp(&left.id))
    });
    let mut items: Vec<MarketingEngagementRow> = rows
        .into_iter()
        .filter(|row| query.cursor_version.is_none_or(|cursor| row.version < cursor))
        .collect();
    let next_cursor_version = if items.len() > query.limit {
        items.get(query.limit - 1).map(|row| row.version)
    } else {
        None
    };
    items.truncate(query.limit);
    Ok(EngagementTimelinePage {
        candidate_id: candidate.id.clone(),
        candidate_status: candidate.status.clone(),
        candidate_version: candidate.version,
        items,
        next_cursor_version,
    })
}

pub const ENGAGEMENT_EVENT_LIMIT: usize = 80;
pub const ENGAGEMENT_REASON_LIMIT: usize = 3_000;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordEngagementCommand {
    pub expected_version: i64,
    pub event_type: String,
    pub channel: String,
    pub reason: String,
}

impl RecordEngagementCommand {
    pub fn new(
        expected_version: i64,
        event_type: String,
        channel: String,
        reason: String,
    ) -> Result<Self, BusinessError> {
        let command = Self {
            expected_version,
            event_type,
            channel,
            reason,
        };
        command.validate()?;
        Ok(command)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if !(1..=9_007_199_254_740_991).contains(&self.expected_version)
            || !timeline_text_valid(&self.reason, 3, ENGAGEMENT_REASON_LIMIT)
        {
            return Err(invalid(
                "MARKETING_CANDIDATE_ACTION_INVALID",
                "Review the candidate action.",
            ));
        }
        if !timeline_text_valid(&self.event_type, 2, ENGAGEMENT_EVENT_LIMIT)
            || !timeline_text_valid(&self.channel, 2, ENGAGEMENT_EVENT_LIMIT)
        {
            return Err(invalid(
                "ENGAGEMENT_DETAIL_REQUIRED",
                "Event type and channel are required.",
            ));
        }
        Ok(())
    }

    pub fn action_input(&self) -> MarketingLeadActionInput {
        MarketingLeadActionInput {
            action: "record-engagement".to_owned(),
            expected_version: self.expected_version,
            reason: self.reason.clone(),
            event_type: Some(self.event_type.clone()),
            channel: Some(self.channel.clone()),
            due_date: None,
        }
    }
}

pub fn timeline_text_valid(value: &str, min: usize, max: usize) -> bool {
    let count = js_trim(value).chars().count();
    (min..=max).contains(&count) && !value.contains('\0')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command() -> RecordEngagementCommand {
        RecordEngagementCommand {
            expected_version: 3,
            event_type: "call".into(),
            channel: "phone".into(),
            reason: "Called the lead".into(),
        }
    }

    #[test]
    fn typed_command_validates_and_converts_to_owner_action() {
        let built = command();
        built.validate().expect("valid command");
        let input = built.action_input();
        assert_eq!(input.action, "record-engagement");
        assert_eq!(input.expected_version, 3);
        assert_eq!(input.event_type.as_deref(), Some("call"));
        assert_eq!(input.channel.as_deref(), Some("phone"));
        assert_eq!(input.reason, "Called the lead");
        assert_eq!(input.due_date, None);
    }

    #[test]
    fn typed_command_rejects_bad_version_and_short_detail() {
        let mut bad = command();
        bad.expected_version = 0;
        assert_eq!(
            bad.validate().expect_err("version").code,
            "MARKETING_CANDIDATE_ACTION_INVALID"
        );
        let mut bad = command();
        bad.event_type = "c".into();
        assert_eq!(
            bad.validate().expect_err("event type").code,
            "ENGAGEMENT_DETAIL_REQUIRED"
        );
        let mut bad = command();
        bad.channel = "p".into();
        assert_eq!(
            bad.validate().expect_err("channel").code,
            "ENGAGEMENT_DETAIL_REQUIRED"
        );
        let mut bad = command();
        bad.reason = "no".into();
        assert_eq!(
            bad.validate().expect_err("reason").code,
            "MARKETING_CANDIDATE_ACTION_INVALID"
        );
    }

    #[test]
    fn typed_command_rejects_action_discriminator_and_unknown_fields() {
        let with_action = r#"{"action":"record-engagement","expectedVersion":3,"eventType":"call","channel":"phone","reason":"Called the lead"}"#;
        assert!(serde_json::from_str::<RecordEngagementCommand>(with_action).is_err());
        let unknown = r#"{"expectedVersion":3,"eventType":"call","channel":"phone","reason":"Called the lead","dueDate":"2026-01-01"}"#;
        assert!(serde_json::from_str::<RecordEngagementCommand>(unknown).is_err());
        let plain = r#"{"expectedVersion":3,"eventType":"call","channel":"phone","reason":"Called the lead"}"#;
        assert_eq!(
            serde_json::from_str::<RecordEngagementCommand>(plain).expect("plain"),
            command()
        );
    }
}
