//! Owner-local HTTP ingress for the platform beta-billing Stripe webhook.
//!
//! Native port of the retained TypeScript
//! `modules/billing/server/src/application/beta-billing.ts:42-123`
//! (`verifyStripeSignature`, `stripeWebhook`, `applyLegacyStripeEvent`):
//! first `t=` plus any `v1=` candidates, HMAC-SHA256 over `{t}.{raw}` with
//! the single `STRIPE_WEBHOOK_SECRET`, 300 s tolerance, test-mode-only event
//! gate, durable inbox enqueue before acknowledgement. The router stops at
//! enqueue exactly like the live TS route (no retriever is passed there);
//! [`apply_legacy_stripe_event`] is the separately drained step the TS jobs
//! run against the same inbox. Composition supplies the secret(s), the clock
//! and the backend binds (`beta_enqueue_event` is
//! `INSERT INTO stripe_inbox ... ON CONFLICT DO NOTHING`, so redelivery
//! acknowledges again without a duplicate row).
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use ring::hmac;
use serde_json::{Value, json};
use std::{future::Future, pin::Pin, sync::Arc};

/// Byte cap of the retained TS route (`route.ts:7,18`): strictly greater is
/// `413 EVENT_TOO_LARGE`, checked while reading, before signature handling.
const BODY_LIMIT: usize = 256_000;
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

pub type BetaWebhookFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

fn invalid_signature() -> BusinessError {
    BusinessError::invalid("INVALID_SIGNATURE", "Invalid Stripe signature.")
}

fn invalid_event() -> BusinessError {
    BusinessError::invalid("INVALID_EVENT", "Only Stripe test events are accepted.")
}

fn event_too_large() -> BusinessError {
    BusinessError::invalid("EVENT_TOO_LARGE", "Event too large.")
}

fn live_subscription_rejected() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LIVE_SUBSCRIPTION_REJECTED",
        "Live Stripe subscription rejected.",
    )
}

/// TS `verifyStripeSignature` (`beta-billing.ts:42-66`): the first `t=`
/// part wins, every `v1=` part is a candidate, no trimming, and only
/// 64-char lowercase hex candidates reach HMAC. The signed payload uses
/// the raw `t` substring (leading zeros preserved), and tolerance is the
/// same float comparison `Math.abs(now / 1000 - Number(t)) > 300`.
pub fn verify_beta_stripe_signature(
    raw: &str,
    header: Option<&str>,
    secret: &str,
    now_ms: i64,
) -> bool {
    let mut time: Option<&str> = None;
    let mut signatures: Vec<&str> = Vec::new();
    for part in header.unwrap_or_default().split(',') {
        if let Some(candidate) = part.strip_prefix("t=") {
            if time.is_none() {
                time = Some(candidate);
            }
        } else if let Some(candidate) = part.strip_prefix("v1=") {
            signatures.push(candidate);
        }
    }
    let Some(time) = time else {
        return false;
    };
    if time.is_empty() || !time.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    let Ok(timestamp) = time.parse::<f64>() else {
        return false;
    };
    if (now_ms as f64 / 1000.0 - timestamp).abs() > 300.0 {
        return false;
    }
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let mut signed = String::with_capacity(time.len() + 1 + raw.len());
    signed.push_str(time);
    signed.push('.');
    signed.push_str(raw);
    signatures
        .iter()
        .filter_map(|candidate| decode_lowercase_hex(candidate))
        .any(|mac| hmac::verify(&key, signed.as_bytes(), &mac).is_ok())
}

fn decode_lowercase_hex(value: &str) -> Option<[u8; 32]> {
    if value.chars().count() != 64 || !value.is_ascii() {
        return None;
    }
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    };
    let mut output = [0u8; 32];
    for (index, pair) in value.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        output[index] = (digit(pair[0])? << 4) | digit(pair[1])?;
    }
    Some(output)
}

/// `Number.isSafeInteger` over the parsed JSON value: integral floats such
/// as `100.0` pass (JS parses them to an integer), strings do not.
fn safe_integer(value: &Value) -> Option<i64> {
    let number = value.as_number()?;
    if let Some(integer) = number.as_i64() {
        return (integer >= -MAX_SAFE_INTEGER && integer <= MAX_SAFE_INTEGER).then_some(integer);
    }
    if let Some(integer) = number.as_u64() {
        return (integer <= MAX_SAFE_INTEGER as u64).then_some(integer as i64);
    }
    let float = number.as_f64()?;
    (float.is_finite() && float.fract() == 0.0 && float.abs() <= MAX_SAFE_INTEGER as f64)
        .then_some(float as i64)
}

/// A gated beta Stripe event: string `id`/`type`, safe-integer `created`,
/// plus the full parsed object for `data.object.customer` extraction.
#[derive(Clone, Debug, PartialEq)]
pub struct BetaStripeEvent {
    pub id: String,
    pub event_type: String,
    pub created: i64,
    value: Value,
}

impl BetaStripeEvent {
    /// Shape-only construction for already-gated inbox payloads drained by
    /// jobs (the TS path passes the parsed payload straight to apply).
    pub fn from_value(value: Value) -> Option<Self> {
        let object = value.as_object()?;
        let id = object.get("id")?.as_str()?.to_owned();
        let event_type = object.get("type")?.as_str()?.to_owned();
        let created = safe_integer(object.get("created")?)?;
        Some(Self {
            id,
            event_type,
            created,
            value,
        })
    }

    pub fn as_value(&self) -> &Value {
        &self.value
    }

    /// `event.data?.object?.customer` when it is a string.
    pub fn customer(&self) -> Option<&str> {
        self.value
            .get("data")?
            .get("object")?
            .get("customer")?
            .as_str()
    }

    fn nested_object_livemode_is_true(&self) -> bool {
        self.value
            .get("data")
            .and_then(|data| data.get("object"))
            .and_then(|object| object.get("livemode"))
            == Some(&Value::Bool(true))
    }
}

/// JSON parse plus the TS test-mode gate (`beta-billing.ts:79-91`): rejects
/// unless `livemode` is exactly `false`, the nested object is not live,
/// the configured secret key is absent or `sk_test_`-prefixed, and
/// `id`/`type` are strings with a safe-integer `created`.
pub fn parse_beta_stripe_event(
    raw: &str,
    secret_key: Option<&str>,
) -> Result<BetaStripeEvent, BusinessError> {
    let value: Value = serde_json::from_str(raw).map_err(|_| invalid_event())?;
    let test_mode = value.as_object().is_some_and(|object| {
        object.get("livemode") == Some(&Value::Bool(false))
            && secret_key.is_none_or(|key| key.starts_with("sk_test_"))
    });
    let event = BetaStripeEvent::from_value(value).ok_or_else(invalid_event)?;
    if !test_mode || event.nested_object_livemode_is_true() {
        return Err(invalid_event());
    }
    Ok(event)
}

/// Current Stripe subscriptions for `apply_legacy_stripe_event`, already
/// schema-validated by the retriever port (TS `legacyStripeObjectSchema`).
#[derive(Clone, Debug, PartialEq)]
pub struct BetaSubscription {
    pub id: String,
    pub livemode: bool,
    pub created: f64,
    pub status: String,
    pub current_period_end: Option<f64>,
}

/// Facts handed to the `beta_apply_subscription` + `beta_apply_event`
/// binds; the composition backend maps `None` current to the TS defaults
/// (`null` id/period end, `free_beta` status).
#[derive(Clone, Debug, PartialEq)]
pub struct BetaApplyFacts {
    pub event_id: String,
    pub event_created: i64,
    pub current: Option<BetaSubscription>,
    pub holding_id: String,
    pub updated_at: i64,
    pub applied_at: i64,
}

/// Durable inbox port: composition executes the `beta_enqueue_event` bind
/// `[event.id, event.type, event.created, raw]` (`ON CONFLICT DO NOTHING`).
pub trait BetaWebhookBackend: Send + Sync {
    fn enqueue_event<'a>(
        &'a self,
        event: &'a BetaStripeEvent,
        raw: &'a str,
    ) -> BetaWebhookFuture<'a, ()>;
}

/// Inbox/apply ports of TS `applyLegacyStripeEvent`, backed by the
/// `beta_inbox_state`, `beta_legacy_customer`, `beta_ignore_event` and
/// `beta_apply_subscription`/`beta_apply_event` binds.
pub trait BetaLegacyApplyBackend: Send + Sync {
    fn inbox_state<'a>(&'a self, event_id: &'a str) -> BetaWebhookFuture<'a, Option<String>>;
    fn legacy_customer<'a>(&'a self, customer_id: &'a str)
    -> BetaWebhookFuture<'a, Option<String>>;
    fn ignore_event<'a>(&'a self, event_id: &'a str, now_ms: i64) -> BetaWebhookFuture<'a, ()>;
    fn apply_event<'a>(&'a self, facts: &'a BetaApplyFacts) -> BetaWebhookFuture<'a, ()>;
}

/// TS `stripeRequest` retrieval port: composition owns the `sk_test_`
/// check, the Stripe transport and the response schema, and returns the
/// validated subscription list for one request path.
pub trait BetaSubscriptionRetriever: Send + Sync {
    fn retrieve<'a>(&'a self, path: &'a str) -> BetaWebhookFuture<'a, Vec<BetaSubscription>>;
}

fn relevant_event_type(event_type: &str) -> bool {
    event_type.starts_with("customer.subscription.")
        || event_type.starts_with("invoice.paid")
        || event_type.starts_with("invoice.payment_failed")
        || event_type.starts_with("invoice.payment_action_required")
        || event_type.starts_with("checkout.session.completed")
}

/// JS `encodeURIComponent`: unreserved bytes stay literal, everything else
/// becomes uppercase-percent-encoded UTF-8.
fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => encoded.push(byte as char),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// TS `applyLegacyStripeEvent` (`beta-billing.ts:97-123`): non-pending
/// inbox rows acknowledge with no writes; pending rows that are
/// irrelevant or belong to no legacy customer are ignored; otherwise the
/// latest current test subscription is applied. Any live subscription in
/// the retrieved list rejects before the apply bind.
pub async fn apply_legacy_stripe_event(
    event: &BetaStripeEvent,
    backend: &dyn BetaLegacyApplyBackend,
    retriever: &dyn BetaSubscriptionRetriever,
    clock: &(dyn Clock + Sync),
) -> Result<(), BusinessError> {
    if backend.inbox_state(&event.id).await?.as_deref() != Some("pending") {
        return Ok(());
    }
    let customer = event.customer();
    let holding_id = match customer {
        Some(customer) => backend.legacy_customer(customer).await?,
        None => None,
    };
    if !relevant_event_type(&event.event_type) || holding_id.is_none() {
        backend.ignore_event(&event.id, clock.now().get()).await?;
        return Ok(());
    }
    let path = format!(
        "subscriptions?customer={}&status=all&limit=10",
        encode_uri_component(customer.unwrap_or_default())
    );
    let subscriptions = retriever.retrieve(&path).await?;
    if subscriptions
        .iter()
        .any(|subscription| subscription.livemode)
    {
        return Err(live_subscription_rejected());
    }
    let current =
        subscriptions
            .into_iter()
            .fold(
                None::<BetaSubscription>,
                |current, subscription| match current {
                    None => Some(subscription),
                    Some(best) if subscription.created > best.created => Some(subscription),
                    Some(best) => Some(best),
                },
            );
    let updated_at = clock.now().get();
    let applied_at = clock.now().get();
    backend
        .apply_event(&BetaApplyFacts {
            event_id: event.id.clone(),
            event_created: event.created,
            current,
            holding_id: holding_id.unwrap_or_default(),
            updated_at,
            applied_at,
        })
        .await?;
    Ok(())
}

pub struct BetaWebhookTarget {
    /// `STRIPE_WEBHOOK_SECRET`; missing or empty rejects every delivery
    /// with `400 INVALID_SIGNATURE`, mirroring `!ports.webhookSecret()`.
    pub webhook_secret: Option<String>,
    /// `STRIPE_SECRET_KEY`; `Some` values not starting with `sk_test_`
    /// fail the event gate, `None` skips that clause (TS `:82`).
    pub secret_key: Option<String>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub backend: Arc<dyn BetaWebhookBackend>,
}

pub struct BetaWebhookHttpState {
    target: BetaWebhookTarget,
}

fn secured(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.code {
        "INVALID_SIGNATURE" | "INVALID_EVENT" => StatusCode::BAD_REQUEST,
        "EVENT_TOO_LARGE" => StatusCode::PAYLOAD_TOO_LARGE,
        _ => match error.kind {
            FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
            FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
            FailureKind::Forbidden => StatusCode::FORBIDDEN,
            FailureKind::NotFound => StatusCode::NOT_FOUND,
            FailureKind::Conflict => StatusCode::CONFLICT,
            FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        },
    };
    json_response(
        status,
        json!({"error": {"code": error.code, "message": error.message}}),
    )
}

impl BetaWebhookHttpState {
    pub fn new(target: BetaWebhookTarget) -> Self {
        Self { target }
    }

    /// Exact webhook handler used by both the Router and owner tests. The
    /// body is size-checked first (TS route), then the signature is
    /// verified over the raw text before any JSON parsing or inbox write.
    pub async fn webhook(&self, headers: &HeaderMap, body: &[u8]) -> Response {
        match self.webhook_inner(headers, body).await {
            Ok(()) => json_response(StatusCode::OK, json!({"received": true})),
            Err(error) => error_response(error),
        }
    }

    async fn webhook_inner(&self, headers: &HeaderMap, body: &[u8]) -> Result<(), BusinessError> {
        if body.len() > BODY_LIMIT {
            return Err(event_too_large());
        }
        // The TS route lossily decodes the streamed bytes to text before
        // the application verifies and enqueues that exact string.
        let raw = String::from_utf8_lossy(body).into_owned();
        let secret = self
            .target
            .webhook_secret
            .as_deref()
            .filter(|secret| !secret.is_empty())
            .ok_or_else(invalid_signature)?;
        let signature = headers
            .get("stripe-signature")
            .and_then(|value| value.to_str().ok());
        if !verify_beta_stripe_signature(&raw, signature, secret, self.target.clock.now().get()) {
            return Err(invalid_signature());
        }
        let event = parse_beta_stripe_event(&raw, self.target.secret_key.as_deref())?;
        self.target.backend.enqueue_event(&event, &raw).await?;
        Ok(())
    }
}

async fn webhook_handler(
    State(state): State<Arc<BetaWebhookHttpState>>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = match to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(_) => return error_response(event_too_large()),
    };
    state.webhook(&parts.headers, &bytes).await
}

pub fn beta_webhook_router(target: BetaWebhookTarget) -> Router {
    Router::new()
        .route("/api/v1/stripe/webhook", post(webhook_handler))
        .with_state(Arc::new(BetaWebhookHttpState::new(target)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::TimestampMillis;
    use std::sync::Mutex;

    struct FixedClock(i64);

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    #[derive(Clone, Debug, PartialEq)]
    struct Enqueued {
        id: String,
        event_type: String,
        created: i64,
        raw: String,
    }

    struct FakeBackend {
        enqueued: Mutex<Vec<Enqueued>>,
        error: Option<BusinessError>,
    }

    impl FakeBackend {
        fn new() -> Self {
            Self {
                enqueued: Mutex::new(Vec::new()),
                error: None,
            }
        }
    }

    impl BetaWebhookBackend for FakeBackend {
        fn enqueue_event<'a>(
            &'a self,
            event: &'a BetaStripeEvent,
            raw: &'a str,
        ) -> BetaWebhookFuture<'a, ()> {
            Box::pin(async move {
                if let Some(error) = &self.error {
                    return Err(error.clone());
                }
                self.enqueued.lock().unwrap().push(Enqueued {
                    id: event.id.clone(),
                    event_type: event.event_type.clone(),
                    created: event.created,
                    raw: raw.to_owned(),
                });
                Ok(())
            })
        }
    }

    fn sign(secret: &str, time: &str, raw: &str) -> String {
        let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
        let mac = hmac::sign(&key, format!("{time}.{raw}").as_bytes());
        let hex: String = mac
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        format!("t={time},v1={hex}")
    }

    fn headers(signature: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(signature) = signature {
            headers.insert(
                "stripe-signature",
                HeaderValue::from_str(signature).unwrap(),
            );
        }
        headers
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn body_of(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = block_on(to_bytes(response.into_body(), 64 * 1024)).unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn test_state(
        webhook_secret: Option<&str>,
        secret_key: Option<&str>,
        now_ms: i64,
    ) -> (BetaWebhookHttpState, Arc<FakeBackend>) {
        let backend = Arc::new(FakeBackend::new());
        let state = BetaWebhookHttpState::new(BetaWebhookTarget {
            webhook_secret: webhook_secret.map(str::to_owned),
            secret_key: secret_key.map(str::to_owned),
            clock: Arc::new(FixedClock(now_ms)),
            backend: backend.clone(),
        });
        (state, backend)
    }

    const INVALID_SIGNATURE_BODY: &str =
        r#"{"error":{"code":"INVALID_SIGNATURE","message":"Invalid Stripe signature."}}"#;
    const INVALID_EVENT_BODY: &str =
        r#"{"error":{"code":"INVALID_EVENT","message":"Only Stripe test events are accepted."}}"#;
    const EVENT_TOO_LARGE_BODY: &str =
        r#"{"error":{"code":"EVENT_TOO_LARGE","message":"Event too large."}}"#;
    const RECEIVED_BODY: &str = r#"{"received":true}"#;

    // External vectors (Python hmac/hashlib), mirroring
    // billing-owner-services.test.ts:41 and beta-auth-billing.test.ts:307.
    #[test]
    fn signature_matches_ts_shape_rules() {
        // t=123, secret "secret", raw "raw" at now=123000ms: accepted.
        assert!(verify_beta_stripe_signature(
            "raw",
            Some("t=123,v1=6896097df18bc1d03737a33841463772c31d7934b145370666c85ecb30fbeaa3"),
            "secret",
            123_000,
        ));
        // Modified bytes reject (integration test: trailing space).
        assert!(!verify_beta_stripe_signature(
            "raw ",
            Some("t=123,v1=6896097df18bc1d03737a33841463772c31d7934b145370666c85ecb30fbeaa3"),
            "secret",
            123_000,
        ));
        // Badly shaped candidate is skipped; a later valid v1 still passes.
        assert!(!verify_beta_stripe_signature(
            "raw",
            Some("t=1,v1=bad"),
            "secret",
            123_000,
        ));
        assert!(verify_beta_stripe_signature(
            "raw",
            Some(
                "t=123,v1=bad,v1=6896097df18bc1d03737a33841463772c31d7934b145370666c85ecb30fbeaa3"
            ),
            "secret",
            123_000,
        ));
        // Uppercase hex is skipped by /^[a-f0-9]{64}$/, never normalised.
        assert!(!verify_beta_stripe_signature(
            "raw",
            Some("t=123,v1=6896097DF18BC1D03737A33841463772C31D7934B145370666C85ECB30FBEAA3"),
            "secret",
            123_000,
        ));
        // Missing/non-digit t, empty and absent headers reject.
        for header in [
            None,
            Some(""),
            Some("v1=abc"),
            Some("t=,v1=abc"),
            Some("t=12a,v1=abc"),
            Some("t=-1,v1=abc"),
        ] {
            assert!(
                !verify_beta_stripe_signature("raw", header, "secret", 123_000),
                "{header:?}"
            );
        }
        // The signed payload keeps the raw t substring: t=00123 verifies
        // against the "00123.raw" MAC, not the "123.raw" MAC.
        assert!(verify_beta_stripe_signature(
            "raw",
            Some("t=00123,v1=af76d7c591c45574a0220755f0b45376c7a906af02db1c222ddeeb2608825f69"),
            "secret",
            123_000,
        ));
        assert!(!verify_beta_stripe_signature(
            "raw",
            Some("t=00123,v1=6896097df18bc1d03737a33841463772c31d7934b145370666c85ecb30fbeaa3"),
            "secret",
            123_000,
        ));
        // Parts are not trimmed: " v1=..." never starts with "v1=".
        assert!(!verify_beta_stripe_signature(
            "raw",
            Some("t=123, v1=6896097df18bc1d03737a33841463772c31d7934b145370666c85ecb30fbeaa3"),
            "secret",
            123_000,
        ));
    }

    #[test]
    fn signature_tolerance_is_300_seconds_in_both_directions() {
        let now_ms = 1_700_000_000_000;
        let raw = "payload";
        for (time, accepted) in [
            ("1700000000", true),
            ("1699999700", true),
            ("1699999699", false),
            ("1700000300", true),
            ("1700000301", false),
            ("1", false),
        ] {
            assert_eq!(
                verify_beta_stripe_signature(
                    raw,
                    Some(&sign("whsec_test", time, raw)),
                    "whsec_test",
                    now_ms,
                ),
                accepted,
                "t={time}"
            );
        }
    }

    const EVENT100: &str =
        r#"{"id":"event","type":"customer.subscription.updated","created":100,"livemode":false}"#;

    #[test]
    fn webhook_acknowledges_only_after_enqueue() {
        let (state, backend) = test_state(Some("secret"), Some("sk_test_fixture"), 123_000);
        let signature = "t=123,v1=4094665bfe88ad9b93f2834a1a8a28c0a44d22171d9d7f009ca78094cb4e39bd";
        let (status, body) = body_of(block_on(
            state.webhook(&headers(Some(signature)), EVENT100.as_bytes()),
        ));
        assert_eq!((status, body.as_str()), (StatusCode::OK, RECEIVED_BODY));
        assert_eq!(
            backend.enqueued.lock().unwrap().as_slice(),
            [Enqueued {
                id: "event".into(),
                event_type: "customer.subscription.updated".into(),
                created: 100,
                raw: EVENT100.into(),
            }]
            .as_slice()
        );
        // Redelivery enqueues again at this layer; the composition bind
        // (ON CONFLICT DO NOTHING) makes the second delivery a no-op ack.
        let (status, body) = body_of(block_on(
            state.webhook(&headers(Some(signature)), EVENT100.as_bytes()),
        ));
        assert_eq!((status, body.as_str()), (StatusCode::OK, RECEIVED_BODY));
        assert_eq!(backend.enqueued.lock().unwrap().len(), 2);
    }

    #[test]
    fn webhook_rejects_signature_and_mode_gates_before_enqueue() {
        let raw = EVENT100.as_bytes();
        let good = sign("secret", "123", EVENT100);

        // Missing or empty webhook secret: 400 INVALID_SIGNATURE (TS:74).
        for secret in [None, Some("")] {
            let (state, backend) = test_state(secret, Some("sk_test_fixture"), 123_000);
            let (status, body) = body_of(block_on(state.webhook(&headers(Some(&good)), raw)));
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::BAD_REQUEST, INVALID_SIGNATURE_BODY)
            );
            assert!(backend.enqueued.lock().unwrap().is_empty());
        }
        // Bad signature and absent signature header.
        let (state, backend) = test_state(Some("secret"), Some("sk_test_fixture"), 123_000);
        for header in [headers(Some("t=123,v1=zzz")), headers(None)] {
            let (status, body) = body_of(block_on(state.webhook(&header, raw)));
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::BAD_REQUEST, INVALID_SIGNATURE_BODY)
            );
        }
        assert!(backend.enqueued.lock().unwrap().is_empty());

        // Test-mode gate (TS:79-91), each correctly signed.
        let invalid_events = [
            // Live top-level object (integration test replaces false->true).
            r#"{"id":"evt_test","type":"invoice.paid","created":1,"livemode":true}"#,
            // livemode missing is not exactly false.
            r#"{"id":"evt_test","type":"invoice.paid","created":1}"#,
            // Nested live object.
            r#"{"id":"evt_test","type":"invoice.paid","created":1,"livemode":false,"data":{"object":{"livemode":true}}}"#,
            // Non-string id / type.
            r#"{"id":7,"type":"invoice.paid","created":1,"livemode":false}"#,
            r#"{"type":"invoice.paid","created":1,"livemode":false}"#,
            r#"{"id":"evt_test","created":1,"livemode":false}"#,
            // created must be a safe integer.
            r#"{"id":"evt_test","type":"invoice.paid","created":1.5,"livemode":false}"#,
            r#"{"id":"evt_test","type":"invoice.paid","created":"1","livemode":false}"#,
            r#"{"id":"evt_test","type":"invoice.paid","created":9007199254740992,"livemode":false}"#,
            r#"{"id":"evt_test","type":"invoice.paid","created":-9007199254740992,"livemode":false}"#,
            r#"{"id":"evt_test","type":"invoice.paid","created":-9223372036854775808,"livemode":false}"#,
            // Non-object payloads carry no livemode === false.
            r#"[1,2]"#,
            r#""event""#,
        ];
        for event in invalid_events {
            let (state, backend) = test_state(Some("secret"), Some("sk_test_fixture"), 123_000);
            let signature = sign("secret", "123", event);
            let (status, body) = body_of(block_on(
                state.webhook(&headers(Some(&signature)), event.as_bytes()),
            ));
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::BAD_REQUEST, INVALID_EVENT_BODY),
                "{event}"
            );
            assert!(backend.enqueued.lock().unwrap().is_empty(), "{event}");
        }

        // A configured non-test secret key fails the gate; an absent one
        // skips that clause; an empty one is configured and fails it.
        for (secret_key, accepted) in [
            (Some("sk_live_fixture"), false),
            (Some(""), false),
            (Some("sk_test_fixture"), true),
            (None, true),
        ] {
            let (state, backend) = test_state(Some("secret"), secret_key, 123_000);
            let (status, body) = body_of(block_on(state.webhook(&headers(Some(&good)), raw)));
            if accepted {
                assert_eq!((status, body.as_str()), (StatusCode::OK, RECEIVED_BODY));
                assert_eq!(backend.enqueued.lock().unwrap().len(), 1);
            } else {
                assert_eq!(
                    (status, body.as_str()),
                    (StatusCode::BAD_REQUEST, INVALID_EVENT_BODY),
                    "{secret_key:?}"
                );
                assert!(backend.enqueued.lock().unwrap().is_empty());
            }
        }

        // Integral-float created parses like JS (100.0 is a safe integer).
        let float_event =
            r#"{"id":"evt_f","type":"invoice.paid","created":100.0,"livemode":false}"#;
        let (state, backend) = test_state(Some("secret"), None, 123_000);
        let signature = sign("secret", "123", float_event);
        let (status, _) = body_of(block_on(
            state.webhook(&headers(Some(&signature)), float_event.as_bytes()),
        ));
        assert_eq!(status, StatusCode::OK);
        assert_eq!(backend.enqueued.lock().unwrap()[0].created, 100);

        // Malformed JSON after a valid signature: rejected, never enqueued.
        let (state, backend) = test_state(Some("secret"), None, 123_000);
        let signature = sign("secret", "123", "{nope");
        let (status, body) = body_of(block_on(
            state.webhook(&headers(Some(&signature)), b"{nope"),
        ));
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::BAD_REQUEST, INVALID_EVENT_BODY)
        );
        assert!(backend.enqueued.lock().unwrap().is_empty());
    }

    #[test]
    fn webhook_body_limit_is_256000_before_signature() {
        let (state, backend) = test_state(Some("secret"), None, 123_000);
        let oversized = vec![b'x'; BODY_LIMIT + 1];
        let (status, body) = body_of(block_on(state.webhook(&headers(None), &oversized)));
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::PAYLOAD_TOO_LARGE, EVENT_TOO_LARGE_BODY)
        );
        assert!(backend.enqueued.lock().unwrap().is_empty());
    }

    #[test]
    fn webhook_backend_failure_maps_by_failure_kind() {
        let backend = Arc::new(FakeBackend {
            enqueued: Mutex::new(Vec::new()),
            error: Some(BusinessError::new(
                FailureKind::Unavailable,
                "BETA_INBOX_UNAVAILABLE",
                "The beta inbox is unavailable.",
            )),
        });
        let state = BetaWebhookHttpState::new(BetaWebhookTarget {
            webhook_secret: Some("secret".into()),
            secret_key: None,
            clock: Arc::new(FixedClock(123_000)),
            backend,
        });
        let signature = sign("secret", "123", EVENT100);
        let (status, body) = body_of(block_on(
            state.webhook(&headers(Some(&signature)), EVENT100.as_bytes()),
        ));
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body,
            r#"{"error":{"code":"BETA_INBOX_UNAVAILABLE","message":"The beta inbox is unavailable."}}"#
        );
    }

    struct FakeApply {
        calls: Mutex<Vec<String>>,
        inbox_state: Option<String>,
        holding_id: Option<String>,
    }

    impl FakeApply {
        fn new(inbox_state: Option<&str>, holding_id: Option<&str>) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                inbox_state: inbox_state.map(str::to_owned),
                holding_id: holding_id.map(str::to_owned),
            }
        }
    }

    impl BetaLegacyApplyBackend for FakeApply {
        fn inbox_state<'a>(&'a self, event_id: &'a str) -> BetaWebhookFuture<'a, Option<String>> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(format!("inbox:{event_id}"));
                Ok(self.inbox_state.clone())
            })
        }

        fn legacy_customer<'a>(
            &'a self,
            customer_id: &'a str,
        ) -> BetaWebhookFuture<'a, Option<String>> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("customer:{customer_id}"));
                Ok(self.holding_id.clone())
            })
        }

        fn ignore_event<'a>(&'a self, event_id: &'a str, now_ms: i64) -> BetaWebhookFuture<'a, ()> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("ignore:{event_id}:{now_ms}"));
                Ok(())
            })
        }

        fn apply_event<'a>(&'a self, facts: &'a BetaApplyFacts) -> BetaWebhookFuture<'a, ()> {
            Box::pin(async move {
                let current = facts
                    .current
                    .as_ref()
                    .map(|subscription| subscription.id.as_str())
                    .unwrap_or("none");
                self.calls.lock().unwrap().push(format!(
                    "apply:{}:{}:{current}:{}:{}:{}",
                    facts.event_id,
                    facts.event_created,
                    facts.holding_id,
                    facts.updated_at,
                    facts.applied_at,
                ));
                Ok(())
            })
        }
    }

    struct FakeRetriever {
        subscriptions: Vec<BetaSubscription>,
        paths: Mutex<Vec<String>>,
    }

    impl BetaSubscriptionRetriever for FakeRetriever {
        fn retrieve<'a>(&'a self, path: &'a str) -> BetaWebhookFuture<'a, Vec<BetaSubscription>> {
            Box::pin(async move {
                self.paths.lock().unwrap().push(path.to_owned());
                Ok(self.subscriptions.clone())
            })
        }
    }

    fn subscription(id: &str, created: f64, livemode: bool) -> BetaSubscription {
        BetaSubscription {
            id: id.into(),
            livemode,
            created,
            status: "active".into(),
            current_period_end: Some(123.0),
        }
    }

    fn apply_event(raw: &str) -> BetaStripeEvent {
        parse_beta_stripe_event(raw, None).unwrap()
    }

    #[test]
    fn apply_skips_non_pending_inbox_rows_without_writes() {
        // Mirrors billing-owner-services.test.ts:43.
        let event = apply_event(
            r#"{"id":"event","type":"customer.subscription.updated","created":100,"livemode":false,"data":{"object":{"customer":"customer"}}}"#,
        );
        for inbox in [None, Some("applied"), Some("ignored")] {
            let backend = FakeApply::new(inbox, Some("holding"));
            let retriever = FakeRetriever {
                subscriptions: vec![],
                paths: Mutex::new(Vec::new()),
            };
            block_on(apply_legacy_stripe_event(
                &event,
                &backend,
                &retriever,
                &FixedClock(123_000),
            ))
            .unwrap();
            assert_eq!(backend.calls.lock().unwrap().as_slice(), ["inbox:event"]);
            assert!(retriever.paths.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn apply_ignores_irrelevant_or_unknown_customer_events() {
        // Irrelevant type: ignored even though the customer is known.
        let event = apply_event(
            r#"{"id":"evt_irrelevant","type":"invoice.created","created":100,"livemode":false,"data":{"object":{"customer":"cus_1"}}}"#,
        );
        let backend = FakeApply::new(Some("pending"), Some("holding"));
        let retriever = FakeRetriever {
            subscriptions: vec![],
            paths: Mutex::new(Vec::new()),
        };
        block_on(apply_legacy_stripe_event(
            &event,
            &backend,
            &retriever,
            &FixedClock(123_000),
        ))
        .unwrap();
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            [
                "inbox:evt_irrelevant",
                "customer:cus_1",
                "ignore:evt_irrelevant:123000"
            ]
        );
        assert!(retriever.paths.lock().unwrap().is_empty());

        // Relevant type without a legacy customer: ignored, no retrieval.
        let event = apply_event(
            r#"{"id":"evt_unknown","type":"customer.subscription.updated","created":100,"livemode":false,"data":{"object":{"customer":"cus_missing"}}}"#,
        );
        let backend = FakeApply::new(Some("pending"), None);
        block_on(apply_legacy_stripe_event(
            &event,
            &backend,
            &retriever,
            &FixedClock(123_000),
        ))
        .unwrap();
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            [
                "inbox:evt_unknown",
                "customer:cus_missing",
                "ignore:evt_unknown:123000"
            ]
        );
        assert!(retriever.paths.lock().unwrap().is_empty());

        // Non-string customer never reaches the customer lookup.
        let event = apply_event(
            r#"{"id":"evt_nocustomer","type":"invoice.paid","created":100,"livemode":false,"data":{"object":{"customer":42}}}"#,
        );
        let backend = FakeApply::new(Some("pending"), Some("holding"));
        block_on(apply_legacy_stripe_event(
            &event,
            &backend,
            &retriever,
            &FixedClock(123_000),
        ))
        .unwrap();
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            ["inbox:evt_nocustomer", "ignore:evt_nocustomer:123000"]
        );
    }

    #[test]
    fn apply_retrieves_and_applies_latest_test_subscription() {
        // Mirrors billing-owner-services.test.ts:44 plus the integration
        // inbox test (beta-auth-billing.test.ts:333): latest `created`
        // wins over the event payload snapshot.
        let event = apply_event(
            r#"{"id":"event","type":"customer.subscription.updated","created":100,"livemode":false,"data":{"object":{"customer":"cus a/b"}}}"#,
        );
        let backend = FakeApply::new(Some("pending"), Some("holding"));
        let retriever = FakeRetriever {
            subscriptions: vec![
                subscription("older", 1.0, false),
                subscription("current", 2.0, false),
                subscription("tied-later", 2.0, false),
            ],
            paths: Mutex::new(Vec::new()),
        };
        block_on(apply_legacy_stripe_event(
            &event,
            &backend,
            &retriever,
            &FixedClock(123_000),
        ))
        .unwrap();
        assert_eq!(
            retriever.paths.lock().unwrap().as_slice(),
            ["subscriptions?customer=cus%20a%2Fb&status=all&limit=10"]
        );
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            [
                "inbox:event",
                "customer:cus a/b",
                "apply:event:100:current:holding:123000:123000",
            ]
        );
    }

    #[test]
    fn apply_rejects_live_subscriptions_before_applying() {
        let event = apply_event(
            r#"{"id":"event","type":"customer.subscription.updated","created":100,"livemode":false,"data":{"object":{"customer":"customer"}}}"#,
        );
        let backend = FakeApply::new(Some("pending"), Some("holding"));
        let retriever = FakeRetriever {
            subscriptions: vec![
                subscription("test-sub", 2.0, false),
                subscription("live-sub", 3.0, true),
            ],
            paths: Mutex::new(Vec::new()),
        };
        let error = block_on(apply_legacy_stripe_event(
            &event,
            &backend,
            &retriever,
            &FixedClock(123_000),
        ))
        .unwrap_err();
        assert_eq!(error.code, "LIVE_SUBSCRIPTION_REJECTED");
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            ["inbox:event", "customer:customer"]
        );
    }

    #[test]
    fn apply_future_is_send_for_spawned_jobs_cycle() {
        fn assert_send<F: Future + Send>(_: &F) {}
        let event = apply_event(
            r#"{"id":"event","type":"customer.subscription.updated","created":100,"livemode":false,"data":{"object":{"customer":"customer"}}}"#,
        );
        let backend = FakeApply::new(Some("pending"), Some("holding"));
        let retriever = FakeRetriever {
            subscriptions: vec![],
            paths: Mutex::new(Vec::new()),
        };
        let clock: Arc<dyn Clock + Send + Sync> = Arc::new(FixedClock(123_000));
        let future = apply_legacy_stripe_event(&event, &backend, &retriever, clock.as_ref());
        assert_send(&future);
    }

    async fn serve_router(backend: Arc<FakeBackend>) -> std::net::SocketAddr {
        let router = beta_webhook_router(BetaWebhookTarget {
            webhook_secret: Some("secret".into()),
            secret_key: Some("sk_test_fixture".into()),
            clock: Arc::new(FixedClock(123_000)),
            backend,
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: String) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        (status, body)
    }

    #[tokio::test]
    async fn router_serves_webhook_and_rejects_edges() {
        let backend = Arc::new(FakeBackend::new());
        let addr = serve_router(backend.clone()).await;
        let signature = "t=123,v1=4094665bfe88ad9b93f2834a1a8a28c0a44d22171d9d7f009ca78094cb4e39bd";
        let post = |path: &str, signature: Option<&str>, body: &str| {
            let signature = signature.map_or_else(String::new, |value| {
                format!("Stripe-Signature: {value}\r\n")
            });
            format!(
                "POST {path} HTTP/1.1\r\nHost: admin.example.test\r\n{signature}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };

        let (status, body) = http_raw(
            addr,
            post("/api/v1/stripe/webhook", Some(signature), EVENT100),
        )
        .await;
        assert_eq!((status, body.as_str()), (200, RECEIVED_BODY));
        assert_eq!(backend.enqueued.lock().unwrap().len(), 1);

        let (status, body) = http_raw(addr, post("/api/v1/stripe/webhook", None, EVENT100)).await;
        assert_eq!((status, body.as_str()), (400, INVALID_SIGNATURE_BODY));

        let (status, body) = http_raw(
            addr,
            "GET /api/v1/stripe/webhook HTTP/1.1\r\nHost: admin.example.test\r\nConnection: close\r\n\r\n"
                .to_string(),
        )
        .await;
        assert_eq!((status, body.as_str()), (405, ""));

        let (status, body) = http_raw(
            addr,
            post("/api/v1/stripe/unknown", Some(signature), EVENT100),
        )
        .await;
        assert_eq!((status, body.as_str()), (404, ""));

        let oversized = "x".repeat(BODY_LIMIT + 1);
        let (status, body) = http_raw(
            addr,
            post("/api/v1/stripe/webhook", Some(signature), &oversized),
        )
        .await;
        assert_eq!((status, body.as_str()), (413, EVENT_TOO_LARGE_BODY));
        assert_eq!(backend.enqueued.lock().unwrap().len(), 1);
    }

    #[test]
    fn safe_integer_bounds_are_inclusive_and_overflow_free() {
        let cases = [
            ("-9223372036854775808", None),
            ("-9007199254740992", None),
            ("-9007199254740991", Some(-9_007_199_254_740_991)),
            ("9007199254740991", Some(9_007_199_254_740_991)),
            ("9007199254740992", None),
        ];
        for (raw, expected) in cases {
            let value: Value = serde_json::from_str(raw).unwrap();
            assert_eq!(safe_integer(&value), expected, "{raw}");
        }
    }

    #[test]
    fn signature_hex_bound_counts_unicode_scalars() {
        assert!(decode_lowercase_hex(&"a".repeat(64)).is_some());
        assert!(decode_lowercase_hex(&"ก".repeat(64)).is_none());
        assert!(decode_lowercase_hex(&"😀".repeat(64)).is_none());
        assert!(decode_lowercase_hex(&"a".repeat(63)).is_none());
        assert!(decode_lowercase_hex(&"ก".repeat(32)).is_none());
    }
}
