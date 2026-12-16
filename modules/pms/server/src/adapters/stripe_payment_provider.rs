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
use crate::application::room_board::PmsBoardFuture;
use crate::application::stripe_payment::CounterPaymentProvider;
use crate::domain::stripe_payment::{CounterIntentFacts, CounterPaymentRow, CounterRefundFacts};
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

/// Stripe form body for counter refund creation, in retained field
/// order (TS `processPmsStripeRefund`): the provider PaymentIntent id,
/// the refund amount, the payer instructions email and both metadata
/// ids (the generation is always sent, as TS sends it).
pub fn refund_create_form(row: &CounterPaymentRow) -> Vec<(String, String)> {
    vec![
        (
            "payment_intent".to_owned(),
            row.provider_id.clone().unwrap_or_default(),
        ),
        (
            "amount".to_owned(),
            row.refund_amount_minor.unwrap_or_default().to_string(),
        ),
        (
            "instructions_email".to_owned(),
            row.payer_email.clone().unwrap_or_default(),
        ),
        (
            "metadata[pms_counter_payment_id]".to_owned(),
            row.id.clone(),
        ),
        (
            "metadata[pms_counter_refund_generation]".to_owned(),
            row.refund_generation.to_string(),
        ),
    ]
}

/// Retained idempotency key for counter refund creation: the
/// `-{generation}` suffix is appended only for a non-zero generation,
/// exactly as the retained TS template presents it.
pub fn refund_idempotency_key(row: &CounterPaymentRow) -> String {
    match row.refund_generation {
        0 => format!("pms-counter-refund-{}", row.id),
        generation => format!("pms-counter-refund-{}-{generation}", row.id),
    }
}

/// Map one raw Stripe refund JSON object to owner facts. A missing id
/// falls back to the requested refund id (the retained composition
/// mapping); an absent status stays empty so the domain guards fold it
/// to their retained pending/mismatch codes instead of a settle.
pub fn refund_facts(value: &Value, refund_id: &str) -> CounterRefundFacts {
    let mut metadata = BTreeMap::new();
    if let Some(fields) = value.get("metadata").and_then(Value::as_object) {
        for (key, field) in fields {
            if let Some(field) = field.as_str() {
                metadata.insert(key.clone(), field.to_owned());
            }
        }
    }
    CounterRefundFacts {
        id: text(value, "id").unwrap_or_else(|| refund_id.to_owned()),
        status: text(value, "status").unwrap_or_default(),
        amount: value.get("amount").and_then(Value::as_i64),
        metadata,
    }
}

/// One verified Stripe transport call in owner-local plain data: the
/// same field shape as the POS `StripeProviderRequest`, so composition
/// maps it 1:1 onto the per-mode transport client (test/live secret by
/// `livemode`, Connect `account_id`) without re-deriving any field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterStripeRequest {
    pub livemode: bool,
    pub method: CounterStripeMethod,
    pub path: String,
    pub account_id: String,
    pub idempotency_key: Option<String>,
    pub form: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CounterStripeMethod {
    Get,
    Post,
}

/// Verified Stripe transport port. Composition implements it over the
/// POS `StripeApiClient`; this owner never mints a provider result and
/// re-checks every returned fact in the domain guards.
pub trait CounterStripeTransport: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: &'a CounterStripeRequest,
    ) -> PmsBoardFuture<'a, Value, BusinessError>;
}

/// [`CounterPaymentProvider`] over a composition-bound transport: every
/// retained TS `stripeCall` invocation of the counter family (PromptPay
/// create, intent read, cancel, refund create/read) with its retained
/// path, Connect account, idempotency key and form body.
pub struct TransportCounterPaymentProvider<T> {
    transport: T,
}

impl<T> TransportCounterPaymentProvider<T> {
    pub fn new(transport: T) -> Self {
        Self { transport }
    }
}

fn provider_id(row: &CounterPaymentRow) -> Result<&str, BusinessError> {
    row.provider_id
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(provider_unavailable)
}

impl<T: CounterStripeTransport> CounterPaymentProvider for TransportCounterPaymentProvider<T> {
    fn create_promptpay<'a>(
        &'a self,
        row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, CounterIntentFacts, BusinessError> {
        Box::pin(async move {
            let request = CounterStripeRequest {
                livemode: row.livemode,
                method: CounterStripeMethod::Post,
                path: "payment_intents".to_owned(),
                account_id: row.account_id.clone(),
                idempotency_key: Some(promptpay_idempotency_key(&row.id)),
                form: promptpay_create_form(row),
            };
            intent_facts(&self.transport.execute(&request).await?)
        })
    }

    fn intent<'a>(
        &'a self,
        row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, CounterIntentFacts, BusinessError> {
        Box::pin(async move {
            let request = CounterStripeRequest {
                livemode: row.livemode,
                method: CounterStripeMethod::Get,
                path: format!("payment_intents/{}", provider_id(row)?),
                account_id: row.account_id.clone(),
                idempotency_key: None,
                form: vec![],
            };
            intent_facts(&self.transport.execute(&request).await?)
        })
    }

    fn cancel_intent<'a>(
        &'a self,
        row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let request = CounterStripeRequest {
                livemode: row.livemode,
                method: CounterStripeMethod::Post,
                path: format!("payment_intents/{}/cancel", provider_id(row)?),
                account_id: row.account_id.clone(),
                idempotency_key: Some(promptpay_cancel_idempotency_key(&row.id)),
                form: vec![],
            };
            self.transport.execute(&request).await?;
            Ok(())
        })
    }

    fn create_refund<'a>(
        &'a self,
        row: &'a CounterPaymentRow,
    ) -> PmsBoardFuture<'a, CounterRefundFacts, BusinessError> {
        Box::pin(async move {
            provider_id(row)?;
            let request = CounterStripeRequest {
                livemode: row.livemode,
                method: CounterStripeMethod::Post,
                path: "refunds".to_owned(),
                account_id: row.account_id.clone(),
                idempotency_key: Some(refund_idempotency_key(row)),
                form: refund_create_form(row),
            };
            let value = self.transport.execute(&request).await?;
            Ok(refund_facts(
                &value,
                row.refund_id.as_deref().unwrap_or_default(),
            ))
        })
    }

    fn provider_refund<'a>(
        &'a self,
        row: &'a CounterPaymentRow,
        refund_id: &'a str,
    ) -> PmsBoardFuture<'a, CounterRefundFacts, BusinessError> {
        Box::pin(async move {
            let request = CounterStripeRequest {
                livemode: row.livemode,
                method: CounterStripeMethod::Get,
                path: format!("refunds/{refund_id}"),
                account_id: row.account_id.clone(),
                idempotency_key: None,
                form: vec![],
            };
            let value = self.transport.execute(&request).await?;
            Ok(refund_facts(&value, refund_id))
        })
    }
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

    struct FakeTransport {
        seen: std::sync::Mutex<Vec<CounterStripeRequest>>,
        response: Value,
    }

    impl CounterStripeTransport for FakeTransport {
        fn execute<'a>(
            &'a self,
            request: &'a CounterStripeRequest,
        ) -> PmsBoardFuture<'a, Value, BusinessError> {
            self.seen.lock().unwrap().push(request.clone());
            let response = self.response.clone();
            Box::pin(async move { Ok(response) })
        }
    }

    #[tokio::test]
    async fn transport_provider_mirrors_retained_stripe_calls() {
        let mut refund_row = row();
        refund_row.provider_id = Some("pi_1".into());
        refund_row.refund_amount_minor = Some(1000);
        refund_row.refund_generation = 2;
        refund_row.refund_id = Some("re_1".into());
        assert_eq!(
            refund_create_form(&refund_row),
            vec![
                ("payment_intent".to_owned(), "pi_1".to_owned()),
                ("amount".to_owned(), "1000".to_owned()),
                ("instructions_email".to_owned(), "g@x.test".to_owned()),
                (
                    "metadata[pms_counter_payment_id]".to_owned(),
                    refund_row.id.clone()
                ),
                (
                    "metadata[pms_counter_refund_generation]".to_owned(),
                    "2".into()
                ),
            ]
        );
        assert_eq!(
            refund_idempotency_key(&refund_row),
            format!("pms-counter-refund-{}-2", refund_row.id)
        );
        let mut generation_zero = refund_row.clone();
        generation_zero.refund_generation = 0;
        assert_eq!(
            refund_idempotency_key(&generation_zero),
            format!("pms-counter-refund-{}", refund_row.id)
        );

        let transport = FakeTransport {
            seen: std::sync::Mutex::new(Vec::new()),
            response: json!({
                "id": "pi_1",
                "status": "requires_action",
                "currency": "thb",
                "metadata": {"pms_counter_payment_id": refund_row.id},
                "next_action": {"promptpay_display_qr_code": {"data": "qr"}}
            }),
        };
        let provider = TransportCounterPaymentProvider::new(transport);
        let created = provider.create_promptpay(&refund_row).await.unwrap();
        assert_eq!(created.qr_data.as_deref(), Some("qr"));
        provider.intent(&refund_row).await.unwrap();
        provider.cancel_intent(&refund_row).await.unwrap();
        let refund = provider.create_refund(&refund_row).await.unwrap();
        assert_eq!(refund.id, "pi_1");
        provider.provider_refund(&refund_row, "re_1").await.unwrap();

        let seen = provider.transport.seen.lock().unwrap();
        assert_eq!(seen.len(), 5);
        assert_eq!(seen[0].method, CounterStripeMethod::Post);
        assert_eq!(seen[0].path, "payment_intents");
        assert_eq!(seen[0].account_id, "acct_1");
        assert!(!seen[0].livemode);
        assert_eq!(
            seen[0].idempotency_key.as_deref(),
            Some(format!("pms-counter-{}", refund_row.id).as_str())
        );
        assert_eq!(seen[0].form, promptpay_create_form(&refund_row));
        assert_eq!(seen[1].method, CounterStripeMethod::Get);
        assert_eq!(seen[1].path, "payment_intents/pi_1");
        assert_eq!(seen[1].idempotency_key, None);
        assert_eq!(seen[2].method, CounterStripeMethod::Post);
        assert_eq!(seen[2].path, "payment_intents/pi_1/cancel");
        assert_eq!(
            seen[2].idempotency_key.as_deref(),
            Some(format!("pms-counter-cancel-{}", refund_row.id).as_str())
        );
        assert!(seen[2].form.is_empty());
        assert_eq!(seen[3].method, CounterStripeMethod::Post);
        assert_eq!(seen[3].path, "refunds");
        assert_eq!(seen[3].form, refund_create_form(&refund_row));
        assert_eq!(seen[4].method, CounterStripeMethod::Get);
        assert_eq!(seen[4].path, "refunds/re_1");

        let bare = row();
        let error = provider.intent(&bare).await.unwrap_err();
        assert_eq!(error.code, "PMS_REFUND_UNAVAILABLE");
        let error = provider.create_refund(&bare).await.unwrap_err();
        assert_eq!(error.code, "PMS_REFUND_UNAVAILABLE");
    }
}
