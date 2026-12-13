//! Actual native Stripe request/evidence rules. No external provider writes.
use erpx_platform_shared_server::public::TimestampMillis;
use erpx_pos_server::public::{stripe::*, stripe_provider::*};
use serde_json::{Value, json};
fn payment() -> StripePaymentSnapshot {
    StripePaymentSnapshot {
        payment_id: "payment-1".into(),
        sale_id: "sale-1".into(),
        company_id: "ezze-co".into(),
        holding_id: "h004".into(),
        holding_slug: "ezze".into(),
        branch_id: "ezze-main".into(),
        account_id: "acct_EzzeSandbox".into(),
        mode: StripeMode::Test,
        currency: "USD".into(),
        amount_minor: 1295,
        sale_number: "POS-EZZE-1".into(),
        created_at: 1_800_000_000_123,
        provider_id: None,
        method: "stripe_card".into(),
        payer_email: None,
    }
}
fn session() -> Value {
    json!({"id":"cs_test_Ezze1","object":"checkout.session","mode":"payment","livemode":false,"currency":"usd","amount_total":1295,"status":"open","payment_status":"unpaid","url":"https://checkout.stripe.com/c/pay/cs_test_Ezze1#provider-fragment","expires_at":1800003600,"payment_intent":"pi_Ezze1","metadata":{"pos_payment_id":"payment-1","erpx_company_id":"ezze-co","erpx_holding_id":"h004"}})
}
fn signed_event(value: &Value) -> VerifiedStripeEvent {
    let secret = "whsec_fixture_native_pos_test";
    let bytes = value.to_string().into_bytes();
    let mut signed = b"1800000000.".to_vec();
    signed.extend_from_slice(&bytes);
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
    let sig = ring::hmac::sign(&key, &signed)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    verify_stripe_webhook(
        &StripeWebhookSecret::new(secret.into()).unwrap(),
        &format!("t=1800000000,v1={sig}"),
        &bytes,
        TimestampMillis::new(1_800_000_000_500),
    )
    .unwrap()
}
fn event(account: &str, mode: bool, object: Value) -> Value {
    json!({"id":"evt_EzzePaid1","object":"event","account":account,"livemode":mode,"created":1800000000,"type":"checkout.session.completed","data":{"object":object}})
}
#[test]
fn card_presentment_is_separate_from_country_default_settlement_and_promptpay_is_thb_only() {
    let account = json!({"id":"acct_EzzeSandbox","object":"account","country":"TH","default_currency":"thb","charges_enabled":true,"payouts_enabled":false,"capabilities":{"card_payments":"active","promptpay_payments":"active"},"requirements":{"currently_due":[]}});
    let spec =
        json!({"id":"TH","object":"country_spec","supported_payment_currencies":["usd","thb"]});
    let profile = StripeAccountProfile::from_provider(&account, &spec, "acct_EzzeSandbox").unwrap();
    assert_eq!(profile.settlement_currency, "THB");
    assert!(profile.require_tender("USD", "stripe_card").is_ok());
    assert!(profile.require_tender("USD", "stripe_promptpay").is_err());
    assert!(profile.require_tender("THB", "stripe_promptpay").is_ok());
    assert!(profile.require_tender("EUR", "stripe_card").is_err());
    let mut paused = profile;
    paused.charges_enabled = false;
    assert!(paused.require_tender("USD", "stripe_card").is_err());
    assert!(
        StripeAccountProfile::from_provider(
            &account,
            &json!({"id":"US","object":"country_spec","supported_payment_currencies":["usd"]}),
            "acct_EzzeSandbox"
        )
        .is_err()
    );
}
#[test]
fn checkout_intention_keeps_original_usd_amount_metadata_key_and_expiration_across_retries() {
    let p = payment();
    let first = StripeProviderRequest::checkout(
        &p,
        "https://ezze.example.test/api/v1/holdings/ezze/pos/checkout/return",
        p.created_at,
    )
    .unwrap();
    let retry = StripeProviderRequest::checkout(
        &p,
        "https://ezze.example.test/api/v1/holdings/ezze/pos/checkout/return",
        p.created_at + 60_000,
    )
    .unwrap();
    assert_eq!(first, retry);
    assert_eq!(
        first.idempotency_key.as_deref(),
        Some("pos-checkout-payment-1")
    );
    assert_eq!(first.account_id.as_deref(), Some("acct_EzzeSandbox"));
    for (key, value) in [
        ("line_items[0][price_data][currency]", "usd"),
        ("line_items[0][price_data][unit_amount]", "1295"),
        ("metadata[erpx_company_id]", "ezze-co"),
        ("metadata[erpx_holding_id]", "h004"),
        ("metadata[pos_payment_id]", "payment-1"),
    ] {
        assert!(first.form.contains(&(key.into(), value.into())));
    }
    assert!(
        StripeProviderRequest::checkout(
            &p,
            "https://ezze.example.test/pos",
            p.created_at + 23 * 60 * 60 * 1000
        )
        .is_err()
    );
    let mut existing = p.clone();
    existing.provider_id = Some("cs_test_Ezze1".into());
    assert!(
        StripeProviderRequest::checkout(&existing, "https://ezze.example.test/pos", p.created_at)
            .is_err()
    );
    assert_eq!(
        StripeProviderRequest::expire_checkout(&existing)
            .unwrap()
            .path,
        "checkout/sessions/cs_test_Ezze1/expire"
    );
}
#[test]
fn checkout_does_not_treat_browser_redirect_or_unpaid_provider_state_as_paid() {
    let p = payment();
    let mut s = session();
    assert!(matches!(
        verify_checkout(&p, &s, None).unwrap(),
        StripePaymentEvidence::Open { .. }
    ));
    s["status"] = json!("complete");
    assert!(matches!(
        verify_checkout(&p, &s, None).unwrap(),
        StripePaymentEvidence::Pending { .. }
    ));
    s["payment_status"] = json!("paid");
    assert!(verify_checkout(&p, &s, None).is_err());
    let proof = signed_event(&event("acct_EzzeSandbox", false, s.clone()));
    assert!(matches!(
        verify_checkout(&p, &s, Some(&proof)).unwrap(),
        StripePaymentEvidence::Paid {
            paid_at: 1_800_000_000_000,
            ..
        }
    ));
    let wrong_account = signed_event(&event("acct_Other", false, s.clone()));
    assert!(verify_checkout(&p, &s, Some(&wrong_account)).is_err());
    let live = signed_event(&event("acct_EzzeSandbox", true, s.clone()));
    assert!(verify_checkout(&p, &s, Some(&live)).is_err());
}
#[test]
fn checkout_refuses_foreign_amount_currency_mode_metadata_session_and_redirect_host() {
    let p = payment();
    for (pointer, value) in [
        ("/amount_total", json!(1296)),
        ("/currency", json!("thb")),
        ("/livemode", json!(true)),
        ("/metadata/erpx_company_id", json!("other")),
        ("/metadata/erpx_holding_id", json!("h001")),
        ("/metadata/pos_payment_id", json!("other")),
        (
            "/url",
            json!("https://checkout.stripe.com.evil.example/pay"),
        ),
    ] {
        let mut s = session();
        *s.pointer_mut(pointer).unwrap() = value;
        assert!(verify_checkout(&p, &s, None).is_err(), "{pointer}");
    }
    let mut existing = p;
    existing.provider_id = Some("cs_test_Other".into());
    assert!(verify_checkout(&existing, &session(), None).is_err());
}
#[test]
fn refunds_bind_the_exact_original_payment_intent_amount_currency_and_refund_attempt() {
    let p = payment();
    let request = StripeProviderRequest::refund(&p, "refund-payment-1", "pi_Ezze1", 500).unwrap();
    assert_eq!(
        request.idempotency_key.as_deref(),
        Some("pos-refund-refund-payment-1")
    );
    let refund = json!({"id":"re_Ezze1","object":"refund","currency":"usd","amount":500,"status":"succeeded","payment_intent":"pi_Ezze1","metadata":{"pos_refund_payment_id":"refund-payment-1","pos_payment_id":"payment-1","erpx_company_id":"ezze-co","erpx_holding_id":"h004"}});
    assert_eq!(
        verify_refund(&refund, &p, "refund-payment-1", "pi_Ezze1", 500, None).unwrap(),
        StripeRefundEvidence::Succeeded
    );
    for (intent, amount, id) in [
        ("pi_Other", 500, "refund-payment-1"),
        ("pi_Ezze1", 501, "refund-payment-1"),
        ("pi_Ezze1", 500, "other"),
    ] {
        assert!(verify_refund(&refund, &p, id, intent, amount, None).is_err());
    }
    assert!(
        verify_refund(
            &refund,
            &p,
            "refund-payment-1",
            "pi_Ezze1",
            500,
            Some("re_Other")
        )
        .is_err()
    );
    assert!(StripeProviderRequest::refund(&p, "refund-payment-1", "pi_Ezze1", 1296).is_err());
}
#[test]
fn sandbox_transport_rejects_live_credentials_without_making_an_external_request() {
    assert!(StripeApiClient::test("sk_live_not_a_real_secret".into()).is_err());
    assert!(StripeApiClient::test("sk_test_invalid\\nheader".into()).is_err());
    assert!(
        format!(
            "{:?}",
            StripeWebhookSecret::new("whsec_fixture_native_pos_test".into()).unwrap()
        )
        .contains("[redacted]")
    );
}

#[test]
fn registered_return_realm_never_accepts_a_browser_host_or_another_company() {
    let realm = StripeRealm {
        holding_id: "h004".into(),
        holding_slug: "ezze".into(),
        company_id: "ezze-co".into(),
        company_slug: "ezze".into(),
        origin: "https://ezze.example.test".into(),
        account_country: "US".into(),
        settlement_currency: "USD".into(),
    };
    assert_eq!(
        realm.sale_return("sale-1").unwrap(),
        "https://ezze.example.test/api/v1/holdings/ezze/pos/checkout/return"
    );
    for origin in [
        "https://ezze.example.test@evil.example",
        "https://evil.example/path",
        "https://ezze.example.test/",
        "http://ezze.example.test",
    ] {
        let mut bad = realm.clone();
        bad.origin = origin.into();
        assert!(bad.validate().is_err());
    }
    assert!(realm.sale_return("sale&company=other").is_err());
    let request =
        StripeProviderRequest::create_account("connection-1", "ezze-co", "h004", "US", "USD", StripeMode::Test)
            .unwrap();
    assert!(request.form.contains(&("country".into(), "US".into())));
    assert!(
        !request
            .form
            .iter()
            .any(|(key, _)| key.contains("promptpay"))
    );
    assert!(
        StripeProviderRequest::create_account("connection-1", "ezze-co", "h004", "TH", "THB", StripeMode::Test)
            .unwrap()
            .form
            .iter()
            .any(|(key, _)| key.contains("promptpay"))
    );
}

struct ProtocolAuthority {
    current: bool,
}
impl StripeWorkAuthority for ProtocolAuthority {
    fn require_current<'a>(&'a self, _: &'a StripeWorkPayload) -> StripeFuture<'a, ()> {
        Box::pin(async move {
            if self.current {
                Ok(())
            } else {
                Err(erpx_platform_shared_server::public::BusinessError::invalid(
                    "TEST_AUTHORITY_REVOKED",
                    "Protocol fixture denies dispatch.",
                ))
            }
        })
    }
    fn require_owned<'a>(&'a self, _: &'a StripeWorkPayload) -> StripeFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn retain_request<'a>(
        &'a self,
        _: &'a StripeWorkPayload,
        request: &'a StripeProviderRequest,
    ) -> StripeFuture<'a, StripeProviderRequest> {
        Box::pin(async move { Ok(request.clone()) })
    }
    fn renew<'a>(&'a self, _: &'a StripeWorkPayload) -> StripeFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}
struct ProtocolProvider {
    responses: std::sync::Mutex<std::collections::VecDeque<Value>>,
    requests: std::sync::Mutex<Vec<StripeProviderRequest>>,
}
impl ProtocolProvider {
    fn new(responses: Vec<Value>) -> Self {
        Self {
            responses: std::sync::Mutex::new(responses.into()),
            requests: std::sync::Mutex::new(vec![]),
        }
    }
}
impl StripeProviderPort for ProtocolProvider {
    fn execute<'a>(&'a self, request: &'a StripeProviderRequest) -> StripeFuture<'a, Value> {
        self.requests.lock().unwrap().push(request.clone());
        Box::pin(async move {
            self.responses.lock().unwrap().pop_front().ok_or_else(|| {
                erpx_platform_shared_server::public::BusinessError::invalid(
                    "TEST_EXTRA_PROVIDER_CALL",
                    "Unexpected extra provider call.",
                )
            })
        })
    }
}
fn work(payment: StripePaymentSnapshot) -> LeasedStripeWork {
    LeasedStripeWork{id:"native-job-1".into(),record_id:payment.payment_id.clone(),payload:StripeWorkPayload{version:1,actor:StripeJobActor{binding_json:json!({"userId":"cashier","assignmentId":"assignment","holdingId":"h004","companyId":"ezze-co","branchId":null}).to_string(),user_id:"cashier".into(),assignment_id:"assignment".into(),holding_id:"h004".into(),company_id:"ezze-co".into(),branch_id:None},work:StripeWork::Checkout{payment,return_url:"https://ezze.example.test/api/v1/holdings/ezze/pos/checkout/return".into()}},token:"fixture-lease".into(),lease_until:1_800_000_060_000,attempts:1,created_at:1_800_000_000_123}
}
fn paid_facts() -> (Value, Value, Value) {
    let mut s = session();
    s["status"] = json!("complete");
    s["payment_status"] = json!("paid");
    let metadata =
        json!({"pos_payment_id":"payment-1","erpx_company_id":"ezze-co","erpx_holding_id":"h004"});
    let pi = json!({"id":"pi_Ezze1","object":"payment_intent","status":"succeeded","capture_method":"automatic","currency":"usd","livemode":false,"amount_received":1295,"latest_charge":"ch_Ezze1","metadata":metadata});
    let charge = json!({"id":"ch_Ezze1","object":"charge","payment_intent":"pi_Ezze1","status":"succeeded","paid":true,"captured":true,"currency":"usd","livemode":false,"amount":1295,"amount_captured":1295,"created":1800000000,"metadata":metadata});
    (s, pi, charge)
}
#[test]
fn provider_dispatch_revalidates_the_initiator_before_any_new_external_request() {
    let job = work(payment());
    let provider = ProtocolProvider::new(vec![session()]);
    let denied = sqlx::test_block_on(perform_stripe_work(
        &provider,
        &ProtocolAuthority { current: false },
        &job,
        job.created_at,
    ));
    assert!(denied.is_err());
    assert!(provider.requests.lock().unwrap().is_empty());
}
#[test]
fn polling_recovers_paid_money_from_actual_automatic_capture_charge_without_fabricating_an_event() {
    let (s, pi, charge) = paid_facts();
    let mut p = payment();
    p.provider_id = Some("cs_test_Ezze1".into());
    let mut job = work(p.clone());
    job.payload.work = StripeWork::CheckPayment { payment: p };
    let provider = ProtocolProvider::new(vec![s, pi, charge]);
    let result = sqlx::test_block_on(perform_stripe_work(
        &provider,
        &ProtocolAuthority { current: false },
        &job,
        job.created_at,
    ))
    .unwrap();
    assert!(matches!(
        result,
        StripeWorkOutcome::Checkout(StripePaymentEvidence::Paid {
            paid_at: 1_800_000_000_000,
            ..
        })
    ));
    assert_eq!(provider.requests.lock().unwrap().len(), 3);
}
#[test]
fn polling_without_provider_id_is_checkout_not_created_without_provider_call() {
    for provider_id in [None, Some(String::new())] {
        let mut p = payment();
        p.provider_id = provider_id;
        let mut job = work(p.clone());
        job.payload.work = StripeWork::CheckPayment { payment: p };
        let provider = ProtocolProvider::new(vec![]);
        let err = sqlx::test_block_on(perform_stripe_work(
            &provider,
            &ProtocolAuthority { current: true },
            &job,
            job.created_at,
        ))
        .unwrap_err();
        assert_eq!(err.code, "POS_CHECKOUT_NOT_CREATED");
        assert!(provider.requests.lock().unwrap().is_empty());
    }
}
#[test]
fn cancel_racing_with_paid_checkout_recovers_payment_and_never_expires_a_paid_session() {
    let (s, pi, charge) = paid_facts();
    let mut p = payment();
    p.provider_id = Some("cs_test_Ezze1".into());
    let mut job = work(p.clone());
    job.payload.work = StripeWork::CancelPayment { payment: p };
    let provider = ProtocolProvider::new(vec![s, pi, charge]);
    let result = sqlx::test_block_on(perform_stripe_work(
        &provider,
        &ProtocolAuthority { current: true },
        &job,
        job.created_at,
    ))
    .unwrap();
    assert!(matches!(
        result,
        StripeWorkOutcome::Checkout(StripePaymentEvidence::Paid { .. })
    ));
    assert!(
        provider
            .requests
            .lock()
            .unwrap()
            .iter()
            .all(|r| r.method == StripeHttpMethod::Get && !r.path.ends_with("/expire"))
    );
}
#[test]
fn paid_charge_recovery_rejects_manual_uncaptured_or_foreign_evidence() {
    let p = payment();
    let (s, pi, charge) = paid_facts();
    assert!(verify_checkout_charge(&p, &s, &pi, &charge).is_ok());
    for (pointer, value) in [
        ("/captured", json!(false)),
        ("/amount_captured", json!(1294)),
        ("/metadata/erpx_company_id", json!("other")),
        ("/payment_intent", json!("pi_Other")),
    ] {
        let mut c = charge.clone();
        *c.pointer_mut(pointer).unwrap() = value;
        assert!(verify_checkout_charge(&p, &s, &pi, &c).is_err());
    }
    let mut manual = pi;
    manual["capture_method"] = json!("manual");
    assert!(verify_checkout_charge(&p, &s, &manual, &charge).is_err());
}

#[test]
fn native_provider_commands_accept_only_sandbox_intentions_and_never_browser_account_or_return_authority()
 {
    use erpx_platform_shared_server::public::CommandKey;
    use erpx_pos_server::public::commands::{PosCommand, PosCommandInput, PosOperation};
    let parse = |op, body: &Value| {
        PosCommand::parse(op, CommandKey::new("stripe-domain-command").unwrap(), body)
    };
    for op in [
        PosOperation::ConnectionCreate,
        PosOperation::ConnectionRefresh,
    ] {
        assert!(parse(op, &json!({"livemode":false})).is_ok());
        // Live mode is a supported StripeMode (TS z.boolean livemode);
        // downstream adapters bind it strictly to the stored connection.
        assert!(parse(op, &json!({"livemode":true})).is_ok());
        for bad in [
            json!({"livemode":false,"accountId":"acct_Foreign"}),
            json!({"livemode":false,"returnUrl":"https://evil.example"}),
            json!({"livemode":false,"country":"TH"}),
        ] {
            assert!(parse(op, &bad).is_err());
        }
    }
    for op in [PosOperation::PaymentRetry, PosOperation::PaymentCancel] {
        assert!(parse(op, &json!({"id":"payment-1","expectedVersion":4})).is_ok());
        // w156: a valid payerEmail parses (its use is gated in the
        // application/adapter: retry + PromptPay only); "" parses as absent.
        // Invalid email shapes reject at parse (POS_COMMAND_INVALID).
        for good in [
            json!({"id":"payment-1","expectedVersion":4,"payerEmail":"other@example.test"}),
            json!({"id":"payment-1","expectedVersion":4,"payerEmail":""}),
        ] {
            assert!(parse(op, &good).is_ok());
        }
        for bad in [
            json!({"id":"payment-1","expectedVersion":0}),
            json!({"id":"payment-1","expectedVersion":4,"providerId":"cs_test_other"}),
            json!({"id":"payment-1","expectedVersion":4,"payerEmail":"other@"}),
            json!({"id":"payment-1","expectedVersion":4,"payerEmail":"other@example"}),
            json!({"id":"payment-1","expectedVersion":4,"payerEmail":"other @example.test"}),
        ] {
            assert!(parse(op, &bad).is_err());
        }
    }
    let with_email = parse(
        PosOperation::PaymentRetry,
        &json!({"id":"payment-1","expectedVersion":4,"payerEmail":"other@example.test"}),
    )
    .unwrap();
    assert!(matches!(
        &with_email.input,
        PosCommandInput::StripePaymentAction(input)
            if input.payer_email.as_deref() == Some("other@example.test")
    ));
    assert!(with_email.canonical_input.contains("other@example.test"));
    let empty_email = parse(
        PosOperation::PaymentRetry,
        &json!({"id":"payment-1","expectedVersion":4,"payerEmail":""}),
    )
    .unwrap();
    assert!(matches!(
        &empty_email.input,
        PosCommandInput::StripePaymentAction(input) if input.payer_email.is_none()
    ));
}
#[test]
fn native_queued_receipts_are_bound_to_the_exact_operation_record_and_version() {
    use erpx_platform_shared_server::public::CommandKey;
    use erpx_pos_server::public::commands::{PosCommand, PosOperation, parse_receipt_result};
    let command = PosCommand::parse(
        PosOperation::PaymentCancel,
        CommandKey::new("stripe-domain-cancel").unwrap(),
        &json!({"id":"payment-1","expectedVersion":4}),
    )
    .unwrap();
    let receipt = json!({"id":"payment-1","version":5,"queued":true,"operation":"payment.cancel"});
    let captured = parse_receipt_result(&receipt.to_string()).unwrap();
    assert!(captured.acknowledges(&command));
    assert_eq!(captured.to_wire(), receipt);
    for bad in [
        json!({"id":"payment-1","version":5}),
        json!({"id":"payment-1","version":5,"queued":true,"operation":"payment.retry"}),
        json!({"id":"other","version":5,"queued":true,"operation":"payment.cancel"}),
        json!({"id":"payment-1","version":4,"queued":true,"operation":"payment.cancel"}),
    ] {
        assert!(
            !parse_receipt_result(&bad.to_string())
                .unwrap()
                .acknowledges(&command)
        );
    }
    for bad in [
        json!({"id":"payment-1","version":5,"queued":false,"operation":"payment.cancel"}),
        json!({"id":"payment-1","version":5,"queued":true,"operation":"payment.cancel","paid":true}),
    ] {
        assert!(parse_receipt_result(&bad.to_string()).is_err());
    }
}
