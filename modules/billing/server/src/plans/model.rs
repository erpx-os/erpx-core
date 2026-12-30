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
