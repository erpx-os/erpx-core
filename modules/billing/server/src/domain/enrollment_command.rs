//! Native Billing Hosted enrollment commands: `change-plan`,
//! `cancel-hosted`, `withdraw`.
//!
//! All three are retained TypeScript non-admin actions: the Holding owner
//! only (never a Platform actor), exactly as the retained gate rejected
//! Platform actors for non-`adminActions`. None calls Stripe: each schedules
//! one pending change on the active `billing_enrollments` row for the next
//! month-end (`change-plan` sets the pending plan, `cancel-hosted` sets
//! pending end, `withdraw` clears any scheduled change immediately).
use super::actor::BillingActor;
use super::command::{js_trim, request_invalid, result_json, valid_reason};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, HoldingId};
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct ChangePlan {
    pub key: CommandKey,
    pub expected_version: i64,
    pub reason: String,
    pub plan_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CancelHosted {
    pub key: CommandKey,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct Withdraw {
    pub key: CommandKey,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub enum EnrollmentCommand {
    ChangePlan(ChangePlan),
    CancelHosted(CancelHosted),
    Withdraw(Withdraw),
}

/// The one pending change the retained command schedules on the enrollment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedEnrollmentChange {
    pub pending_plan: Option<String>,
    pub pending_end: bool,
}

pub fn not_enrolled() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "NOT_ENROLLED",
        "No active Hosted service.",
    )
}

pub fn enrollment_plan_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PLAN_REQUIRED",
        "Choose a plan.",
    )
}

#[derive(Serialize)]
struct Identity<'a> {
    actor: &'a str,
    holding: &'a str,
    action: &'a str,
    input: Value,
}

impl EnrollmentCommand {
    pub fn action(&self) -> &'static str {
        match self {
            Self::ChangePlan(_) => "change-plan",
            Self::CancelHosted(_) => "cancel-hosted",
            Self::Withdraw(_) => "withdraw",
        }
    }

    pub fn key(&self) -> &CommandKey {
        match self {
            Self::ChangePlan(c) => &c.key,
            Self::CancelHosted(c) => &c.key,
            Self::Withdraw(c) => &c.key,
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::ChangePlan(c) => c.expected_version,
            Self::CancelHosted(c) => c.expected_version,
            Self::Withdraw(c) => c.expected_version,
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::ChangePlan(c) => &c.reason,
            Self::CancelHosted(c) => &c.reason,
            Self::Withdraw(c) => &c.reason,
        }
    }

    pub fn validate(&self) -> Result<ValidatedEnrollmentChange, BusinessError> {
        if self.expected_version() < 0 || !valid_reason(self.reason()) {
            return Err(request_invalid());
        }
        match self {
            Self::ChangePlan(c) => {
                let plan_id = c.plan_id.as_deref().unwrap_or_default();
                if !matches!(plan_id, "infrastructure" | "standard" | "priority") {
                    return Err(enrollment_plan_required());
                }
                Ok(ValidatedEnrollmentChange {
                    pending_plan: Some(plan_id.to_owned()),
                    pending_end: false,
                })
            }
            Self::CancelHosted(_) => Ok(ValidatedEnrollmentChange {
                pending_plan: None,
                pending_end: true,
            }),
            Self::Withdraw(_) => Ok(ValidatedEnrollmentChange {
                pending_plan: None,
                pending_end: false,
            }),
        }
    }

    pub fn identity(&self, actor: &BillingActor, target: &HoldingId) -> String {
        serde_json::to_string(&Identity {
            actor: actor.user_id.as_str(),
            holding: target.as_str(),
            action: self.action(),
            input: self.details_value(),
        })
        .expect("the Billing enrollment identity always serializes")
    }

    pub fn details(&self) -> String {
        self.details_value().to_string()
    }

    fn details_value(&self) -> Value {
        match self {
            Self::ChangePlan(c) => serde_json::json!({
                "version": c.expected_version,
                "reason": js_trim(&c.reason),
                "planId": c.plan_id,
            }),
            Self::CancelHosted(c) => serde_json::json!({
                "version": c.expected_version,
                "reason": js_trim(&c.reason),
            }),
            Self::Withdraw(c) => serde_json::json!({
                "version": c.expected_version,
                "reason": js_trim(&c.reason),
            }),
        }
    }

    pub fn result_json(&self) -> &'static str {
        result_json()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> CommandKey {
        CommandKey::new("billing:enroll:1").unwrap()
    }

    #[test]
    fn change_plan_requires_a_known_plan() {
        for plan_id in [None, Some(String::new()), Some("enterprise".into())] {
            let command = EnrollmentCommand::ChangePlan(ChangePlan {
                key: key(),
                expected_version: 2,
                reason: "Switch to priority support".into(),
                plan_id,
            });
            let error = command.validate().unwrap_err();
            assert_eq!(error.code, "PLAN_REQUIRED");
        }
        let command = EnrollmentCommand::ChangePlan(ChangePlan {
            key: key(),
            expected_version: 2,
            reason: "Switch to priority support".into(),
            plan_id: Some("priority".into()),
        });
        assert_eq!(
            command.validate().unwrap(),
            ValidatedEnrollmentChange {
                pending_plan: Some("priority".into()),
                pending_end: false,
            }
        );
    }

    #[test]
    fn cancel_and_withdraw_schedule_the_retained_pending_change() {
        let cancel = EnrollmentCommand::CancelHosted(CancelHosted {
            key: key(),
            expected_version: 0,
            reason: "Cancel hosted service".into(),
        });
        assert_eq!(
            cancel.validate().unwrap(),
            ValidatedEnrollmentChange {
                pending_plan: None,
                pending_end: true,
            }
        );
        let withdraw = EnrollmentCommand::Withdraw(Withdraw {
            key: key(),
            expected_version: 0,
            reason: "Withdraw pending change".into(),
        });
        assert_eq!(
            withdraw.validate().unwrap(),
            ValidatedEnrollmentChange {
                pending_plan: None,
                pending_end: false,
            }
        );
    }

    #[test]
    fn short_reason_and_negative_version_are_invalid() {
        let command = EnrollmentCommand::Withdraw(Withdraw {
            key: key(),
            expected_version: -1,
            reason: "no".into(),
        });
        assert_eq!(command.validate().unwrap_err().code, "BILLING_REQUEST_INVALID");
    }

    #[test]
    fn identity_names_the_action() {
        let actor = BillingActor {
            user_id: erpx_platform_shared_server::public::UserId::new("u001").unwrap(),
            assignment_id: erpx_platform_shared_server::public::AssignmentId::new("a001")
                .unwrap(),
            holding_id: Some(HoldingId::new("h001").unwrap()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        };
        let target = HoldingId::new("h001").unwrap();
        let command = EnrollmentCommand::CancelHosted(CancelHosted {
            key: key(),
            expected_version: 1,
            reason: "Cancel hosted service".into(),
        });
        let identity = command.identity(&actor, &target);
        assert!(identity.contains("\"action\":\"cancel-hosted\""), "{identity}");
    }
}
