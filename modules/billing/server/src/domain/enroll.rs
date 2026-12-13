//! Native Billing `enroll` command facts.
//!
//! `enroll` creates the first Hosted enrollment for a Holding. It is the
//! counterpart of the already-native `change-plan` / `cancel-hosted` /
//! `withdraw` commands (`domain/enrollment_command.rs`): a retained
//! TypeScript non-admin action, so the Holding owner only (never a Platform
//! actor), exactly as the retained gate rejected Platform actors for
//! non-`adminActions`. The application gate is therefore
//! `require_target_command`, the same gate its enrollment siblings use.
//!
//! Unlike those siblings, `enroll` does call Stripe: the retained command
//! mints a customer when the account has none and then reviews the legacy
//! subscription history (`status=all`) before inserting the enrollment.
//! Both provider steps are composition ports in the application layer; the
//! pure legacy judgement lives here so its retained failure codes and
//! messages stay byte-exact.
use super::actor::BillingActor;
use super::command::{js_trim, request_invalid, result_json, valid_reason};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, HoldingId};
use serde::Serialize;
use serde_json::Value;

pub const ENROLL_ACTION: &str = "enroll";

#[derive(Clone, Debug)]
pub struct Enroll {
    pub key: CommandKey,
    pub expected_version: i64,
    pub reason: String,
    pub plan_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedEnroll {
    pub plan_id: String,
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn already_enrolled() -> BusinessError {
    conflict("ALREADY_ENROLLED", "A Hosted enrollment already exists.")
}

/// The retained `enroll` case names a missing plan with its own message;
/// it differs from the `change-plan` sibling's "Choose a plan.".
pub fn plan_required() -> BusinessError {
    conflict("PLAN_REQUIRED", "Choose a Support plan.")
}

pub fn legacy_review_required() -> BusinessError {
    conflict(
        "LEGACY_REVIEW_REQUIRED",
        "Review the full legacy Subscription history in Stripe before enrolling.",
    )
}

pub fn legacy_active() -> BusinessError {
    conflict(
        "LEGACY_ACTIVE",
        "Cancel the legacy test Subscription through Stripe before enrolling.",
    )
}

pub fn stripe_subscriptions_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STRIPE_SUBSCRIPTIONS_PORT_UNAVAILABLE",
        "Stripe subscription history is not implemented in the native Billing \
         owner; configure a Stripe subscriptions port before enrolling.",
    )
}

/// The retained legacy-subscription judgement, in retained order: a paged
/// (`has_more`) history must be reviewed in Stripe first, then any
/// subscription whose status is not `canceled` or `incomplete_expired`
/// blocks enrollment. `statuses` carries each subscription's
/// `String(status)` projection, exactly as the retained
/// `String(s.status)` comparison saw it (a missing status therefore
/// blocks, as `"undefined"` is not an allowed status).
pub fn judge_legacy_subscriptions(has_more: bool, statuses: &[String]) -> Result<(), BusinessError> {
    if has_more {
        return Err(legacy_review_required());
    }
    if statuses
        .iter()
        .any(|status| !matches!(status.as_str(), "canceled" | "incomplete_expired"))
    {
        return Err(legacy_active());
    }
    Ok(())
}

#[derive(Serialize)]
struct Identity<'a> {
    actor: &'a str,
    holding: &'a str,
    action: &'a str,
    input: Value,
}

impl Enroll {
    pub fn validate(&self) -> Result<ValidatedEnroll, BusinessError> {
        if self.expected_version < 0 || !valid_reason(&self.reason) {
            return Err(request_invalid());
        }
        // The retained TS route rejects a plan outside the three Support
        // plans at its zod enum; natively a missing or unknown plan keeps
        // the retained case's own conflict, as the native `change-plan`
        // sibling already does for its plan field.
        let plan_id = self.plan_id.as_deref().unwrap_or_default();
        if !matches!(plan_id, "infrastructure" | "standard" | "priority") {
            return Err(plan_required());
        }
        Ok(ValidatedEnroll {
            plan_id: plan_id.to_owned(),
        })
    }

    pub fn identity(&self, actor: &BillingActor, target: &HoldingId) -> String {
        serde_json::to_string(&Identity {
            actor: actor.user_id.as_str(),
            holding: target.as_str(),
            action: ENROLL_ACTION,
            input: self.details_value(),
        })
        .expect("the Billing enroll identity always serializes")
    }

    pub fn details(&self) -> String {
        self.details_value().to_string()
    }

    fn details_value(&self) -> Value {
        serde_json::json!({
            "version": self.expected_version,
            "reason": js_trim(&self.reason),
            "planId": self.plan_id,
        })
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

    fn enroll(plan_id: Option<&str>) -> Enroll {
        Enroll {
            key: key(),
            expected_version: 2,
            reason: "Start hosted support".into(),
            plan_id: plan_id.map(str::to_owned),
        }
    }

    #[test]
    fn missing_or_unknown_plan_keeps_the_retained_conflict() {
        for plan_id in [None, Some(""), Some("enterprise"), Some("platform_usage")] {
            let error = enroll(plan_id).validate().unwrap_err();
            assert_eq!(error.code, "PLAN_REQUIRED");
            assert_eq!(error.message, "Choose a Support plan.");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        assert_eq!(
            enroll(Some("standard")).validate().unwrap(),
            ValidatedEnroll {
                plan_id: "standard".into()
            }
        );
    }

    #[test]
    fn short_reason_and_negative_version_are_invalid() {
        let mut command = enroll(Some("standard"));
        command.reason = "no".into();
        assert_eq!(command.validate().unwrap_err().code, "BILLING_REQUEST_INVALID");
        let mut command = enroll(Some("standard"));
        command.expected_version = -1;
        assert_eq!(command.validate().unwrap_err().code, "BILLING_REQUEST_INVALID");
    }

    #[test]
    fn legacy_judgement_keeps_retained_order_and_codes() {
        // Paging wins over any status, exactly as retained.
        let error = judge_legacy_subscriptions(
            true,
            &["active".to_owned()],
        )
        .unwrap_err();
        assert_eq!(error.code, "LEGACY_REVIEW_REQUIRED");
        assert_eq!(
            error.message,
            "Review the full legacy Subscription history in Stripe before enrolling."
        );
        for statuses in [
            vec!["active".to_owned()],
            vec!["canceled".to_owned(), "trialing".to_owned()],
            vec!["undefined".to_owned()],
        ] {
            let error = judge_legacy_subscriptions(false, &statuses).unwrap_err();
            assert_eq!(error.code, "LEGACY_ACTIVE");
            assert_eq!(
                error.message,
                "Cancel the legacy test Subscription through Stripe before enrolling."
            );
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        assert!(judge_legacy_subscriptions(false, &[]).is_ok());
        assert!(judge_legacy_subscriptions(
            false,
            &["canceled".to_owned(), "incomplete_expired".to_owned()]
        )
        .is_ok());
    }

    #[test]
    fn identity_names_the_action_and_plan() {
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
        let identity = enroll(Some("priority")).identity(&actor, &target);
        assert!(identity.contains("\"action\":\"enroll\""), "{identity}");
        assert!(identity.contains("\"planId\":\"priority\""), "{identity}");
        // `serde_json::Value` objects serialize in sorted-key order, the
        // same rendering every native sibling command's audit details use.
        assert_eq!(
            enroll(Some("priority")).details(),
            r#"{"planId":"priority","reason":"Start hosted support","version":2}"#
        );
        assert_eq!(
            enroll(None).details(),
            r#"{"planId":null,"reason":"Start hosted support","version":2}"#
        );
    }
}
