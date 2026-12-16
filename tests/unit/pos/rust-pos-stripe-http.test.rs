//! Exact raw-body webhook authentication, replay window and connected-account
//! evidence. These tests use real HMAC rather than a forged actor or flag.
use erpx_platform_shared_server::public::TimestampMillis;
use erpx_pos_server::public::stripe::{StripeWebhookSecret, verify_stripe_webhook};
fn signature(body: &[u8], timestamp: i64) -> String {
    let mut signed = format!("{timestamp}.").into_bytes();
    signed.extend_from_slice(body);
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"whsec_fixture_native_pos_test");
    let sig = ring::hmac::sign(&key, &signed)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    format!("t={timestamp},v1={sig}")
}
const BODY:&[u8]=br#"{"id":"evt_Ezze1","object":"event","account":"acct_EzzeSandbox","livemode":false,"created":1800000000,"type":"checkout.session.completed","data":{"object":{"id":"cs_test_Ezze1"}}}"#;
#[test]
fn exact_raw_body_and_signature_are_required_before_an_event_can_be_routed() {
    let secret = StripeWebhookSecret::new("whsec_fixture_native_pos_test".into()).unwrap();
    let header = signature(BODY, 1800000000);
    let now = TimestampMillis::new(1_800_000_000_000);
    let proof = verify_stripe_webhook(&secret, &header, BODY, now).unwrap();
    assert_eq!(proof.account_id(), "acct_EzzeSandbox");
    assert_eq!(proof.id(), "evt_Ezze1");
    assert_eq!(proof.created_at(), 1_800_000_000_000);
    let mut altered = BODY.to_vec();
    altered.push(b' ');
    assert!(verify_stripe_webhook(&secret, &header, &altered, now).is_err());
    assert!(verify_stripe_webhook(&secret, &signature(BODY, 1799999699), BODY, now).is_err());
    assert!(verify_stripe_webhook(&secret, &signature(BODY, 1800000301), BODY, now).is_err());
    assert!(verify_stripe_webhook(&secret, &format!("{header},t=1800000000"), BODY, now).is_err());
    assert!(verify_stripe_webhook(&secret, "t=1800000000,v1=bad", BODY, now).is_err());
}
#[test]
fn key_rotation_accepts_a_valid_v1_while_unsigned_or_unroutable_json_is_refused() {
    let secret = StripeWebhookSecret::new("whsec_fixture_native_pos_test".into()).unwrap();
    let now = TimestampMillis::new(1_800_000_000_000);
    let header = signature(BODY, 1800000000);
    let rotated = format!("{header},v1={}", "0".repeat(64));
    assert!(verify_stripe_webhook(&secret, &rotated, BODY, now).is_ok());
    for body in [br#"{"id":"evt_Ezze1"}"#.as_slice(),br#"{"id":"evt_Ezze1","object":"event","livemode":false,"created":1800000000,"type":"checkout.session.completed","data":{"object":{}}}"#.as_slice()] {
        assert!(verify_stripe_webhook(&secret,&signature(body,1800000000),body,now).is_err());
    }
    let oversized = vec![b'x'; 256 * 1024 + 1];
    assert!(
        verify_stripe_webhook(&secret, &signature(&oversized, 1800000000), &oversized, now)
            .is_err()
    );
}
