//! Pure visit transition and authority policy; facts never confer authority.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Price the retained visit rate on the billing date. Dates are normalized by
/// the ingress/owning sources before this policy is called.
pub fn visit_billing_price(
    rate: i64,
    discount_bps: i64,
    warranty_end: Option<&str>,
    pricing_date: &str,
) -> (i64, i64, bool) {
    let discount = discount_bps.clamp(0, 10000);
    let applied = warranty_end.is_some_and(|end| end >= pricing_date);
    // Preserve JS Number multiplication followed by Math.floor, including
    // the inclusive last warranty day and the original undiscounted rate.
    let amount = if applied {
        ((rate as f64 * (10000 - discount) as f64) / 10000.0).floor() as i64
    } else {
        rate
    };
    (amount, discount, applied)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VisitAction {
    Schedule,
    Dispatch,
    Start,
    Complete,
    Exception,
    Resume,
    Cancel,
    ReleaseBilling,
}
impl VisitAction {
    pub fn operation(self) -> &'static str {
        match self {
            Self::Schedule => "field.order.schedule",
            Self::Dispatch => "field.order.dispatch",
            Self::Start => "field.order.start",
            Self::Complete => "field.order.complete",
            Self::Exception => "field.order.exception",
            Self::Resume => "field.order.resume",
            Self::Cancel => "field.order.cancel",
            Self::ReleaseBilling => "field.order.release-billing",
        }
    }
    pub fn status(self) -> &'static str {
        match self {
            Self::Schedule => "scheduled",
            Self::Dispatch => "dispatched",
            Self::Start => "in_visit",
            Self::Complete => "completed",
            Self::Exception => "exception",
            Self::Resume => "in_visit",
            Self::Cancel => "cancelled",
            Self::ReleaseBilling => "billed",
        }
    }
    pub fn allows_state(self, state: &str) -> bool {
        match self {
            Self::Schedule => matches!(state, "open" | "scheduled"),
            Self::Dispatch => state == "scheduled",
            Self::Start => state == "dispatched",
            Self::Complete => state == "in_visit",
            Self::Exception => matches!(state, "dispatched" | "in_visit"),
            Self::Resume => state == "exception",
            Self::Cancel => matches!(state, "open" | "scheduled" | "dispatched" | "exception"),
            Self::ReleaseBilling => state == "completed",
        }
    }
}
pub struct VisitAuthorityFacts<'a> {
    pub technician_user_id: &'a str,
    pub actor_user_id: &'a str,
    pub technician_eligible: bool,
    pub reviewer_eligible: bool,
    pub selected_can_review: bool,
    pub state: &'a str,
}
pub fn require_visit_authority(
    facts: &VisitAuthorityFacts<'_>,
    action: VisitAction,
) -> Result<(), BusinessError> {
    let own = facts.technician_user_id == facts.actor_user_id && facts.technician_eligible;
    let manage = facts.selected_can_review && facts.reviewer_eligible;
    if !own && !manage {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FIELD_SERVICE_OWNER_REQUIRED",
            "The technician or an eligible reviewer must perform this action.",
        ));
    }
    if !action.allows_state(facts.state) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "FIELD_SERVICE_STATE_CHANGED",
            "Refresh the service order before continuing.",
        ));
    }
    if action == VisitAction::ReleaseBilling && !manage {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "INDEPENDENT_BILLING_RELEASE_REQUIRED",
            "A different eligible reviewer must release billing.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transition_states_and_exact_user_authority() {
        let mut facts = VisitAuthorityFacts {
            technician_user_id: "tech",
            actor_user_id: "tech",
            technician_eligible: true,
            reviewer_eligible: false,
            selected_can_review: false,
            state: "open",
        };
        assert!(require_visit_authority(&facts, VisitAction::Schedule).is_ok());
        assert!(require_visit_authority(&facts, VisitAction::Dispatch).is_err());
        facts.state = "scheduled";
        assert!(require_visit_authority(&facts, VisitAction::Dispatch).is_ok());
        facts.state = "dispatched";
        assert!(require_visit_authority(&facts, VisitAction::Start).is_ok());
        facts.actor_user_id = "person-alias";
        assert!(require_visit_authority(&facts, VisitAction::Start).is_err());
        facts.technician_eligible = false;
        facts.selected_can_review = true;
        facts.reviewer_eligible = true;
        assert!(require_visit_authority(&facts, VisitAction::Start).is_ok());
        facts.reviewer_eligible = false;
        assert!(require_visit_authority(&facts, VisitAction::Start).is_err());
    }
    fn facts(state: &'static str) -> VisitAuthorityFacts<'_> {
        VisitAuthorityFacts {
            technician_user_id: "tech",
            actor_user_id: "tech",
            technician_eligible: true,
            reviewer_eligible: false,
            selected_can_review: false,
            state,
        }
    }
    #[test]
    fn visit_recovery_and_completion_transitions() {
        let mut f = facts("in_visit");
        assert!(require_visit_authority(&f, VisitAction::Complete).is_ok());
        assert!(require_visit_authority(&f, VisitAction::Exception).is_ok());
        assert!(require_visit_authority(&f, VisitAction::Resume).is_err());
        assert!(require_visit_authority(&f, VisitAction::Cancel).is_err());
        f.state = "dispatched";
        assert!(require_visit_authority(&f, VisitAction::Exception).is_ok());
        assert!(require_visit_authority(&f, VisitAction::Complete).is_err());
        assert!(require_visit_authority(&f, VisitAction::Cancel).is_ok());
        f.state = "exception";
        assert!(require_visit_authority(&f, VisitAction::Resume).is_ok());
        assert!(require_visit_authority(&f, VisitAction::Cancel).is_ok());
        assert!(require_visit_authority(&f, VisitAction::Exception).is_err());
        for state in ["open", "scheduled"] {
            f.state = state;
            assert!(require_visit_authority(&f, VisitAction::Cancel).is_ok());
        }
        f.state = "completed";
        assert!(require_visit_authority(&f, VisitAction::Cancel).is_err());
        assert!(require_visit_authority(&f, VisitAction::Complete).is_err());
    }
    #[test]
    fn release_billing_requires_independent_reviewer() {
        let mut f = facts("completed");
        let error = require_visit_authority(&f, VisitAction::ReleaseBilling).unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "INDEPENDENT_BILLING_RELEASE_REQUIRED");
        f.actor_user_id = "stranger";
        let error = require_visit_authority(&f, VisitAction::ReleaseBilling).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FIELD_SERVICE_OWNER_REQUIRED");
        f.selected_can_review = true;
        f.reviewer_eligible = true;
        assert!(require_visit_authority(&f, VisitAction::ReleaseBilling).is_ok());
        f.state = "in_visit";
        let error = require_visit_authority(&f, VisitAction::ReleaseBilling).unwrap_err();
        assert_eq!(error.code, "FIELD_SERVICE_STATE_CHANGED");
    }
    #[test]
    fn visit_action_wire_and_status_match_server_contract() {
        let cases = [
            (VisitAction::Schedule, "field.order.schedule", "scheduled"),
            (VisitAction::Dispatch, "field.order.dispatch", "dispatched"),
            (VisitAction::Start, "field.order.start", "in_visit"),
            (VisitAction::Complete, "field.order.complete", "completed"),
            (VisitAction::Exception, "field.order.exception", "exception"),
            (VisitAction::Resume, "field.order.resume", "in_visit"),
            (VisitAction::Cancel, "field.order.cancel", "cancelled"),
            (
                VisitAction::ReleaseBilling,
                "field.order.release-billing",
                "billed",
            ),
        ];
        for (action, operation, status) in cases {
            assert_eq!(action.operation(), operation);
            assert_eq!(action.status(), status);
        }
    }
    #[test]
    fn visit_billing_price_warranty_boundary_and_floor() {
        assert_eq!(
            visit_billing_price(150_000, 2500, None, "2026-01-15"),
            (150_000, 2500, false)
        );
        assert_eq!(
            visit_billing_price(150_000, 2500, Some("2026-01-15"), "2026-01-15"),
            (112_500, 2500, true)
        );
        assert_eq!(
            visit_billing_price(150_000, 2500, Some("2026-01-14"), "2026-01-15"),
            (150_000, 2500, false)
        );
        assert_eq!(
            visit_billing_price(999, 3333, Some("2026-12-31"), "2026-01-15"),
            (666, 3333, true)
        );
        assert_eq!(
            visit_billing_price(150_000, 15_000, Some("2026-12-31"), "2026-01-15"),
            (0, 10_000, true)
        );
        assert_eq!(
            visit_billing_price(150_000, -500, Some("2026-12-31"), "2026-01-15"),
            (150_000, 0, true)
        );
    }
}
