use crate::domain::timeline::{CustomerAccount, CustomerTimelineActor, source_invalid};
use erpx_platform_shared_server::public::{BusinessError, RecordId};
use serde::Serialize;

const DATE_LIMIT: usize = 64;
const ACTION_LIMIT: usize = 500;
const MAX_COUNT: i64 = 1_000_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CustomerSalesSummaryView {
    pub pipeline: bool,
    pub support: bool,
    pub purchase_enforced: bool,
}

impl CustomerSalesSummaryView {
    pub fn from_actor(
        actor: &CustomerTimelineActor,
        support_purchased: bool,
        purchase_enforced: bool,
    ) -> Self {
        Self {
            pipeline: actor.has("commerce.read") && actor.has_module("crm"),
            support: actor.has_module("support")
                && actor.has("support.read")
                && support_purchased,
            purchase_enforced,
        }
    }
}

fn valid_text(value: &str, limit: usize) -> bool {
    !value.is_empty() && value.chars().count() <= limit && !value.chars().any(char::is_control)
}

fn valid_count(value: i64) -> bool {
    (0..=MAX_COUNT).contains(&value)
}

fn valid_id(value: &str) -> bool {
    RecordId::new(value.to_owned()).is_ok()
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct NextFollowup {
    pub id: String,
    #[serde(rename = "dueDate")]
    pub due_date: String,
    pub action: String,
    #[serde(rename = "orderId")]
    pub order_id: String,
}

impl NextFollowup {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.id)
            || !valid_id(&self.order_id)
            || !valid_text(&self.due_date, DATE_LIMIT)
            || !valid_text(&self.action, ACTION_LIMIT)
        {
            return Err(source_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CustomerSalesSummaryFacts {
    pub open_orders: i64,
    pub next_followup: Option<NextFollowup>,
    pub open_opportunities: Option<i64>,
    pub open_support: Option<i64>,
}

impl CustomerSalesSummaryFacts {
    pub fn validate_source(&self, view: CustomerSalesSummaryView) -> Result<(), BusinessError> {
        if !valid_count(self.open_orders)
            || self
                .open_opportunities
                .is_some_and(|value| !valid_count(value) || !view.pipeline)
            || self
                .open_support
                .is_some_and(|value| !valid_count(value) || !view.support)
            || self
                .next_followup
                .as_ref()
                .is_some_and(|value| value.validate().is_err())
        {
            return Err(source_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CustomerSalesSummary {
    pub customer: CustomerAccount,
    #[serde(rename = "nextFollowup")]
    pub next_followup: Option<NextFollowup>,
    #[serde(rename = "openOrders")]
    pub open_orders: i64,
    #[serde(rename = "openOpportunities")]
    pub open_opportunities: Option<i64>,
    #[serde(rename = "openSupport")]
    pub open_support: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;

    fn actor(permissions: &[&str], modules: &[&str]) -> CustomerTimelineActor {
        CustomerTimelineActor {
            user_id: "user-1".into(),
            company_id: CompanyId::new("company-1").expect("company"),
            branch_id: None,
            department_id: None,
            role: "sales_operator".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            modules: modules.iter().map(|value| value.to_string()).collect(),
            assignment_id: "assignment-1".into(),
            expires_at: 10_000,
        }
    }

    fn facts() -> CustomerSalesSummaryFacts {
        CustomerSalesSummaryFacts {
            open_orders: 2,
            next_followup: Some(NextFollowup {
                id: "followup-1".into(),
                due_date: "2026-01-05".into(),
                action: "Call the customer".into(),
                order_id: "order-1".into(),
            }),
            open_opportunities: Some(3),
            open_support: Some(1),
        }
    }

    #[test]
    fn revoked_pipeline_and_support_gates_hide_their_counts() {
        let full = actor(&["commerce.read", "support.read"], &["crm", "support"]);
        let view = CustomerSalesSummaryView::from_actor(&full, true, false);
        assert_eq!(
            view,
            CustomerSalesSummaryView { pipeline: true, support: true, purchase_enforced: false }
        );
        assert!(facts().validate_source(view).is_ok());

        let revoked = actor(&["commerce.read"], &[]);
        let view = CustomerSalesSummaryView::from_actor(&revoked, true, true);
        assert_eq!(
            view,
            CustomerSalesSummaryView { pipeline: false, support: false, purchase_enforced: true }
        );
        assert!(facts().validate_source(view).is_err());

        let mut visible = facts();
        visible.open_opportunities = None;
        visible.open_support = None;
        assert!(visible.validate_source(view).is_ok());
    }

    #[test]
    fn support_count_stays_hidden_without_the_history_purchase() {
        let current = actor(&["commerce.read", "support.read"], &["crm", "support"]);
        assert!(!CustomerSalesSummaryView::from_actor(&current, false, false).support);
        assert!(CustomerSalesSummaryView::from_actor(&current, true, false).support);
        let records_only = actor(&["commerce.read", "records.read"], &["support"]);
        assert!(!CustomerSalesSummaryView::from_actor(&records_only, true, false).support);
    }

    #[test]
    fn invalid_counts_and_followup_text_fail_closed() {
        let view = CustomerSalesSummaryView { pipeline: true, support: true, purchase_enforced: true };
        let mut bad = facts();
        bad.open_orders = -1;
        assert!(bad.validate_source(view).is_err());
        let mut bad = facts();
        bad.next_followup.as_mut().expect("followup").action = "x".repeat(501);
        assert!(bad.validate_source(view).is_err());
        let mut bad = facts();
        bad.next_followup.as_mut().expect("followup").order_id = "bad\u{1}id".into();
        assert!(bad.validate_source(view).is_err());
    }

    #[test]
    fn followup_ids_allow_spaces_percent_and_unicode() {
        let view = CustomerSalesSummaryView { pipeline: true, support: true, purchase_enforced: true };
        for value in ["order 1", " order-1 ", "order%1", "order-é"] {
            let mut ok = facts();
            ok.next_followup.as_mut().expect("followup").order_id = value.into();
            assert!(ok.validate_source(view).is_ok());
            let mut ok = facts();
            ok.next_followup.as_mut().expect("followup").id = value.into();
            assert!(ok.validate_source(view).is_ok());
        }
    }

    #[test]
    fn summary_serializes_the_legacy_field_names() {
        let summary = CustomerSalesSummary {
            customer: CustomerAccount { id: "customer-1".into(), name: "Acme".into(), code: "C-1".into() },
            next_followup: facts().next_followup,
            open_orders: 2,
            open_opportunities: None,
            open_support: Some(1),
        };
        let value = serde_json::to_value(&summary).expect("serialized");
        assert_eq!(value["openOrders"], 2);
        assert_eq!(value["openOpportunities"], serde_json::Value::Null);
        assert_eq!(value["openSupport"], 1);
        assert_eq!(value["nextFollowup"]["dueDate"], "2026-01-05");
        assert_eq!(value["nextFollowup"]["orderId"], "order-1");
    }
}
