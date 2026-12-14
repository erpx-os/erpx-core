//! Pure Stripe mapping for the PMS counter PromptPay create leg.
//!
//! Mirrors the retained TS `stripeCall` invocation in `ensurePmsStripeQr`
//! (`application/pms-stripe.ts`): `POST payment_intents` with the
//! PromptPay form body, Connect account routing and the
//! `pms-counter-{id}` idempotency key, then the
//! `next_action.promptpay_display_qr_code.data` extraction. This module
//! performs no network call and mints no provider fact: composition binds
//! a verified transport that supplies the raw Stripe JSON, and every
//! returned fact is re-checked by the domain guards before any settle.
use crate::domain::stripe_payment::{CounterIntentFacts, CounterPaymentRow};
use crate::domain::stripe_refund::provider_unavailable;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::collections::BTreeMap;

/// Stripe form body for PromptPay creation, in retained field order.
/// `receipt_email` is sent only when the row carries a payer email,
/// exactly as TS spreads it conditionally.
pub fn promptpay_create_form(row: &CounterPaymentRow) -> Vec<(String, String)> {
    let mut form = vec![
        ("amount".to_owned(), row.amount_minor.to_string()),
        ("currency".to_owned(), "thb".to_owned()),
        ("payment_method_types[0]".to_owned(), "promptpay".to_owned()),
        (
            "payment_method_data[type]".to_owned(),
            "promptpay".to_owned(),
        ),
        ("confirm".to_owned(), "true".to_owned()),
        (
            "metadata[pms_counter_payment_id]".to_owned(),
            row.id.clone(),
        ),
    ];
    if let Some(email) = row.payer_email.as_deref().filter(|v| !v.is_empty()) {
        form.push(("receipt_email".to_owned(), email.to_owned()));
    }
    form
}

/// Retained idempotency key for counter PromptPay creation.
pub fn promptpay_idempotency_key(id: &str) -> String {
    format!("pms-counter-{id}")
}

/// Retained idempotency key for counter PromptPay cancellation.
pub fn promptpay_cancel_idempotency_key(id: &str) -> String {
    format!("pms-counter-cancel-{id}")
}

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|field| !field.is_empty())
        .map(str::to_owned)
}

/// Map one raw Stripe PaymentIntent JSON object to owner facts. A missing
/// or empty `id` fails closed with the provider-unavailable error (no
/// provider fact is minted); every other absent field stays absent so the
/// domain QR/intent guards reject it with their retained codes.
pub fn intent_facts(value: &Value) -> Result<CounterIntentFacts, BusinessError> {
    let id = text(value, "id").ok_or_else(provider_unavailable)?;
    let mut metadata = BTreeMap::new();
    if let Some(fields) = value.get("metadata").and_then(Value::as_object) {
        for (key, field) in fields {
            if let Some(field) = field.as_str() {
                metadata.insert(key.clone(), field.to_owned());
            }
        }
    }
    let qr_data = value
        .get("next_action")
        .and_then(|action| action.get("promptpay_display_qr_code"))
        .and_then(|qr| qr.get("data"))
        .and_then(Value::as_str)
        .filter(|field| !field.is_empty())
        .map(str::to_owned);
    Ok(CounterIntentFacts {
        id,
        status: text(value, "status").unwrap_or_default(),
        amount_received: value.get("amount_received").and_then(Value::as_i64),
        currency: text(value, "currency"),
        metadata,
        qr_data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row() -> CounterPaymentRow {
        CounterPaymentRow {
            id: "11111111-2222-3333-4444-555555555555".into(),
            request_hash: "h".into(),
            property_id: "prop".into(),
            guest_account_id: "guest".into(),
            company_id: "company".into(),
            account_id: "acct_1".into(),
            livemode: false,
            kind: "receipt".into(),
            amount_minor: 2500,
            payer_email: Some("g@x.test".into()),
            provider_id: None,
            qr_data: None,
            state: "requested".into(),
            expires_at: 100,
            entry_id: None,
            refund_state: None,
            refund_amount_minor: None,
            refund_reason: None,
            refund_requested_by: None,
            refund_id: None,
            clearing_account: "edc".into(),
            provider_succeeded_at: None,
            refund_reserved: false,
            refund_liability_posted: false,
            refund_generation: 0,
            refund_approved_by: None,
            refund_reason_text: None,
            created_by: "cashier".into(),
            created_at: 1,
        }
    }

    #[test]
    fn promptpay_form_mirrors_retained_body_and_key() {
        assert_eq!(
            promptpay_create_form(&row()),
            vec![
                ("amount".to_owned(), "2500".to_owned()),
                ("currency".to_owned(), "thb".to_owned()),
                ("payment_method_types[0]".to_owned(), "promptpay".to_owned()),
                (
                    "payment_method_data[type]".to_owned(),
                    "promptpay".to_owned()
                ),
                ("confirm".to_owned(), "true".to_owned()),
                (
                    "metadata[pms_counter_payment_id]".to_owned(),
                    "11111111-2222-3333-4444-555555555555".to_owned()
                ),
                ("receipt_email".to_owned(), "g@x.test".to_owned()),
            ]
        );
        assert_eq!(
            promptpay_idempotency_key(&row().id),
            "pms-counter-11111111-2222-3333-4444-555555555555"
        );
        assert_eq!(
            promptpay_cancel_idempotency_key(&row().id),
            "pms-counter-cancel-11111111-2222-3333-4444-555555555555"
        );
    }

    #[test]
    fn promptpay_form_omits_receipt_email_without_payer() {
        let mut bare = row();
        bare.payer_email = None;
        assert_eq!(promptpay_create_form(&bare).len(), 6);
        bare.payer_email = Some(String::new());
        assert_eq!(promptpay_create_form(&bare).len(), 6);
    }

    #[test]
    fn intent_facts_extract_qr_and_metadata() {
        let value = json!({
            "id": "pi_1",
            "status": "requires_action",
            "amount_received": null,
            "currency": "thb",
            "metadata": {"pms_counter_payment_id": "pay-1", "n": 3},
            "next_action": {"promptpay_display_qr_code": {"data": "000010..."}}
        });
        let facts = intent_facts(&value).unwrap();
        assert_eq!(facts.id, "pi_1");
        assert_eq!(facts.status, "requires_action");
        assert_eq!(facts.qr_data.as_deref(), Some("000010..."));
        assert_eq!(
            facts
                .metadata
                .get("pms_counter_payment_id")
                .map(String::as_str),
            Some("pay-1")
        );
        assert!(!facts.metadata.contains_key("n"));
        let error = intent_facts(&json!({"status": "requires_action"})).unwrap_err();
        assert_eq!(error.code, "PMS_REFUND_UNAVAILABLE");
    }
}
