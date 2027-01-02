use crate::lead_candidates::domain::lead_candidate::{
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

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngagementRoi {
    pub finance_posted_revenue_minor: Option<i64>,
    pub linked_cost_minor: Option<i64>,
    pub currency: String,
}

impl EngagementRoi {
    pub fn validate(&self) -> Result<(), BusinessError> {
        let amounts = [
            self.finance_posted_revenue_minor,
            self.linked_cost_minor,
        ];
        if amounts.iter().any(|amount| amount.is_some_and(|value| value < 0))
            || amounts.iter().all(|amount| amount.is_none())
            || self.currency.is_empty()
            || self.currency.chars().count() > 8
            || self.currency.chars().any(|character| !character.is_ascii_alphabetic())
        {
            return Err(source_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CampaignCostFact {
    pub amount_minor: i64,
    pub currency: String,
    pub valid: bool,
}

fn valid_currency(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 8
        && value.chars().all(|character| character.is_ascii_alphabetic())
}

pub fn engagement_roi(costs: &[CampaignCostFact]) -> Result<Option<EngagementRoi>, BusinessError> {
    if costs.is_empty() {
        return Ok(None);
    }
    let mut total: i64 = 0;
    let mut currency: Option<String> = None;
    for cost in costs {
        if !cost.valid || cost.amount_minor <= 0 || !valid_currency(&cost.currency) {
            return Err(source_invalid());
        }
        match &currency {
            None => currency = Some(cost.currency.clone()),
            Some(held) if *held != cost.currency => return Err(source_invalid()),
            _ => {}
        }
        total = total
            .checked_add(cost.amount_minor)
            .ok_or_else(source_invalid)?;
    }
    let roi = EngagementRoi {
        finance_posted_revenue_minor: None,
        linked_cost_minor: Some(total),
        currency: currency.unwrap_or_default(),
    };
    roi.validate()?;
    Ok(Some(roi))
}

pub fn candidate_campaign_id(candidate: &MarketingLeadCandidateRow) -> Result<Option<String>, BusinessError> {
    let attribution: std::collections::BTreeMap<String, String> =
        serde_json::from_str(&candidate.attribution_json).map_err(|_| source_invalid())?;
    Ok(attribution
        .get("campaignId")
        .filter(|value| {
            !value.is_empty()
                && value.chars().count() <= 200
                && !value.chars().any(char::is_control)
        })
        .cloned())
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngagementTimelinePage {
    pub candidate_id: String,
    pub candidate_status: String,
    pub candidate_version: i64,
    pub items: Vec<MarketingEngagementRow>,
    pub next_cursor_version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub roi: Option<EngagementRoi>,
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
        roi: None,
    })
}

pub fn engagement_timeline_page_with_roi(
    candidate: &MarketingLeadCandidateRow,
    rows: Vec<MarketingEngagementRow>,
    query: &EngagementTimelineQuery,
    roi: Option<EngagementRoi>,
) -> Result<EngagementTimelinePage, BusinessError> {
    if let Some(roi) = &roi {
        roi.validate()?;
    }
    let mut page = engagement_timeline_page(candidate, rows, query)?;
    page.roi = roi;
    Ok(page)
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

    fn cost(amount_minor: i64, currency: &str, valid: bool) -> CampaignCostFact {
        CampaignCostFact {
            amount_minor,
            currency: currency.to_owned(),
            valid,
        }
    }

    fn candidate(attribution_json: &str) -> MarketingLeadCandidateRow {
        MarketingLeadCandidateRow {
            id: "cand-1".into(),
            company_id: "company-1".into(),
            branch_id: "branch-1".into(),
            department_id: None,
            form_id: "form-1".into(),
            form_version: 1,
            form_name: "Quote form".into(),
            contact_name: "Som Chai".into(),
            contact_detail: "som@test.example".into(),
            consent_evidence: "consented on call".into(),
            attribution_json: attribution_json.to_owned(),
            brief: "wants a quote".into(),
            status: "pending".into(),
            crm_lead_id: None,
            created_by: "owner".into(),
            reviewed_by: None,
            version: 1,
            created_at: 1,
            updated_at: 1,
        }
    }

    #[test]
    fn roi_absent_without_linked_costs() {
        assert_eq!(engagement_roi(&[]).expect("empty"), None);
    }

    #[test]
    fn roi_sums_valid_linked_costs_in_one_currency() {
        let roi = engagement_roi(&[
            cost(30_000, "THB", true),
            cost(20_000, "THB", true),
        ])
        .expect("valid costs")
        .expect("roi");
        assert_eq!(roi.finance_posted_revenue_minor, None);
        assert_eq!(roi.linked_cost_minor, Some(50_000));
        assert_eq!(roi.currency, "THB");
        let value = serde_json::to_value(&roi).expect("serialize");
        assert_eq!(value["financePostedRevenueMinor"], serde_json::Value::Null);
        assert_eq!(value["linkedCostMinor"], 50_000);
        assert_eq!(value["currency"], "THB");
    }

    #[test]
    fn roi_rejects_invalid_mixed_or_nonpositive_costs() {
        for costs in [
            vec![cost(1, "THB", false)],
            vec![cost(1, "THB", true), cost(1, "USD", true)],
            vec![cost(0, "THB", true)],
            vec![cost(-1, "THB", true)],
            vec![cost(1, "THB1", true)],
            vec![cost(1, "", true)],
        ] {
            assert!(
                engagement_roi(&costs).is_err(),
                "must fail closed: {costs:?}"
            );
        }
    }

    #[test]
    fn roi_validate_rejects_negative_and_amountless_readback() {
        let negative = EngagementRoi {
            finance_posted_revenue_minor: Some(-1),
            linked_cost_minor: None,
            currency: "THB".into(),
        };
        assert!(negative.validate().is_err());
        let amountless = EngagementRoi {
            finance_posted_revenue_minor: None,
            linked_cost_minor: None,
            currency: "THB".into(),
        };
        assert!(amountless.validate().is_err());
    }

    #[test]
    fn campaign_id_comes_from_candidate_attribution() {
        let linked = candidate(r#"{"campaignId":"camp-1","source":"form"}"#);
        assert_eq!(
            candidate_campaign_id(&linked).expect("attribution"),
            Some("camp-1".to_owned())
        );
        let unlinked = candidate(r#"{"source":"form"}"#);
        assert_eq!(candidate_campaign_id(&unlinked).expect("attribution"), None);
        let broken = candidate("not json");
        assert!(candidate_campaign_id(&broken).is_err());
    }

    #[test]
    fn page_serializes_roi_only_when_present() {
        let row = candidate("{}");
        let query = EngagementTimelineQuery::new("cand-1", 50, None).expect("query");
        let plain = engagement_timeline_page(&row, vec![], &query).expect("page");
        let plain_value = serde_json::to_value(&plain).expect("serialize");
        assert!(plain_value.get("roi").is_none(), "{plain_value}");
        let roi = EngagementRoi {
            finance_posted_revenue_minor: None,
            linked_cost_minor: Some(50_000),
            currency: "THB".into(),
        };
        let with_roi =
            engagement_timeline_page_with_roi(&row, vec![], &query, Some(roi)).expect("page");
        let roi_value = serde_json::to_value(&with_roi).expect("serialize");
        assert_eq!(roi_value["roi"]["linkedCostMinor"], 50_000);
        assert_eq!(roi_value["roi"]["currency"], "THB");
    }
}
