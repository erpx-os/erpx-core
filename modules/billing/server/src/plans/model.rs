//! Billing plan revision facts: the `revise-plan` command, its validation
//! rules and its idempotency identity. Platform-admin only, never the
//! Holding owner; revision inserts the next `billing_plans` revision
//! effective next month.
use crate::domain::actor::BillingActor;
use crate::domain::command::{js_trim, request_invalid, result_json, valid_reason};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, HoldingId};
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct RevisePlan {
    pub key: CommandKey,
    pub expected_version: i64,
    pub reason: String,
    pub plan_id: Option<String>,
    pub support_satang: Option<i64>,
    pub plan_revision: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct ValidatedPlanRevision {
    pub plan_id: String,
    pub support_satang: i64,
    pub plan_revision: i64,
}

fn plan_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PLAN_REQUIRED",
        "Choose the plan and new Support price.",
    )
}

pub fn infrastructure_support_zero() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INFRASTRUCTURE_SUPPORT_ZERO",
        "Infrastructure Only must have zero Support.",
    )
}

pub fn plan_version_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PLAN_VERSION_CONFLICT",
        "The plan revision changed. Refresh and review the latest price.",
    )
}

#[derive(Serialize)]
struct Identity<'a> {
    actor: &'a str,
    holding: &'a str,
    action: &'a str,
    input: Value,
}

impl RevisePlan {
    pub fn validate(&self) -> Result<ValidatedPlanRevision, BusinessError> {
        if self.expected_version < 0 || !valid_reason(&self.reason) {
            return Err(request_invalid());
        }
        let plan_id = self.plan_id.as_deref().unwrap_or_default();
        if !matches!(plan_id, "infrastructure" | "standard" | "priority") {
            return Err(plan_required());
        }
        let Some(support_satang) = self.support_satang else {
            return Err(plan_required());
        };
        if !(0..=100_000_000).contains(&support_satang) {
            return Err(request_invalid());
        }
        if plan_id == "infrastructure" && support_satang != 0 {
            return Err(infrastructure_support_zero());
        }
        let Some(plan_revision) = self.plan_revision.filter(|v| *v > 0) else {
            return Err(request_invalid());
        };
        Ok(ValidatedPlanRevision {
            plan_id: plan_id.to_owned(),
            support_satang,
            plan_revision,
        })
    }

    pub fn identity(&self, actor: &BillingActor, target: &HoldingId) -> String {
        serde_json::to_string(&Identity {
            actor: actor.user_id.as_str(),
            holding: target.as_str(),
            action: "revise-plan",
            input: self.details_value(),
        })
        .expect("the Billing revise-plan identity always serializes")
    }

    pub fn details(&self) -> String {
        self.details_value().to_string()
    }

    fn details_value(&self) -> Value {
        serde_json::json!({
            "version": self.expected_version,
            "reason": js_trim(&self.reason),
            "planId": self.plan_id,
            "supportSatang": self.support_satang,
            "planRevision": self.plan_revision,
        })
    }

    pub fn result_json(&self) -> &'static str {
        result_json()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> RevisePlan {
        RevisePlan {
            key: CommandKey::new("billing:revise-plan:1").unwrap(),
            expected_version: 0,
            reason: "Revised support price".into(),
            plan_id: Some("standard".into()),
            support_satang: Some(1_000),
            plan_revision: Some(1),
        }
    }

    fn error(plan: &RevisePlan) -> BusinessError {
        plan.validate().unwrap_err()
    }

    #[test]
    fn standard_revision_passes_at_support_bounds() {
        let validated = plan().validate().unwrap();
        assert_eq!(validated.plan_id, "standard");
        assert_eq!(validated.support_satang, 1_000);
        assert_eq!(validated.plan_revision, 1);
        for support_satang in [0, 100_000_000] {
            let mut command = plan();
            command.support_satang = Some(support_satang);
            assert!(command.validate().is_ok());
        }
    }

    #[test]
    fn negative_version_and_short_reason_are_request_invalid() {
        let mut command = plan();
        command.expected_version = -1;
        let invalid = error(&command);
        assert_eq!(invalid.code, "BILLING_REQUEST_INVALID");
        assert_eq!(invalid.kind, FailureKind::InvalidInput);
        for reason in ["ab", "  ab  "] {
            let mut command = plan();
            command.reason = reason.into();
            assert_eq!(error(&command).code, "BILLING_REQUEST_INVALID");
        }
    }

    #[test]
    fn missing_or_unknown_plan_requires_plan() {
        for plan_id in [
            None,
            Some(String::new()),
            Some("enterprise".into()),
            Some("Standard".into()),
        ] {
            let mut command = plan();
            command.plan_id = plan_id;
            let required = error(&command);
            assert_eq!(required.code, "PLAN_REQUIRED");
            assert_eq!(required.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn missing_support_requires_plan_and_out_of_range_is_invalid() {
        let mut command = plan();
        command.support_satang = None;
        assert_eq!(error(&command).code, "PLAN_REQUIRED");
        for support_satang in [-1, 100_000_001] {
            let mut command = plan();
            command.support_satang = Some(support_satang);
            assert_eq!(error(&command).code, "BILLING_REQUEST_INVALID");
        }
    }

    #[test]
    fn infrastructure_support_must_be_zero() {
        let mut command = plan();
        command.plan_id = Some("infrastructure".into());
        command.support_satang = Some(1);
        let zero = error(&command);
        assert_eq!(zero.code, "INFRASTRUCTURE_SUPPORT_ZERO");
        assert_eq!(zero.kind, FailureKind::Conflict);
        command.support_satang = Some(100_000_001);
        assert_eq!(error(&command).code, "BILLING_REQUEST_INVALID");
        command.support_satang = Some(0);
        assert!(command.validate().is_ok());
    }

    #[test]
    fn plan_revision_must_be_positive() {
        for plan_revision in [None, Some(0), Some(-1)] {
            let mut command = plan();
            command.plan_revision = plan_revision;
            assert_eq!(error(&command).code, "BILLING_REQUEST_INVALID");
        }
    }

    #[test]
    fn identity_binds_actor_holding_action_and_trimmed_reason() {
        let actor = BillingActor {
            user_id: erpx_platform_shared_server::public::UserId::new("u001").unwrap(),
            assignment_id: erpx_platform_shared_server::public::AssignmentId::new("a001").unwrap(),
            holding_id: None,
            platform: true,
            role: "platform_admin".into(),
            expires_at: None,
        };
        let target = HoldingId::new("h001").unwrap();
        let mut command = plan();
        command.reason = "  Revised support price  ".into();
        let identity = command.identity(&actor, &target);
        assert!(identity.contains(r#""actor":"u001""#), "{identity}");
        assert!(identity.contains(r#""holding":"h001""#), "{identity}");
        assert!(identity.contains(r#""action":"revise-plan""#), "{identity}");
        assert_eq!(
            command.details(),
            r#"{"planId":"standard","planRevision":1,"reason":"Revised support price","supportSatang":1000,"version":0}"#
        );
        assert_ne!(
            identity,
            command.identity(&actor, &HoldingId::new("h002").unwrap())
        );
        let mut other_actor = actor.clone();
        other_actor.user_id = erpx_platform_shared_server::public::UserId::new("u002").unwrap();
        assert_ne!(identity, command.identity(&other_actor, &target));
    }
}
