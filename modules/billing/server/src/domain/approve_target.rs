//! Native Billing `approve-target` command facts and the pure
//! `advanceBilling` calendar math.
//!
//! The gate mirrors the retained TypeScript command: `approve-target` is a
//! platform-admin action (`adminActions` in the retained command), and the
//! native sibling admin commands use `require_cost_command`, so that is the
//! actor gate at the application boundary. This module is pure: it validates
//! the command, computes prorated support, builds the sandbox invoice lines
//! and names every retained failure code. It never reads or writes Control,
//! mints a Stripe customer, issues an invoice or queues a job; the
//! application loop and PostgreSQL adapter own those effects.
use super::actor::BillingActor;
use super::command::{js_trim, request_invalid, result_json, valid_reason};
use super::target::TargetRatedLine;
use super::target_pricing::{MAX_SAFE_INTEGER, month_bounds};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, HoldingId};
use serde::Serialize;
use serde_json::Value;

const DAY: i64 = 86_400_000;
const BANGKOK_OFFSET: i64 = 7 * 60 * 60 * 1_000;

pub const APPROVE_TARGET_ACTION: &str = "approve-target";
pub const ADVANCE_MAX_ITERATIONS: usize = 1200;

#[derive(Clone, Debug)]
pub struct ApproveTarget {
    pub key: CommandKey,
    pub expected_version: i64,
    pub reason: String,
    pub target_month: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedApproveTarget {
    pub target_month: String,
}

/// The locked active enrollment row the advance loop consumes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdvanceEnrollment {
    pub id: String,
    pub plan_id: String,
    pub started_at: i64,
    pub pending_plan: Option<String>,
    pub pending_end: bool,
    pub effective_at: Option<i64>,
}

/// The effective `billing_plans` revision for one advance month.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdvancePlan {
    pub id: String,
    pub revision: i64,
    pub support_satang: i64,
}

/// One sandbox invoice line, in the retained `InvoiceLine` wire shape.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TargetInvoiceLine {
    pub description: String,
    pub amount: i64,
    pub start: i64,
    pub end: i64,
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn target_month_required() -> BusinessError {
    conflict("TARGET_MONTH_REQUIRED", "Choose a target billing month.")
}

pub fn target_shadow_only() -> BusinessError {
    conflict(
        "TARGET_SHADOW_ONLY",
        "This Holding is configured for shadow rating only.",
    )
}

pub fn target_rollout_not_ready() -> BusinessError {
    conflict(
        "TARGET_ROLLOUT_NOT_READY",
        "This Holding needs Sandbox test designation or approved rollout evidence.",
    )
}

pub fn target_period_incomplete(missing: &[String]) -> BusinessError {
    // The retained message names every missing input; `BusinessError`
    // messages are `&'static str`, so the bounded joined list is leaked
    // once per rejected approval (the list comes from the rated domain).
    let message: &'static str =
        Box::leak(format!("Hold the entire invoice: {}.", missing.join(", ")).into_boxed_str());
    BusinessError::new(FailureKind::Conflict, "TARGET_PERIOD_INCOMPLETE", message)
}

pub fn already_issued() -> BusinessError {
    conflict("ALREADY_ISSUED", "The target period is already approved.")
}

pub fn legacy_enrollment_active() -> BusinessError {
    conflict(
        "LEGACY_ENROLLMENT_ACTIVE",
        "Close the grandfathered Support enrollment before switching a month to target billing.",
    )
}

pub fn month_already_invoiced() -> BusinessError {
    conflict(
        "MONTH_ALREADY_INVOICED",
        "This Holding already has an invoice for the month.",
    )
}

pub fn target_period_missing() -> BusinessError {
    conflict(
        "TARGET_PERIOD_MISSING",
        "The target service period is not closed.",
    )
}

pub fn consent_required() -> BusinessError {
    conflict(
        "CONSENT_REQUIRED",
        "Auto-pay needs a saved card and consent.",
    )
}

pub fn billing_plan_missing() -> BusinessError {
    conflict(
        "BILLING_PLAN_MISSING",
        "The effective billing plan is missing.",
    )
}

pub fn stripe_customer_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STRIPE_CUSTOMER_PORT_UNAVAILABLE",
        "Stripe customer mint is not implemented in the native Billing owner; \
         configure a Stripe customer port before approving a target period.",
    )
}

fn invalid_support() -> BusinessError {
    BusinessError::invalid(
        "BILLING_PLAN_INVALID",
        "The effective billing plan support amount is invalid.",
    )
}

impl ApproveTarget {
    pub fn validate(&self) -> Result<ValidatedApproveTarget, BusinessError> {
        if self.expected_version < 0 || !valid_reason(&self.reason) {
            return Err(request_invalid());
        }
        let target_month = self
            .target_month
            .as_deref()
            .filter(|month| !js_trim(month).is_empty())
            .ok_or_else(target_month_required)?;
        // The retained zod schema rejects malformed months before the
        // command; natively a malformed month is a plain invalid request,
        // while a missing one keeps its retained conflict code above.
        month_bounds(target_month)?;
        Ok(ValidatedApproveTarget {
            target_month: target_month.to_owned(),
        })
    }

    pub fn identity(&self, actor: &BillingActor, target: &HoldingId) -> String {
        serde_json::to_string(&Identity {
            actor: actor.user_id.as_str(),
            holding: target.as_str(),
            action: APPROVE_TARGET_ACTION,
            input: self.details_value(),
        })
        .expect("the Billing approve-target identity always serializes")
    }

    pub fn details(&self) -> String {
        self.details_value().to_string()
    }

    fn details_value(&self) -> Value {
        serde_json::json!({
            "version": self.expected_version,
            "reason": js_trim(&self.reason),
            "targetMonth": self.target_month,
        })
    }

    pub fn result_json(&self) -> &'static str {
        result_json()
    }
}

#[derive(Serialize)]
struct Identity<'a> {
    actor: &'a str,
    holding: &'a str,
    action: &'a str,
    input: Value,
}

/// Retained `proratedSupport(amount, start, month)`: whole Bangkok days
/// from the later of the month start and the local day containing `start`
/// to the month end, rounded half-up, over the month's day count.
pub fn prorated_support(amount: i64, start: i64, month: &str) -> Result<i64, BusinessError> {
    if amount < 0 || i128::from(amount) > MAX_SAFE_INTEGER {
        return Err(invalid_support());
    }
    let (month_start, month_end) = month_bounds(month)?;
    let local_day_start = (start + BANGKOK_OFFSET).div_euclid(DAY) * DAY - BANGKOK_OFFSET;
    let first_day = month_start.max(local_day_start);
    let remaining_days = ((month_end - first_day) / DAY).max(0);
    let month_days = (month_end - month_start) / DAY;
    let numerator = i128::from(amount) * i128::from(remaining_days);
    let rounded = (numerator + i128::from(month_days) / 2) / i128::from(month_days);
    if rounded > MAX_SAFE_INTEGER {
        return Err(invalid_support());
    }
    Ok(rounded as i64)
}

/// The retained scheduled-change audit kind for one advance encounter.
pub fn scheduled_change_kind(pending_end: bool) -> &'static str {
    if pending_end {
        "hosted-ended"
    } else {
        "plan-effective"
    }
}

/// The audit details JSON the retained advance records for a scheduled
/// change, with the retained field order preserved by construction.
pub fn scheduled_change_details(enrollment: &AdvanceEnrollment) -> String {
    serde_json::json!({
        "enrollmentId": enrollment.id,
        "plan": enrollment.pending_plan,
        "effectiveAt": enrollment.effective_at,
        "sandbox": true,
    })
    .to_string()
}

fn amount_of(line: &TargetRatedLine) -> i64 {
    line.amount_satang.unwrap_or(0)
}

fn first_amount(lines: &[TargetRatedLine], kind: &str, null_source_only: bool) -> i64 {
    lines
        .iter()
        .find(|line| line.kind == kind && (!null_source_only || line.source_key.is_none()))
        .map_or(0, amount_of)
}

fn sum_kind(lines: &[TargetRatedLine], kind: &str) -> Result<i64, BusinessError> {
    let total = lines
        .iter()
        .filter(|line| line.kind == kind)
        .try_fold(0_i128, |sum, line| {
            sum.checked_add(i128::from(amount_of(line)))
        })
        .ok_or_else(invalid_support)?;
    if total.abs() > MAX_SAFE_INTEGER {
        return Err(invalid_support());
    }
    Ok(total as i64)
}

/// The retained sandbox invoice-line construction: first base line, first
/// null-source seat and storage lines, summed AI and extra lines, zero
/// lines dropped, and one zero service line when nothing remains.
pub fn build_target_invoice_lines(
    lines: &[TargetRatedLine],
    target_month: &str,
    service_start: i64,
    service_end: i64,
) -> Result<Vec<TargetInvoiceLine>, BusinessError> {
    let mut invoice_lines = vec![
        TargetInvoiceLine {
            description: format!("Sandbox Holding platform fee · {target_month}"),
            amount: first_amount(lines, "base", false),
            start: service_start,
            end: service_end,
        },
        TargetInvoiceLine {
            description: "Active named seats · prorated seat-months".into(),
            amount: first_amount(lines, "seat", true),
            start: service_start,
            end: service_end,
        },
        TargetInvoiceLine {
            description: "Original file storage over included allowance".into(),
            amount: first_amount(lines, "storage", true),
            start: service_start,
            end: service_end,
        },
        TargetInvoiceLine {
            description: "Verified Platform-key AI usage plus 10%".into(),
            amount: sum_kind(lines, "ai")?,
            start: service_start,
            end: service_end,
        },
        TargetInvoiceLine {
            description: "Separately approved setup and Support services".into(),
            amount: sum_kind(lines, "extra")?,
            start: service_start,
            end: service_end,
        },
    ];
    invoice_lines.retain(|line| line.amount != 0);
    if invoice_lines.is_empty() {
        invoice_lines.push(TargetInvoiceLine {
            description: "Sandbox Holding service".into(),
            amount: 0,
            start: service_start,
            end: service_end,
        });
    }
    Ok(invoice_lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::target::TargetRatedLine;

    fn key() -> CommandKey {
        CommandKey::new("billing:approve-target:1").unwrap()
    }

    fn command(month: Option<&str>) -> ApproveTarget {
        ApproveTarget {
            key: key(),
            expected_version: 2,
            reason: "Approve the sandbox month".into(),
            target_month: month.map(str::to_owned),
        }
    }

    fn line(kind: &str, amount: Option<i64>, source_key: Option<&str>) -> TargetRatedLine {
        TargetRatedLine {
            kind: kind.into(),
            description: kind.into(),
            amount_satang: amount,
            source_key: source_key.map(str::to_owned),
            measured_quantity: None,
            verified_provider_cost_satang: None,
            evidence_id: None,
            statement_id: None,
            reconciliation_status: String::new(),
            provider: None,
            funding_source: None,
            request_status: None,
            provider_units: None,
        }
    }

    #[test]
    fn missing_month_keeps_retained_code_and_malformed_month_is_invalid() {
        assert_eq!(
            command(None).validate().unwrap_err().code,
            "TARGET_MONTH_REQUIRED"
        );
        assert_eq!(
            command(Some("  ")).validate().unwrap_err().code,
            "TARGET_MONTH_REQUIRED"
        );
        assert_eq!(
            command(Some("2026-13")).validate().unwrap_err().code,
            "INVALID_BILLING_MONTH"
        );
        assert_eq!(
            command(Some("2026-10")).validate().unwrap(),
            ValidatedApproveTarget {
                target_month: "2026-10".into()
            }
        );
    }

    #[test]
    fn short_reason_and_negative_version_are_invalid() {
        let mut short = command(Some("2026-10"));
        short.reason = "no".into();
        assert_eq!(
            short.validate().unwrap_err().code,
            "BILLING_REQUEST_INVALID"
        );
        let mut negative = command(Some("2026-10"));
        negative.expected_version = -1;
        assert_eq!(
            negative.validate().unwrap_err().code,
            "BILLING_REQUEST_INVALID"
        );
    }

    #[test]
    fn prorated_support_matches_retained_day_math() {
        let (start, end) = month_bounds("2026-10").unwrap();
        // Full month and a start before the month both charge the full amount.
        assert_eq!(prorated_support(31_000, start, "2026-10").unwrap(), 31_000);
        assert_eq!(
            prorated_support(31_000, start - DAY, "2026-10").unwrap(),
            31_000
        );
        // Mid-month start (local day 16 of 31) charges 16/31, rounded half-up.
        assert_eq!(
            prorated_support(31_000, start + 15 * DAY + 1, "2026-10").unwrap(),
            16_000
        );
        assert_eq!(
            prorated_support(100, start + 30 * DAY, "2026-10").unwrap(),
            3
        );
        // A start at or after the month end charges nothing.
        assert_eq!(prorated_support(31_000, end, "2026-10").unwrap(), 0);
        assert_eq!(prorated_support(31_000, end + DAY, "2026-10").unwrap(), 0);
        assert!(prorated_support(-1, start, "2026-10").is_err());
        assert!(prorated_support(1, start, "2026-13").is_err());
    }

    #[test]
    fn invoice_lines_follow_retained_construction() {
        let lines = vec![
            line("base", Some(100), Some("src")),
            line("seat", Some(999), Some("user-1")),
            line("seat", Some(50), None),
            line("seat", Some(60), None),
            line("storage", Some(70), None),
            line("storage", Some(80), Some("src")),
            line("ai", Some(10), Some("a")),
            line("ai", None, Some("b")),
            line("ai", Some(5), Some("c")),
            line("extra", Some(7), None),
            line("extra", Some(-2), None),
            line("other", Some(1234), None),
        ];
        let built = build_target_invoice_lines(&lines, "2026-10", 111, 222).unwrap();
        assert_eq!(
            built,
            vec![
                TargetInvoiceLine {
                    description: "Sandbox Holding platform fee · 2026-10".into(),
                    amount: 100,
                    start: 111,
                    end: 222,
                },
                TargetInvoiceLine {
                    description: "Active named seats · prorated seat-months".into(),
                    amount: 50,
                    start: 111,
                    end: 222,
                },
                TargetInvoiceLine {
                    description: "Original file storage over included allowance".into(),
                    amount: 70,
                    start: 111,
                    end: 222,
                },
                TargetInvoiceLine {
                    description: "Verified Platform-key AI usage plus 10%".into(),
                    amount: 15,
                    start: 111,
                    end: 222,
                },
                TargetInvoiceLine {
                    description: "Separately approved setup and Support services".into(),
                    amount: 5,
                    start: 111,
                    end: 222,
                },
            ]
        );
        // All-zero lines collapse to the single retained zero service line.
        let zero = build_target_invoice_lines(
            &[line("base", Some(0), None), line("ai", None, None)],
            "2026-10",
            111,
            222,
        )
        .unwrap();
        assert_eq!(zero.len(), 1);
        assert_eq!(zero[0].description, "Sandbox Holding service");
        assert_eq!(zero[0].amount, 0);
    }

    #[test]
    fn incomplete_message_names_missing_inputs() {
        let error = target_period_incomplete(&["seats".into(), "ai".into()]);
        assert_eq!(error.code, "TARGET_PERIOD_INCOMPLETE");
        assert_eq!(error.message, "Hold the entire invoice: seats, ai.");
    }

    #[test]
    fn identity_names_the_action() {
        let actor = BillingActor {
            user_id: erpx_platform_shared_server::public::UserId::new("u001").unwrap(),
            assignment_id: erpx_platform_shared_server::public::AssignmentId::new("a001").unwrap(),
            holding_id: Some(HoldingId::new("h001").unwrap()),
            platform: true,
            role: "platform_admin".into(),
            expires_at: None,
        };
        let target = HoldingId::new("h001").unwrap();
        let identity = command(Some("2026-10")).identity(&actor, &target);
        assert!(
            identity.contains("\"action\":\"approve-target\""),
            "{identity}"
        );
        assert!(
            identity.contains("\"targetMonth\":\"2026-10\""),
            "{identity}"
        );
    }
}
