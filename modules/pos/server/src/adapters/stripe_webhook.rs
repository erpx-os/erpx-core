//! Stripe webhook authentication before JSON parsing or any POS write.
use crate::domain::stripe::{MAX_WEBHOOK_BODY, StripeMode, VerifiedStripeEvent, stripe_id};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use ring::hmac;
use serde_json::Value;

pub struct StripeWebhookSecret(String);
impl std::fmt::Debug for StripeWebhookSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StripeWebhookSecret([redacted])")
    }
}
impl StripeWebhookSecret {
    pub fn new(value: String) -> Result<Self, BusinessError> {
        if !value.starts_with("whsec_")
            || value.chars().count() < 16
            || value.chars().count() > 512
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(invalid());
        }
        Ok(Self(value))
    }
}
fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "POS_STRIPE_SIGNATURE_INVALID",
        "The Stripe webhook could not be authenticated.",
    )
}
fn decode_signature(value: &str) -> Option<[u8; 32]> {
    if value.chars().count() != 64 {
        return None;
    }
    let mut output = [0u8; 32];
    let digit = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    };
    for (i, pair) in value.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        output[i] = (digit(pair[0])? << 4) | digit(pair[1])?;
    }
    Some(output)
}
pub fn verify_stripe_webhook(
    secret: &StripeWebhookSecret,
    signature: &str,
    body: &[u8],
    now: TimestampMillis,
) -> Result<VerifiedStripeEvent, BusinessError> {
    verify_stripe_webhook_with_limit(secret, signature, body, now, MAX_WEBHOOK_BODY)
}

/// Same authentication with a caller-bounded body ceiling. The host-routed
/// top-level endpoint keeps the TS 1,000,000-byte capture limit, while the
/// holding-scoped router keeps `MAX_WEBHOOK_BODY` above.
pub fn verify_stripe_webhook_with_limit(
    secret: &StripeWebhookSecret,
    signature: &str,
    body: &[u8],
    now: TimestampMillis,
    max_body: usize,
) -> Result<VerifiedStripeEvent, BusinessError> {
    if body.is_empty() || body.len() > max_body || signature.chars().count() > 2048 {
        return Err(invalid());
    }
    let mut time = None;
    let mut signatures = Vec::new();
    for piece in signature.split(',') {
        let (key, value) = piece.trim().split_once('=').ok_or_else(invalid)?;
        match key {
            "t" => {
                if time.is_some() || value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(invalid());
                }
                let parsed = value
                    .parse::<i64>()
                    .ok()
                    .filter(|n| *n > 0 && n.to_string() == value)
                    .ok_or_else(invalid)?;
                time = Some(parsed);
            }
            "v1" => {
                if signatures.len() >= 8 {
                    return Err(invalid());
                }
                signatures.push(decode_signature(value).ok_or_else(invalid)?);
            }
            "v0" => {}
            _ => return Err(invalid()),
        }
    }
    let timestamp = time.ok_or_else(invalid)?;
    let millis = timestamp.checked_mul(1000).ok_or_else(invalid)?;
    if now.get().abs_diff(millis) > 300_000 || signatures.is_empty() {
        return Err(invalid());
    }
    let mut signed = format!("{timestamp}.").into_bytes();
    signed.extend_from_slice(body);
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.0.as_bytes());
    if !signatures
        .iter()
        .any(|mac| hmac::verify(&key, &signed, mac).is_ok())
    {
        return Err(invalid());
    }
    let event: Value = serde_json::from_slice(body).map_err(|_| invalid())?;
    let string = |key: &str| {
        event
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.chars().count() <= 200)
            .map(str::to_owned)
            .ok_or_else(invalid)
    };
    let id = string("id")?;
    let account_id = string("account")?;
    if !stripe_id(&id, "evt_") || !stripe_id(&account_id, "acct_") || string("object")? != "event" {
        return Err(invalid());
    }
    let mode = match event.get("livemode").and_then(Value::as_bool) {
        Some(false) => StripeMode::Test,
        Some(true) => StripeMode::Live,
        _ => return Err(invalid()),
    };
    let created_at = event
        .get("created")
        .and_then(Value::as_i64)
        .filter(|v| *v > 0)
        .and_then(|v| v.checked_mul(1000))
        .filter(|v| *v <= now.get().saturating_add(300_000))
        .ok_or_else(invalid)?;
    let event_type = string("type")?;
    let object = event
        .get("data")
        .and_then(|v| v.get("object"))
        .filter(|v| v.is_object())
        .ok_or_else(invalid)?
        .clone();
    Ok(VerifiedStripeEvent {
        id,
        account_id,
        mode,
        created_at,
        event_type,
        object,
    })
}
