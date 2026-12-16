//! Native PMS counter-Stripe refund approval domain.
//!
//! Ports the counter leg of the retained TS `approvePmsStripeRefund`
//! (`application/pms-stripe.ts:491`, adapter `adapters/pms-stripe.ts:265`):
//! an independent `pms.approve` manager turns a `requested` counter refund
//! into a refund liability (`payment.refund_reserve` when not yet reserved,
//! then `payment.refund_liability` in the `deposit`/`advance` pocket) and
//! only then may the row be marked `approved`. Approval itself makes no
//! provider or mail call; those stay composition ports (see
//! `application::stripe_refund`) and fail closed until bound.
use crate::domain::refund::{
    PmsPosting, PmsPostingLine, PmsRefundEffects, account_facts, proportion,
    record_invalid_for_adapter,
};
use crate::domain::room_board::{PmsBoardActor, PmsRecord};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

/// Bounded Company/Payment selection for one counter-refund approval. The
/// Company selector is composition-supplied and never trusted as authority;
/// the application reads use the actor's Company exactly as TS does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StripeRefundApproveFacts {
    pub company_id: String,
    pub payment_id: String,
}

/// The `pms_stripe_payments` row facts approval reads (`Payment` in TS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StripeRefundPaymentRow {
    pub id: String,
    pub company_id: String,
    pub property_id: String,
    pub guest_account_id: String,
    pub state: String,
    pub kind: String,
    pub entry_id: Option<String>,
    pub refund_state: Option<String>,
    pub refund_amount_minor: Option<i64>,
    pub refund_requested_by: Option<String>,
    pub refund_reserved: bool,
    pub refund_liability_posted: bool,
}

/// Retained TS approval result: `{ id: paymentId, state: 'approved' }`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StripeRefundApproveResult {
    pub id: String,
    pub state: String,
}

pub fn approval_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PMS_APPROVAL_REQUIRED",
        "PMS refund approval is required",
    )
}

pub fn payment_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PMS_PAYMENT_NOT_FOUND",
        "Payment not found",
    )
}

pub fn scope_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PMS_NOT_FOUND",
        "Hotel not found in this workspace",
    )
}

pub fn independent_approval() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PMS_INDEPENDENT_REFUND_APPROVAL",
        "A different PMS manager must approve a pending refund",
    )
}

pub fn exceeds_balance() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PMS_REFUND_EXCEEDS_BALANCE",
        "Original unused receipt changed",
    )
}

pub fn receipt_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PMS_ORIGINAL_RECEIPT_MISSING",
        "Original receipt requires recovery",
    )
}

pub fn accounting_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PMS_REFUND_ACCOUNTING_REQUIRED",
        "Recover the original receipt and approve online liability mappings",
    )
}

/// Fail-closed provider/mail boundary until composition binds the real
/// Stripe provider (mirrors the Rust booking-refund `PMS_REFUND_UNAVAILABLE`).
pub fn provider_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_REFUND_UNAVAILABLE",
        "The native Stripe refund provider is unavailable.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

pub fn validate(facts: &StripeRefundApproveFacts) -> Result<(), BusinessError> {
    if !bounded(&facts.company_id, 200) || !bounded(&facts.payment_id, 200) {
        return Err(BusinessError::invalid(
            "PMS_REFUND_REQUEST_INVALID",
            "Use one bounded payment refund approval.",
        ));
    }
    Ok(())
}

/// TS line 492: `!hasPermission(actor, 'pms.approve') || actor.departmentId`
/// is a 403 before any payment read; no other workspace gate runs here.
pub fn require_approval_permission(actor: &PmsBoardActor) -> Result<(), BusinessError> {
    if !actor.has("pms.approve") || actor.department_id.is_some() {
        return Err(approval_required());
    }
    Ok(())
}

/// TS `scope(actor, s)`: foreign Company, foreign Branch or a department
/// workspace is a 404, never a 403/permission leak.
pub fn require_scope(
    actor: &PmsBoardActor,
    company_id: &str,
    branch_id: &str,
) -> Result<(), BusinessError> {
    if company_id != actor.company_id
        || actor
            .branch_id
            .as_deref()
            .is_some_and(|branch| branch != branch_id)
        || actor.department_id.is_some()
    {
        return Err(scope_not_found());
    }
    Ok(())
}

/// Retained TS `samePerson(actor, other)`: own id or a linked-person alias.
pub fn same_person(actor: &PmsBoardActor, person_ids: &[String], other: &str) -> bool {
    actor.user_id == other || person_ids.iter().any(|id| id == other)
}

/// TS line 502 folds a missing row, a non-`requested` refund and a
/// self-approval into the same 409.
pub fn require_independent(
    row: Option<&StripeRefundPaymentRow>,
    actor: &PmsBoardActor,
    person_ids: &[String],
) -> Result<(), BusinessError> {
    match row {
        Some(row)
            if row.refund_state.as_deref() == Some("requested")
                && !same_person(
                    actor,
                    person_ids,
                    row.refund_requested_by.as_deref().unwrap_or(""),
                ) =>
        {
            Ok(())
        }
        _ => Err(independent_approval()),
    }
}

/// TS `remainingReceipt`: an approval on a succeeded, unposted row needs the
/// original receipt entry before its unused amount can be compared.
pub fn require_receipt_entry(entry_id: Option<&str>) -> Result<&str, BusinessError> {
    entry_id
        .filter(|value| !value.is_empty())
        .ok_or_else(receipt_missing)
}

/// The counter payment kind selects the guest-account pocket.
pub fn pocket(kind: &str) -> &'static str {
    if kind == "deposit" {
        "deposit"
    } else {
        "advance"
    }
}

pub fn online_accounting_approved(config_json: &str) -> bool {
    serde_json::from_str::<Value>(config_json)
        .ok()
        .and_then(|config| {
            config
                .get("onlineAccounting")
                .and_then(|value| value.get("approvedBy"))
                .and_then(Value::as_str)
                .map(|value| !value.is_empty())
        })
        .unwrap_or(false)
}

/// TS line 514: after the liability step, online accounting must be
/// Finance-approved and the original receipt entry must still be present.
pub fn require_accounting(config_json: &str, entry_id: Option<&str>) -> Result<(), BusinessError> {
    if !online_accounting_approved(config_json) || entry_id.is_none() {
        return Err(accounting_required());
    }
    Ok(())
}

fn posting(
    entry_id: &str,
    suffix: &str,
    date: &str,
    lines: Vec<PmsPostingLine>,
    effects: &mut PmsRefundEffects,
) {
    let lines: Vec<PmsPostingLine> = lines
        .into_iter()
        .filter(|line| line.debit != 0 || line.credit != 0)
        .collect();
    if !lines.is_empty() {
        effects.postings.push(PmsPosting {
            source: format!("{entry_id}:{suffix}"),
            record_id: entry_id.to_owned(),
            date: date.to_owned(),
            lines,
        });
    }
}

/// Pocket-aware `payment.refund_liability` for one counter refund, mirroring
/// the retained engine (`pms-engine.ts:1287`): the pocket balance and its
/// reserved hold decrease together, prepaid tax reverses only for the
/// advance pocket, and the hold on the original entry is released. The
/// booking-refund `apply_refund_liability` is advance-only, so the counter
/// deposit pocket needs this port. `effects` are declarative; composition
/// posts them through Finance exactly as the booking-refund outcome does.
pub fn apply_counter_refund_liability(
    account: &mut PmsRecord,
    row: &StripeRefundPaymentRow,
    entry_id: &str,
    business_date: &str,
    now: i64,
    effects: &mut PmsRefundEffects,
) -> Result<PmsRecord, BusinessError> {
    let amount = row.refund_amount_minor.unwrap_or(0);
    let pocket = pocket(&row.kind);
    let facts = account_facts(account)?;
    let (reserved, balance) = if pocket == "deposit" {
        (facts.deposit_refund_reserved, facts.deposit)
    } else {
        (facts.refund_reserved, facts.advance)
    };
    if reserved < amount || balance < amount {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "PMS_REFUND_EXCEEDS_BALANCE",
            "Reserved advance is unavailable",
        ));
    }
    let tax = if pocket == "deposit" {
        0
    } else if amount == facts.advance {
        facts.advance_tax
    } else {
        proportion(facts.advance_tax, amount, facts.advance)
            .ok_or_else(record_invalid_for_adapter)?
    };
    let data = account
        .data
        .as_object_mut()
        .ok_or_else(record_invalid_for_adapter)?;
    let reserved_key = if pocket == "deposit" {
        "depositRefundReserved"
    } else {
        "refundReserved"
    };
    data.insert(pocket.to_owned(), json!(balance - amount));
    data.insert("advanceTax".into(), json!(facts.advance_tax - tax));
    data.insert(reserved_key.into(), json!(reserved - amount));
    if let Some(holds) = data.get_mut("refundHolds").and_then(Value::as_array_mut) {
        for hold in holds.iter_mut() {
            let Some(object) = hold.as_object_mut() else {
                return Err(record_invalid_for_adapter());
            };
            if object.get("entryId").and_then(Value::as_str) == Some(entry_id)
                && object.get("pocket").and_then(Value::as_str) == Some(pocket)
            {
                let held = object.get("amount").and_then(Value::as_i64).unwrap_or(0);
                if held < amount {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "PMS_REFUND_FUNDING_CHANGED",
                        "Original hold changed",
                    ));
                }
                object.insert("amount".into(), json!(held - amount));
                break;
            }
        }
    }
    account.version += 1;
    account.updated_at = now;
    let entry = PmsRecord {
        id: format!("{}:liability:{entry_id}", row.id),
        kind: "entry".into(),
        version: 1,
        updated_at: now,
        data: json!({
            "guestAccountId": row.guest_account_id,
            "stayId": "",
            "date": business_date,
            "kind": "allocation",
            "description": "payment.refund_liability",
            "net": amount,
            "service": 0,
            "tax": 0,
            "total": amount,
            "method": "stripe",
            "reference": row.id,
            "sourceKey": "",
            "originalId": "",
            "shiftId": "",
            "actorId": "system:stripe",
            "at": now,
            "refundPocket": pocket,
            "funding": [{"entryId": entry_id, "amount": amount}],
        }),
    };
    posting(
        &entry.id,
        "refund-liability",
        business_date,
        vec![
            PmsPostingLine {
                account: pocket.to_owned(),
                debit: amount,
                credit: 0,
            },
            PmsPostingLine {
                account: "refundPayable".into(),
                debit: 0,
                credit: amount,
            },
        ],
        effects,
    );
    posting(
        &entry.id,
        "refund-tax",
        business_date,
        vec![
            PmsPostingLine {
                account: "tax".into(),
                debit: tax,
                credit: 0,
            },
            PmsPostingLine {
                account: "prepaidTax".into(),
                debit: 0,
                credit: tax,
            },
        ],
        effects,
    );
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::refund::reserve_refund;

    fn actor() -> PmsBoardActor {
        PmsBoardActor {
            user_id: "manager".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            permissions: vec!["pms.approve".into()],
            modules: vec!["pms".into()],
            expires_at: i64::MAX,
        }
    }

    fn account(pocket_name: &str) -> PmsRecord {
        let mut data = json!({
            "state": "open", "due": 0, "advance": 0, "advanceTax": 0,
            "deposit": 0, "refundReserved": 0, "depositRefundReserved": 0,
            "refundHolds": [],
        });
        data[pocket_name] = json!(5000);
        if pocket_name == "advance" {
            data["advanceTax"] = json!(350);
        }
        PmsRecord {
            id: "guest-1".into(),
            kind: "guest_account".into(),
            version: 1,
            updated_at: 0,
            data,
        }
    }

    fn row(kind: &str) -> StripeRefundPaymentRow {
        StripeRefundPaymentRow {
            id: "payment-1".into(),
            company_id: "company".into(),
            property_id: "property-1".into(),
            guest_account_id: "guest-1".into(),
            state: "succeeded".into(),
            kind: kind.into(),
            entry_id: Some("entry-1".into()),
            refund_state: Some("requested".into()),
            refund_amount_minor: Some(1000),
            refund_requested_by: Some("cashier".into()),
            refund_reserved: true,
            refund_liability_posted: false,
        }
    }

    #[test]
    fn approval_permission_and_independence_gates() {
        assert!(require_approval_permission(&actor()).is_ok());
        let mut dept = actor();
        dept.department_id = Some("dept".into());
        assert_eq!(
            require_approval_permission(&dept).unwrap_err().code,
            "PMS_APPROVAL_REQUIRED"
        );
        let requested = row("receipt");
        assert!(require_independent(Some(&requested), &actor(), &[]).is_ok());
        assert_eq!(
            require_independent(Some(&requested), &actor(), &["cashier".into()])
                .unwrap_err()
                .code,
            "PMS_INDEPENDENT_REFUND_APPROVAL"
        );
        assert_eq!(
            require_independent(None, &actor(), &[]).unwrap_err().code,
            "PMS_INDEPENDENT_REFUND_APPROVAL"
        );
    }

    #[test]
    fn deposit_liability_releases_deposit_hold_without_tax() {
        let mut account = account("deposit");
        reserve_refund(&mut account, "deposit", 1000, "entry-1", 10).unwrap();
        let mut effects = PmsRefundEffects::default();
        let entry = apply_counter_refund_liability(
            &mut account,
            &row("deposit"),
            "entry-1",
            "2026-12-11",
            20,
            &mut effects,
        )
        .unwrap();
        assert_eq!(account.data["deposit"], 4000);
        assert_eq!(account.data["depositRefundReserved"], 0);
        assert_eq!(account.data["refundHolds"][0]["amount"], 0);
        assert_eq!(entry.data["refundPocket"], "deposit");
        assert_eq!(effects.postings.len(), 1);
        assert_eq!(effects.postings[0].lines[0].account, "deposit");
    }

    #[test]
    fn advance_liability_reverses_proportional_tax() {
        let mut account = account("advance");
        reserve_refund(&mut account, "advance", 1000, "entry-1", 10).unwrap();
        let mut effects = PmsRefundEffects::default();
        apply_counter_refund_liability(
            &mut account,
            &row("receipt"),
            "entry-1",
            "2026-12-11",
            20,
            &mut effects,
        )
        .unwrap();
        assert_eq!(account.data["advance"], 4000);
        assert_eq!(account.data["advanceTax"], 350 - 70);
        assert_eq!(effects.postings.len(), 2);
    }

    #[test]
    fn accounting_gate_needs_both_approval_and_entry() {
        let approved = r#"{"onlineAccounting":{"approvedBy":"finance"}}"#;
        assert!(require_accounting(approved, Some("entry-1")).is_ok());
        assert_eq!(
            require_accounting("{}", Some("entry-1")).unwrap_err().code,
            "PMS_REFUND_ACCOUNTING_REQUIRED"
        );
        assert_eq!(
            require_accounting(approved, None).unwrap_err().code,
            "PMS_REFUND_ACCOUNTING_REQUIRED"
        );
        assert_eq!(
            require_receipt_entry(None).unwrap_err().code,
            "PMS_ORIGINAL_RECEIPT_MISSING"
        );
    }
}
