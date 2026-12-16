//! Portable Support SLA breach-alert work rows. No database, HTTP or purchase
//! effect is reachable here. The fields mirror the retained TypeScript
//! `SupportAlert` rows (`support-sla-alerts.ts`) exactly; `can_ack` is the raw
//! owner count and the `support.sla` settle-existing purchase fact travels
//! beside the rows for the caller (Work Projection) to intersect.
use serde::{Deserialize, Serialize};

/// Already-authorized reader facts. Purchase settlement is supplied by the
/// caller; row visibility is still enforced by the registered owner SQL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaAlertWorkScope {
    pub company_id: String,
    pub user_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub support_read: bool,
    /// `support.sla` purchase `settleExisting`; `None` is disabled mode or no
    /// purchase requirement, which leaves the raw rows untouched.
    pub settle_existing: Option<bool>,
}

/// One owner alert row handed from the SQL adapter to the application layer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlaAlertWorkRow {
    pub id: String,
    pub ticket_id: String,
    pub title: String,
    pub source_version: i64,
    pub breached_at: i64,
    pub detected_at: i64,
    pub version: i64,
    pub acknowledged_by: Option<String>,
    pub acknowledged_at: Option<i64>,
    pub reason: Option<String>,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// Raw acknowledgement eligibility count for the current actor (0 or 1).
    /// The purchase settle-existing gate is carried separately on
    /// [`SlaAlertWorkRows`]; this count is never zeroed by the owner read.
    pub can_ack: i64,
    /// Eligible Support managers for the ticket scope.
    pub recipients: i64,
}

impl SlaAlertWorkRow {
    /// Retained `!!r.acknowledged_by` fact; an empty owner string is open.
    pub fn acknowledged(&self) -> bool {
        self.acknowledged_by
            .as_deref()
            .is_some_and(|value| !value.is_empty())
    }
}

/// One bound alert read: the scoped rows plus the `support.sla` purchase
/// settle-existing fact, passed through unchanged from the scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlaAlertWorkRows {
    pub rows: Vec<SlaAlertWorkRow>,
    pub settle_existing: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(acknowledged_by: Option<&str>) -> SlaAlertWorkRow {
        SlaAlertWorkRow {
            id: "alert-1".into(),
            ticket_id: "ticket-1".into(),
            title: "Printer offline".into(),
            source_version: 2,
            breached_at: 100,
            detected_at: 200,
            version: 1,
            acknowledged_by: acknowledged_by.map(str::to_owned),
            acknowledged_at: None,
            reason: None,
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            can_ack: 1,
            recipients: 2,
        }
    }

    #[test]
    fn acknowledgement_fact_matches_the_retained_mapping() {
        assert!(!row(None).acknowledged());
        assert!(!row(Some("")).acknowledged());
        assert!(row(Some("manager")).acknowledged());
    }

    #[test]
    fn row_serializes_with_the_retained_snake_case_keys() {
        let value = serde_json::to_value(row(None)).unwrap();
        assert_eq!(value["id"], "alert-1");
        assert_eq!(value["ticket_id"], "ticket-1");
        assert_eq!(value["title"], "Printer offline");
        assert_eq!(value["breached_at"], 100);
        assert_eq!(value["detected_at"], 200);
        assert_eq!(value["can_ack"], 1);
        assert_eq!(value["recipients"], 2);
        assert!(value["acknowledged_by"].is_null());
        assert!(value["acknowledged_at"].is_null());
        assert_eq!(value["company_id"], "company");
    }
}
