//! Native PMS counter-Stripe payment domain (PromptPay at the desk).
//!
//! Ports retained TS `application/pms-stripe.ts` (`createPmsCounterPayment`):
//! creation idempotency, QR issuance, provider reconcile, refund
//! request/process/recovery and the Finance refund list. PMS owns no webhook
//! route: provider truth arrives only through the verified provider ports,
//! and every provider fact is re-checked here exactly as TS re-checks the
//! Stripe PaymentIntent/refund (status, `amount_received`, currency `thb`,
//! `pms_counter_payment_id` metadata and refund generation). A mismatch is
//! always a Conflict, never a settle.
use crate::domain::refund::{
    PmsPosting, PmsPostingLine, PmsRefundEffects, account_facts, proportion,
};
use crate::domain::room_board::{PmsBoardActor, PmsRecord};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::json;
use std::collections::BTreeMap;

pub const COUNTER_TTL_MS: i64 = 30 * 60 * 1000;
pub const DRAIN_LOOKBACK_MS: i64 = 300_000;
pub const DRAIN_MAX_AGE_MS: i64 = 30 * 86_400_000;

/// Full `pms_stripe_payments` row facts (TS `Payment`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterPaymentRow {
    pub id: String,
    pub request_hash: String,
    pub property_id: String,
    pub guest_account_id: String,
    pub company_id: String,
    pub account_id: String,
    pub livemode: bool,
    pub kind: String,
    pub amount_minor: i64,
    pub payer_email: Option<String>,
    pub provider_id: Option<String>,
    pub qr_data: Option<String>,
    pub state: String,
    pub expires_at: i64,
    pub entry_id: Option<String>,
    pub refund_state: Option<String>,
    pub refund_amount_minor: Option<i64>,
    pub refund_reason: Option<String>,
    pub refund_requested_by: Option<String>,
    pub refund_id: Option<String>,
    pub clearing_account: String,
    pub provider_succeeded_at: Option<i64>,
    pub refund_reserved: bool,
    pub refund_liability_posted: bool,
    pub refund_generation: i64,
    pub refund_approved_by: Option<String>,
    pub refund_reason_text: Option<String>,
    pub created_by: String,
    pub created_at: i64,
}

/// Provider PaymentIntent facts returned by the verified reader port.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CounterIntentFacts {
    pub id: String,
    pub status: String,
    pub amount_received: Option<i64>,
    pub currency: Option<String>,
    pub metadata: BTreeMap<String, String>,
    pub qr_data: Option<String>,
}

/// Provider refund facts returned by the verified provider port.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CounterRefundFacts {
    pub id: String,
    pub status: String,
    pub amount: Option<i64>,
    pub metadata: BTreeMap<String, String>,
}

/// Bounded create input (TS zod schema: THB PromptPay, positive integer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterCreateInput {
    pub property_id: String,
    pub guest_account_id: String,
    pub kind: String,
    pub amount_minor: i64,
    pub payer_email: String,
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}
pub fn cashier_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PMS_CASHIER_REQUIRED",
        "Cashier access is required",
    )
}
pub fn payment_not_found() -> BusinessError {
    err(
        FailureKind::NotFound,
        "PMS_PAYMENT_NOT_FOUND",
        "Payment request not found",
    )
}
pub fn scope_not_found() -> BusinessError {
    err(
        FailureKind::NotFound,
        "PMS_NOT_FOUND",
        "Hotel not found in this workspace",
    )
}
pub fn key_reused() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PMS_PAYMENT_KEY_REUSED",
        "Use a new payment request key",
    )
}
pub fn provider_mismatch() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PMS_PROVIDER_PAYMENT_MISMATCH",
        "Provider payment needs review",
    )
}

pub fn require_cashier(actor: &PmsBoardActor) -> Result<(), BusinessError> {
    if actor.has("pms.cashier") {
        Ok(())
    } else {
        Err(cashier_required())
    }
}

/// TS `scope(actor, s)`: foreign Company/Branch or department is a 404.
pub fn require_scope(
    actor: &PmsBoardActor,
    company_id: &str,
    branch_id: &str,
) -> Result<(), BusinessError> {
    if company_id != actor.company_id
        || actor.branch_id.as_deref().is_some_and(|b| b != branch_id)
        || actor.department_id.is_some()
    {
        return Err(scope_not_found());
    }
    Ok(())
}

fn bounded(value: &str, max: usize) -> bool {
    !value.is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

/// UUID-shaped idempotency key (TS `z.string().uuid().parse(key)`).
pub fn valid_uuid(value: &str) -> bool {
    let parts: Vec<&str> = value.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&parts)
            .all(|(len, p)| p.len() == *len && p.chars().all(|c| c.is_ascii_hexdigit()))
}

pub fn validate_create(key: &str, input: &CounterCreateInput) -> Result<(), BusinessError> {
    let invalid = || {
        err(
            FailureKind::InvalidInput,
            "PMS_PAYMENT_INPUT_INVALID",
            "Review the payment request.",
        )
    };
    if !valid_uuid(key)
        || !bounded(&input.property_id, 200)
        || !bounded(&input.guest_account_id, 200)
    {
        return Err(invalid());
    }
    if !matches!(input.kind.as_str(), "receipt" | "deposit") || input.amount_minor <= 0 {
        return Err(invalid());
    }
    if !input.payer_email.is_empty()
        && (!input.payer_email.contains('@') || input.payer_email.len() > 254)
    {
        return Err(invalid());
    }
    Ok(())
}

/// Canonical create-input JSON exactly as the retained zod parse +
/// `canonicalGuestAccount` presents it (schema key order, `payerEmail`
/// defaulted to empty). This is the `input` half of the retained
/// `JSON.stringify({actor, company, input})` request digest.
pub fn canonical_input_json(input: &CounterCreateInput) -> String {
    serde_json::to_string(&json!({
        "propertyId": input.property_id,
        "guestAccountId": input.guest_account_id,
        "kind": input.kind,
        "amountMinor": input.amount_minor,
        "payerEmail": input.payer_email,
    }))
    .unwrap_or_default()
}

/// Legacy create-input JSON: `legacyGuestAccount` renames the canonical
/// `guestAccountId` back to the pre-rename `folioId`; every other field of
/// this bounded input is unchanged by the conversion.
pub fn legacy_input_json(input: &CounterCreateInput) -> String {
    serde_json::to_string(&json!({
        "propertyId": input.property_id,
        "folioId": input.guest_account_id,
        "kind": input.kind,
        "amountMinor": input.amount_minor,
        "payerEmail": input.payer_email,
    }))
    .unwrap_or_default()
}

/// The retained digest payload: `JSON.stringify({actor: userId,
/// company: companyId, input})` with keys in that order and JSON string
/// escaping for the two actor facts. The caller hashes this payload with
/// SHA-256 hex exactly as the retained `hash` port does.
pub fn digest_payload(user_id: &str, company_id: &str, input_json: &str) -> String {
    let actor = serde_json::to_string(user_id).unwrap_or_default();
    let company = serde_json::to_string(company_id).unwrap_or_default();
    format!("{{\"actor\":{actor},\"company\":{company},\"input\":{input_json}}}")
}

/// Idempotency: same key with a different digest (and legacy digest) replays
/// only when the digest matches one of the two retained hashes.
pub fn require_key_fresh(
    stored_hash: &str,
    digest: &str,
    legacy_digest: &str,
) -> Result<(), BusinessError> {
    if stored_hash == digest || stored_hash == legacy_digest {
        Ok(())
    } else {
        Err(key_reused())
    }
}

/// TS create property gates, in retained order: online-liability
/// approval first, then open property in THB. TS checks both before it
/// loads the guest-account record, so a missing guest record never masks
/// either 409.
pub fn require_property_ready(
    online_approved: bool,
    property_state: &str,
    currency: &str,
) -> Result<(), BusinessError> {
    if !online_approved {
        return Err(err(
            FailureKind::Conflict,
            "PMS_ONLINE_ACCOUNTING_REQUIRED",
            "Finance must approve the online liability mappings",
        ));
    }
    if property_state != "open" || currency != "THB" {
        return Err(err(
            FailureKind::Conflict,
            "PMS_PAYMENT_NOT_READY",
            "Hotel must be open and use THB",
        ));
    }
    Ok(())
}

/// TS create guest gate: the loaded guest account must be open or credit.
pub fn require_guest_open(guest_state: &str) -> Result<(), BusinessError> {
    if guest_state != "open" && guest_state != "credit" {
        return Err(err(
            FailureKind::Conflict,
            "PMS_GUEST_ACCOUNT_CLOSED",
            "Choose an open guest account",
        ));
    }
    Ok(())
}

/// TS create gates after the snapshot load, in retained order.
pub fn require_create_ready(
    online_approved: bool,
    property_state: &str,
    currency: &str,
    guest_state: &str,
) -> Result<(), BusinessError> {
    require_property_ready(online_approved, property_state, currency)?;
    require_guest_open(guest_state)
}

pub fn require_pos_ready(
    account_id: Option<&str>,
    livemode: bool,
    live_enabled: bool,
) -> Result<(), BusinessError> {
    if account_id.is_none_or(|v| v.is_empty()) || (livemode && !live_enabled) {
        return Err(err(
            FailureKind::Unavailable,
            "PMS_PAYMENT_UNAVAILABLE",
            "Company Stripe is not ready for PromptPay",
        ));
    }
    Ok(())
}

/// QR issuance guard: only a `requested` row without a provider intent and
/// inside its TTL may mint a PromptPay QR.
pub fn require_qr_issuable(row: &CounterPaymentRow, now: i64) -> Result<(), BusinessError> {
    if row.state != "requested" || row.provider_id.is_some() {
        return Ok(());
    }
    if row.expires_at <= now {
        return Err(err(
            FailureKind::Conflict,
            "PMS_PAYMENT_EXPIRED",
            "Create a new payment request",
        ));
    }
    Ok(())
}

pub fn require_promptpay_qr(intent: &CounterIntentFacts) -> Result<&str, BusinessError> {
    match intent.status.as_str() {
        "requires_action" => match intent.qr_data.as_deref().filter(|v| !v.is_empty()) {
            Some(qr) => Ok(qr),
            None => Err(err(
                FailureKind::Unavailable,
                "PMS_PROMPTPAY_QR_UNAVAILABLE",
                "Stripe did not return a PromptPay QR",
            )),
        },
        _ => Err(err(
            FailureKind::Unavailable,
            "PMS_PROMPTPAY_QR_UNAVAILABLE",
            "Stripe did not return a PromptPay QR",
        )),
    }
}

/// Webhook-style provider guard for reconcile: a succeeded intent must match
/// the row amount, `thb` currency and `pms_counter_payment_id` metadata.
pub fn require_intent_matches(
    row: &CounterPaymentRow,
    intent: &CounterIntentFacts,
) -> Result<(), BusinessError> {
    if intent.amount_received != Some(row.amount_minor)
        || intent.currency.as_deref() != Some("thb")
        || intent
            .metadata
            .get("pms_counter_payment_id")
            .map(String::as_str)
            != Some(row.id.as_str())
    {
        return Err(provider_mismatch());
    }
    Ok(())
}

pub fn meta<'a>(facts: &'a CounterIntentFacts, key: &str) -> Option<&'a str> {
    facts.metadata.get(key).map(String::as_str)
}
pub fn refund_meta<'a>(facts: &'a CounterRefundFacts, key: &str) -> Option<&'a str> {
    facts.metadata.get(key).map(String::as_str)
}

/// Refund request input/row guards (TS `requestPmsStripeRefund`).
pub fn require_refund_requestable(
    actor: &PmsBoardActor,
    row: &CounterPaymentRow,
    amount_minor: i64,
    reason: &str,
    remaining: i64,
) -> Result<(), BusinessError> {
    require_cashier(actor)?;
    if amount_minor <= 0 || reason.trim().chars().count() < 3 {
        return Err(err(
            FailureKind::InvalidInput,
            "PMS_REFUND_INPUT",
            "Enter a valid amount and reason",
        ));
    }
    if row.state != "succeeded"
        || row
            .refund_state
            .as_deref()
            .is_some_and(|s| s != "succeeded")
    {
        return Err(err(
            FailureKind::Conflict,
            "PMS_REFUND_NOT_AVAILABLE",
            "Choose an unsettled Stripe receipt",
        ));
    }
    if row.payer_email.as_deref().is_none_or(|v| v.is_empty()) {
        return Err(err(
            FailureKind::Conflict,
            "PMS_OFFLINE_REFUND_REQUIRED",
            "Use the independently approved cash or bank refund with payout evidence",
        ));
    }
    if amount_minor > row.amount_minor || amount_minor > remaining {
        return Err(err(
            FailureKind::InvalidInput,
            "PMS_REFUND_EXCEEDS_PAYMENT",
            "Refund exceeds the unused original receipt",
        ));
    }
    Ok(())
}

/// `processPmsStripeRefund` pre-provider guards.
pub fn require_refund_processable(row: &CounterPaymentRow) -> Result<(), BusinessError> {
    if !matches!(
        row.refund_state.as_deref(),
        Some("approved" | "processing" | "requires_action")
    ) {
        return Ok(());
    }
    if !row.refund_liability_posted {
        return Err(err(
            FailureKind::Conflict,
            "PMS_REFUND_ACCOUNTING_REQUIRED",
            "Independent Finance liability review is required",
        ));
    }
    if row.provider_id.is_none()
        || row.refund_amount_minor.unwrap_or(0) <= 0
        || row.payer_email.as_deref().is_none_or(|v| v.is_empty())
    {
        return Err(err(
            FailureKind::Conflict,
            "PMS_REFUND_PROVIDER_MISSING",
            "Provider payment or refund email is missing",
        ));
    }
    Ok(())
}

/// Provider refund guard: amount and both metadata ids must match the row
/// and its generation (when generation > 0).
pub fn require_provider_refund_matches(
    row: &CounterPaymentRow,
    refund: &CounterRefundFacts,
) -> Result<(), BusinessError> {
    let generation_ok = row.refund_generation <= 0
        || refund_meta(refund, "pms_counter_refund_generation")
            == Some(row.refund_generation.to_string().as_str());
    if refund.amount != row.refund_amount_minor
        || refund_meta(refund, "pms_counter_payment_id") != Some(row.id.as_str())
        || !generation_ok
    {
        return Err(err(
            FailureKind::Conflict,
            "PMS_REFUND_PROVIDER_MISMATCH",
            "Provider refund does not match",
        ));
    }
    Ok(())
}

/// Recovery guards (TS `recoverPmsStripeRefund`): `pms.approve`, no
/// department, reason >= 3, eligible refund state, independent approver.
pub fn require_recoverable(
    actor: &PmsBoardActor,
    person_ids: &[String],
    row: Option<&CounterPaymentRow>,
    reason: &str,
) -> Result<(), BusinessError> {
    if !actor.has("pms.approve")
        || actor.department_id.is_some()
        || reason.trim().chars().count() < 3
    {
        return Err(err(
            FailureKind::Forbidden,
            "PMS_FINANCE_REQUIRED",
            "Use company Finance and enter a recovery reason",
        ));
    }
    let unavailable = || {
        err(
            FailureKind::Conflict,
            "PMS_REFUND_RECOVERY_UNAVAILABLE",
            "Choose an independently approved provider refund",
        )
    };
    let row = row.ok_or_else(unavailable)?;
    if !matches!(
        row.refund_state.as_deref(),
        Some("approved" | "processing" | "requires_action" | "failed")
    ) {
        return Err(unavailable());
    }
    let requested_by = row.refund_requested_by.as_deref().unwrap_or("");
    if actor.user_id == requested_by || person_ids.iter().any(|id| id == requested_by) {
        return Err(unavailable());
    }
    Ok(())
}

/// Failed-recovery provider guard: a `failed` row without a provider refund
/// cannot recover; a non-terminal provider status must not spawn another.
pub fn require_failed_recovery(
    row: &CounterPaymentRow,
    provider_status: Option<&str>,
) -> Result<(), BusinessError> {
    if row.refund_state.as_deref() != Some("failed") {
        return Ok(());
    }
    match provider_status {
        None => Err(err(
            FailureKind::Conflict,
            "PMS_REFUND_PROVIDER_MISSING",
            "Recover the original provider refund identity",
        )),
        Some("failed" | "canceled") => Ok(()),
        Some(_) => Err(err(
            FailureKind::Conflict,
            "PMS_REFUND_PROVIDER_PENDING",
            "Recover the existing provider refund without creating another",
        )),
    }
}

/// Finance list scope: without `finance.read`, or with branch/department,
/// the retained list is empty (never a 403 leak).
pub fn finance_rows_visible(actor: &PmsBoardActor) -> bool {
    actor.has("finance.read") && actor.branch_id.is_none() && actor.department_id.is_none()
}

pub fn pocket_of(kind: &str) -> &'static str {
    if kind == "deposit" {
        "deposit"
    } else {
        "advance"
    }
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
        .filter(|l| l.debit != 0 || l.credit != 0)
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
fn pair(debit: &str, credit: &str, amount: i64) -> Vec<PmsPostingLine> {
    vec![
        PmsPostingLine {
            account: debit.into(),
            debit: amount,
            credit: 0,
        },
        PmsPostingLine {
            account: credit.into(),
            debit: 0,
            credit: amount,
        },
    ]
}

/// Engine `payment.stripe` / `payment.stripe_deposit` (+ unallocated variant
/// when `unallocated`): pocket balance, prepaid tax on the excess over due,
/// receipt entry and declarative postings. `entry_id` is composition-minted.
#[allow(clippy::too_many_arguments)]
pub fn apply_counter_receipt(
    account: &mut PmsRecord,
    row: &CounterPaymentRow,
    entry_id: &str,
    business_date: &str,
    tax_bps: i64,
    advance_tax: bool,
    unallocated: bool,
    now: i64,
    effects: &mut PmsRefundEffects,
) -> Result<PmsRecord, BusinessError> {
    let security = row.kind == "deposit";
    let facts = account_facts(account)?;
    let amount = row.amount_minor;
    let prepaid_tax = if security || !advance_tax {
        0
    } else {
        let excess = (amount - facts.due).max(0);
        proportion(excess, tax_bps, 10_000 + tax_bps).unwrap_or(0)
    };
    let data = account
        .data
        .as_object_mut()
        .ok_or_else(crate::domain::refund::record_invalid_for_adapter)?;
    if security {
        data.insert("deposit".into(), json!(facts.deposit + amount));
    } else {
        data.insert("advance".into(), json!(facts.advance + amount));
        data.insert("advanceTax".into(), json!(facts.advance_tax + prepaid_tax));
    }
    account.version += 1;
    account.updated_at = now;
    let (kind, description) = if unallocated {
        ("allocation", "payment.unallocated")
    } else if security {
        ("deposit", "PromptPay damage deposit")
    } else {
        ("payment", "PromptPay room payment")
    };
    let entry = PmsRecord {
        id: entry_id.to_owned(),
        kind: "entry".into(),
        version: 1,
        updated_at: now,
        data: json!({
            "guestAccountId": row.guest_account_id, "stayId": "", "date": business_date,
            "kind": kind, "description": description, "net": amount, "service": 0, "tax": 0,
            "total": amount, "method": "stripe",
            "reference": row.provider_id.clone().unwrap_or_default(),
            "sourceKey": if unallocated { format!("counter-payment:{}", row.id) } else { String::new() },
            "originalId": "", "shiftId": "", "actorId": "system:stripe", "at": now,
            "funding": [],
        }),
    };
    if unallocated {
        posting(
            entry_id,
            "unallocated",
            business_date,
            pair("edc", "unallocated", amount),
            effects,
        );
    } else {
        let pocket = pocket_of(&row.kind);
        posting(
            entry_id,
            "receipt",
            business_date,
            pair("edc", pocket, amount),
            effects,
        );
        if !security {
            posting(
                entry_id,
                "advance-tax",
                business_date,
                pair("prepaidTax", "tax", prepaid_tax),
                effects,
            );
        }
    }
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor(perm: &str) -> PmsBoardActor {
        PmsBoardActor {
            user_id: "cashier".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            permissions: vec![perm.into()],
            modules: vec!["pms".into()],
            expires_at: i64::MAX,
        }
    }
    fn row() -> CounterPaymentRow {
        CounterPaymentRow {
            id: "pay-1".into(),
            request_hash: "h".into(),
            property_id: "prop".into(),
            guest_account_id: "guest".into(),
            company_id: "company".into(),
            account_id: "acct".into(),
            livemode: false,
            kind: "receipt".into(),
            amount_minor: 2500,
            payer_email: Some("g@x.test".into()),
            provider_id: Some("pi_1".into()),
            qr_data: Some("qr".into()),
            state: "succeeded".into(),
            expires_at: 10_000,
            entry_id: Some("entry-1".into()),
            refund_state: None,
            refund_amount_minor: Some(1000),
            refund_reason: Some("Guest asked".into()),
            refund_requested_by: Some("cashier".into()),
            refund_id: Some("re_1".into()),
            clearing_account: "edc".into(),
            provider_succeeded_at: Some(5),
            refund_reserved: true,
            refund_liability_posted: true,
            refund_generation: 2,
            refund_approved_by: Some("mgr".into()),
            refund_reason_text: None,
            created_by: "cashier".into(),
            created_at: 1,
        }
    }
    fn intent() -> CounterIntentFacts {
        let mut metadata = BTreeMap::new();
        metadata.insert("pms_counter_payment_id".into(), "pay-1".into());
        CounterIntentFacts {
            id: "pi_1".into(),
            status: "succeeded".into(),
            amount_received: Some(2500),
            currency: Some("thb".into()),
            metadata,
            qr_data: None,
        }
    }
    fn refund() -> CounterRefundFacts {
        let mut metadata = BTreeMap::new();
        metadata.insert("pms_counter_payment_id".into(), "pay-1".into());
        metadata.insert("pms_counter_refund_generation".into(), "2".into());
        CounterRefundFacts {
            id: "re_1".into(),
            status: "succeeded".into(),
            amount: Some(1000),
            metadata,
        }
    }
    #[test]
    fn provider_guards_reject_every_mismatch() {
        let r = row();
        assert!(require_intent_matches(&r, &intent()).is_ok());
        let mut bad = intent();
        bad.amount_received = Some(1);
        assert_eq!(
            require_intent_matches(&r, &bad).unwrap_err().code,
            "PMS_PROVIDER_PAYMENT_MISMATCH"
        );
        let mut bad = intent();
        bad.currency = Some("usd".into());
        assert_eq!(
            require_intent_matches(&r, &bad).unwrap_err().code,
            "PMS_PROVIDER_PAYMENT_MISMATCH"
        );
        let mut bad = intent();
        bad.metadata
            .insert("pms_counter_payment_id".into(), "other".into());
        assert_eq!(
            require_intent_matches(&r, &bad).unwrap_err().code,
            "PMS_PROVIDER_PAYMENT_MISMATCH"
        );
        assert!(require_provider_refund_matches(&r, &refund()).is_ok());
        let mut bad = refund();
        bad.metadata
            .insert("pms_counter_refund_generation".into(), "1".into());
        assert_eq!(
            require_provider_refund_matches(&r, &bad).unwrap_err().code,
            "PMS_REFUND_PROVIDER_MISMATCH"
        );
        let mut bad = refund();
        bad.amount = Some(999);
        assert_eq!(
            require_provider_refund_matches(&r, &bad).unwrap_err().code,
            "PMS_REFUND_PROVIDER_MISMATCH"
        );
    }
    #[test]
    fn refund_request_and_recovery_guards() {
        let r = row();
        assert!(
            require_refund_requestable(&actor("pms.cashier"), &r, 1000, "Guest asked", 2500)
                .is_ok()
        );
        assert_eq!(
            require_refund_requestable(&actor("pms.cashier"), &r, 3000, "Guest asked", 2500)
                .unwrap_err()
                .code,
            "PMS_REFUND_EXCEEDS_PAYMENT"
        );
        let mut no_email = row();
        no_email.payer_email = None;
        assert_eq!(
            require_refund_requestable(&actor("pms.cashier"), &no_email, 100, "Guest asked", 2500)
                .unwrap_err()
                .code,
            "PMS_OFFLINE_REFUND_REQUIRED"
        );
        let mgr = PmsBoardActor {
            user_id: "mgr".into(),
            ..actor("pms.approve")
        };
        let mut failed = row();
        failed.refund_state = Some("failed".into());
        assert!(require_recoverable(&mgr, &[], Some(&failed), "Recover it").is_ok());
        assert_eq!(
            require_recoverable(&actor("pms.approve"), &[], Some(&failed), "Recover it")
                .unwrap_err()
                .code,
            "PMS_REFUND_RECOVERY_UNAVAILABLE"
        );
        assert_eq!(
            require_failed_recovery(&failed, None).unwrap_err().code,
            "PMS_REFUND_PROVIDER_MISSING"
        );
        assert_eq!(
            require_failed_recovery(&failed, Some("succeeded"))
                .unwrap_err()
                .code,
            "PMS_REFUND_PROVIDER_PENDING"
        );
        assert!(require_failed_recovery(&failed, Some("failed")).is_ok());
        assert!(!finance_rows_visible(&actor("pms.cashier")));
        assert!(finance_rows_visible(&actor("finance.read")));
    }
    #[test]
    fn create_and_qr_guards() {
        let key = "123e4567-e89b-12d3-a456-426614174000";
        let input = CounterCreateInput {
            property_id: "p".into(),
            guest_account_id: "g".into(),
            kind: "receipt".into(),
            amount_minor: 100,
            payer_email: String::new(),
        };
        assert!(validate_create(key, &input).is_ok());
        assert!(validate_create("not-a-uuid", &input).is_err());
        assert_eq!(
            require_key_fresh("a", "b", "c").unwrap_err().code,
            "PMS_PAYMENT_KEY_REUSED"
        );
        assert!(require_key_fresh("b", "b", "c").is_ok());
        let mut r = row();
        r.state = "requested".into();
        r.provider_id = None;
        r.expires_at = 5;
        assert_eq!(
            require_qr_issuable(&r, 10).unwrap_err().code,
            "PMS_PAYMENT_EXPIRED"
        );
        let mut qr = intent();
        qr.status = "requires_action".into();
        qr.qr_data = Some("0000".into());
        assert_eq!(require_promptpay_qr(&qr).unwrap(), "0000");
        qr.qr_data = None;
        assert_eq!(
            require_promptpay_qr(&qr).unwrap_err().code,
            "PMS_PROMPTPAY_QR_UNAVAILABLE"
        );
    }
    #[test]
    fn counter_receipt_advances_pocket_and_tax() {
        let mut account = PmsRecord {
            id: "guest".into(),
            kind: "guest_account".into(),
            version: 1,
            updated_at: 0,
            data: json!({"state":"open","due":1000,"advance":0,"advanceTax":0,"deposit":0,"refundReserved":0,"depositRefundReserved":0,"refundHolds":[]}),
        };
        let mut effects = PmsRefundEffects::default();
        let entry = apply_counter_receipt(
            &mut account,
            &row(),
            "entry-new",
            "2026-12-11",
            700,
            true,
            false,
            20,
            &mut effects,
        )
        .unwrap();
        assert_eq!(account.data["advance"], 2500);
        assert_eq!(account.data["advanceTax"], 98);
        assert_eq!(entry.data["kind"], "payment");
        assert_eq!(entry.data["sourceKey"], "");
        assert_eq!(effects.postings.len(), 2);
    }

    #[test]
    fn digest_payloads_match_retained_stringify() {
        let input = CounterCreateInput {
            property_id: "prop".into(),
            guest_account_id: "guest".into(),
            kind: "receipt".into(),
            amount_minor: 2500,
            payer_email: "g@x.test".into(),
        };
        assert_eq!(
            digest_payload("cashier", "company", &canonical_input_json(&input)),
            "{\"actor\":\"cashier\",\"company\":\"company\",\"input\":{\"propertyId\":\"prop\",\"guestAccountId\":\"guest\",\"kind\":\"receipt\",\"amountMinor\":2500,\"payerEmail\":\"g@x.test\"}}"
        );
        assert_eq!(
            digest_payload("cashier", "company", &legacy_input_json(&input)),
            "{\"actor\":\"cashier\",\"company\":\"company\",\"input\":{\"propertyId\":\"prop\",\"folioId\":\"guest\",\"kind\":\"receipt\",\"amountMinor\":2500,\"payerEmail\":\"g@x.test\"}}"
        );
    }
}
