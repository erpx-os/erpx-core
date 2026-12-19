//! Host-routed top-level POS Stripe webhook ingress (`POST /api/pos/stripe/webhook`).
//!
//! Owner-local proof slice for the retained Next handler at
//! `modules/pos/ui/src/routes/api/pos/stripe/webhook/route.ts`. It mirrors the
//! TypeScript order exactly: bounded raw-body capture (1,000,000 bytes, the TS
//! `PAYLOAD_TOO_LARGE` limit), host-to-holding resolution, the native-holding
//! (`h004`) short-circuit, HMAC-SHA256 signature verification with mode
//! binding, control-plane account routing, holding-mismatch rejection, then
//! handoff to the owner backend. Composition supplies the registry-backed
//! resolver, configured secrets, account-route lookup and backend; nothing
//! here mounts a gateway route or opens a holding database.
use crate::{
    adapters::stripe_webhook::{StripeWebhookSecret, verify_stripe_webhook_with_limit},
    application::stripe::StripeFuture,
    domain::stripe::{StripeMode, VerifiedStripeEvent},
};
use erpx_platform_runtime_server::public::http_support::{
    IntoResponse, Json, Request, Response, Router, State, StatusCode, body::to_bytes,
    routing::post,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, TimestampMillis};
use std::{collections::BTreeMap, sync::Arc};

/// TS parity: `route.ts` rejects `raw.length > 1000000` with 413 before any
/// verification. TS counts UTF-16 code units of the decoded text; this port
/// counts captured bytes, which is stricter for non-ASCII bodies.
pub const MAX_HOST_WEBHOOK_BODY: usize = 1_000_000;
/// Exact retained Next path. The holding-scoped native path
/// `/api/v1/holdings/{holding_slug}/pos/stripe/webhook` stays in `stripe_http`.
pub const HOST_WEBHOOK_PATH: &str = "/api/pos/stripe/webhook";
/// TS `posStripeWebhook` short-circuits this holding to the native provider
/// endpoint with 503, both from the resolved host and from the control route.
const NATIVE_PROVIDER_HOLDING_ID: &str = "h004";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HoldingHostResolution {
    pub holding_id: String,
    pub holding_slug: String,
}

/// Host-to-holding resolution port. Composition binds the operator registry
/// (TS `holdingHostForHost` exact-match semantics); this owner slice defines
/// only the port plus an exact-match table for tests and local wiring.
pub trait HoldingHostResolver: Send + Sync {
    fn resolve(&self, host: &str) -> Option<HoldingHostResolution>;
}

/// Exact-match resolver over caller-supplied `(host, holding_id, holding_slug)`
/// triples. Entries must already be canonical lowercase hosts without a port,
/// so lookup keeps TS semantics: uppercase, `host:port` and suffix lookalikes
/// never match.
pub struct ExactHoldingHostResolver {
    entries: BTreeMap<String, HoldingHostResolution>,
}

impl ExactHoldingHostResolver {
    pub fn new(entries: Vec<(&str, &str, &str)>) -> Option<Self> {
        let mut map = BTreeMap::new();
        for (host, holding_id, holding_slug) in entries {
            if host.is_empty()
                || host.chars().count() > 253
                || !host
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
                || holding_id.is_empty()
                || holding_id.chars().count() > 200
                || !holding_id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':'))
                || holding_slug.is_empty()
                || holding_slug.chars().count() > 200
                || !holding_slug
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            {
                return None;
            }
            let resolution = HoldingHostResolution {
                holding_id: holding_id.to_owned(),
                holding_slug: holding_slug.to_owned(),
            };
            if map.insert(host.to_owned(), resolution).is_some() {
                return None;
            }
        }
        Some(Self { entries: map })
    }
}

impl HoldingHostResolver for ExactHoldingHostResolver {
    fn resolve(&self, host: &str) -> Option<HoldingHostResolution> {
        self.entries.get(host).cloned()
    }
}

/// Control-plane binding of a connected account and mode to one holding and
/// company (TS `controlOne1`). `None` means the account is unbound and the
/// event is acknowledged as ignored.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StripeAccountRoute {
    pub holding_id: String,
    pub company_id: String,
}

pub trait StripeAccountRoutePort: Send + Sync {
    fn route<'a>(
        &'a self,
        account_id: &'a str,
        mode: StripeMode,
    ) -> StripeFuture<'a, Option<StripeAccountRoute>>;
}

/// Owner handoff after authentication, mode binding and holding checks pass.
/// The backend persists the event and enqueues durable POS work inside the
/// resolved holding; this slice never writes directly.
pub trait HostStripeWebhookBackend: Send + Sync {
    fn accept<'a>(
        &'a self,
        event: &'a VerifiedStripeEvent,
        route: &'a StripeAccountRoute,
    ) -> StripeFuture<'a, ()>;
}

/// Why dual-secret verification failed, mirroring the two TS rejections:
/// `POS_WEBHOOK_SIGNATURE` (no configured secret verifies the header) versus
/// `POS_WEBHOOK_MODE` (a secret verifies, but not the one for the event mode).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostVerifyError {
    Signature,
    Mode,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STRIPE_WEBHOOK_CONFIGURATION_INVALID",
        "Configure the POS Stripe webhook signing secret.",
    )
}

/// Test/live signing secrets for the host-routed endpoint. Either may be
/// absent (TS reads `POS_STRIPE_TEST_WEBHOOK_SECRET` /
/// `POS_STRIPE_LIVE_WEBHOOK_SECRET` independently); a present secret must be
/// a well-formed Stripe webhook secret or construction fails fast.
pub struct HostWebhookSecrets {
    test: Option<Arc<StripeWebhookSecret>>,
    live: Option<Arc<StripeWebhookSecret>>,
}

impl std::fmt::Debug for HostWebhookSecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HostWebhookSecrets([redacted])")
    }
}

impl HostWebhookSecrets {
    pub fn new(test: Option<String>, live: Option<String>) -> Result<Self, BusinessError> {
        let build = |value: Option<String>| -> Result<Option<Arc<StripeWebhookSecret>>, BusinessError> {
            match value {
                None => Ok(None),
                Some(v) => StripeWebhookSecret::new(v)
                    .map(|s| Some(Arc::new(s)))
                    .map_err(|_| configuration_invalid()),
            }
        };
        Ok(Self {
            test: build(test)?,
            live: build(live)?,
        })
    }

    /// TS order compressed: verify against any configured secret, parse, then
    /// require the matching-mode secret. `verify_stripe_webhook` is fused
    /// verify-plus-parse, so classification tries each secret and prefers a
    /// mode-matching success. A validly signed but malformed event therefore
    /// surfaces as `Signature` here (fail-closed), where TS would parse-error.
    pub fn verify(
        &self,
        signature: &str,
        body: &[u8],
        now: TimestampMillis,
    ) -> Result<VerifiedStripeEvent, HostVerifyError> {
        let mut mode_mismatch = false;
        for (secret_mode, configured) in [
            (StripeMode::Test, &self.test),
            (StripeMode::Live, &self.live),
        ] {
            let Some(secret) = configured else { continue };
            let Ok(event) =
                verify_stripe_webhook_with_limit(secret, signature, body, now, MAX_HOST_WEBHOOK_BODY)
            else {
                continue;
            };
            if event.mode() == secret_mode {
                return Ok(event);
            }
            mode_mismatch = true;
        }
        if mode_mismatch {
            return Err(HostVerifyError::Mode);
        }
        Err(HostVerifyError::Signature)
    }
}

pub struct HostStripeWebhookTarget {
    pub host_resolver: Arc<dyn HoldingHostResolver>,
    pub secrets: Arc<HostWebhookSecrets>,
    pub route_port: Arc<dyn StripeAccountRoutePort>,
    pub backend: Arc<dyn HostStripeWebhookBackend>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    /// Mirrors TS `holdingRoutingEnabled`: when false the host is ignored and
    /// no expected holding is enforced (control routing still applies).
    pub routing_enabled: bool,
}

enum Failure {
    PayloadTooLarge,
    Signature,
    Mode,
    HoldingMismatch,
    NativeRequired,
    Backend(BusinessError),
}

impl Failure {
    fn status_code(&self) -> (StatusCode, &'static str, &'static str) {
        match self {
            Self::PayloadTooLarge => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "PAYLOAD_TOO_LARGE",
                "Payload too large.",
            ),
            Self::Signature => (
                StatusCode::BAD_REQUEST,
                "POS_WEBHOOK_SIGNATURE",
                "Invalid signature",
            ),
            Self::Mode => (
                StatusCode::BAD_REQUEST,
                "POS_WEBHOOK_MODE",
                "Webhook signing mode mismatch",
            ),
            Self::HoldingMismatch => (
                StatusCode::NOT_FOUND,
                "POS_WEBHOOK_HOLDING_MISMATCH",
                "This account belongs to another Holding.",
            ),
            Self::NativeRequired => (
                StatusCode::SERVICE_UNAVAILABLE,
                "POS_NATIVE_PROVIDER_REQUIRED",
                "Use the native provider webhook endpoint",
            ),
            Self::Backend(error) => {
                let status = match error.kind {
                    FailureKind::Forbidden => StatusCode::FORBIDDEN,
                    FailureKind::NotFound => StatusCode::NOT_FOUND,
                    FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
                    FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
                    _ => StatusCode::SERVICE_UNAVAILABLE,
                };
                (status, error.code, error.message)
            }
        }
    }
}

fn respond_json(status: StatusCode, value: serde_json::Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    response
}

fn respond_failure(failure: Failure) -> Response {
    let (status, code, message) = failure.status_code();
    respond_json(
        status,
        serde_json::json!({"error": {"code": code, "message": message}}),
    )
}

pub fn pos_stripe_host_webhook_router(target: HostStripeWebhookTarget) -> Router {
    Router::new()
        .route(HOST_WEBHOOK_PATH, post(webhook))
        .with_state(Arc::new(target))
}

async fn webhook(
    State(target): State<Arc<HostStripeWebhookTarget>>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    // Raw-body capture first (TS order). `to_bytes` bounds the stream at the
    // TS limit, so an oversized chunked body is refused without buffering it
    // whole; any capture failure surfaces as the TS 413.
    let bytes = match to_bytes(body, MAX_HOST_WEBHOOK_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => return respond_failure(Failure::PayloadTooLarge),
    };
    let unique = |name: &str| -> Result<Option<String>, Failure> {
        let mut values = parts.headers.get_all(name).iter();
        let Some(value) = values.next() else {
            return Ok(None);
        };
        let value = value.to_str().map_err(|_| Failure::Signature)?;
        if values.next().is_some() {
            return Err(Failure::Signature);
        }
        Ok(Some(value.to_owned()))
    };
    let signature = match unique("stripe-signature") {
        Ok(Some(value)) => value,
        // TS passes an empty signature when the header is absent, which then
        // fails verification with the same 400.
        _ => return respond_failure(Failure::Signature),
    };
    let host = match unique("host") {
        Ok(value) => value,
        Err(failure) => return respond_failure(failure),
    };
    let expected_holding_id = if target.routing_enabled {
        host.and_then(|h| target.host_resolver.resolve(&h))
            .map(|r| r.holding_id)
    } else {
        None
    };
    // TS checks the host-resolved native holding before signature verification.
    if expected_holding_id.as_deref() == Some(NATIVE_PROVIDER_HOLDING_ID) {
        return respond_failure(Failure::NativeRequired);
    }
    let event = match target
        .secrets
        .verify(&signature, &bytes, target.clock.now())
    {
        Ok(event) => event,
        Err(HostVerifyError::Signature) => return respond_failure(Failure::Signature),
        Err(HostVerifyError::Mode) => return respond_failure(Failure::Mode),
    };
    let route = match target
        .route_port
        .route(event.account_id(), event.mode())
        .await
    {
        Ok(route) => route,
        Err(error) => return respond_failure(Failure::Backend(error)),
    };
    let Some(route) = route else {
        return respond_json(
            StatusCode::OK,
            serde_json::json!({"received": true, "ignored": true}),
        );
    };
    if route.holding_id == NATIVE_PROVIDER_HOLDING_ID {
        return respond_failure(Failure::NativeRequired);
    }
    if let Some(expected) = &expected_holding_id
        && *expected != route.holding_id
    {
        return respond_failure(Failure::HoldingMismatch);
    }
    match target.backend.accept(&event, &route).await {
        Ok(()) => respond_json(StatusCode::OK, serde_json::json!({"received": true})),
        Err(error) => respond_failure(Failure::Backend(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::stripe::StripeMode;
    use erpx_platform_runtime_server::public::http_support::{
        body::Body, header, serde_json as axum_json,
    };
    use std::sync::Mutex;
    use tower::ServiceExt;

    const NOW_MS: i64 = 1_800_000_000_000;
    const NOW_S: i64 = 1_800_000_000;
    const TEST_SECRET: &str = "whsec_fixture_test_secret_01";
    const LIVE_SECRET: &str = "whsec_fixture_live_secret_01";
    const HOST: &str = "acme.example.test";
    const BODY_TEST: &[u8] = br#"{"id":"evt_FixtureTest1","object":"event","account":"acct_FixtureSandbox","livemode":false,"created":1800000000,"type":"checkout.session.completed","data":{"object":{"id":"cs_test_Fixture1"}}}"#;
    const BODY_LIVE: &[u8] = br#"{"id":"evt_FixtureLive1","object":"event","account":"acct_FixtureSandbox","livemode":true,"created":1800000000,"type":"payment_intent.succeeded","data":{"object":{"id":"pi_Fixture1"}}}"#;

    struct FixedClock(i64);
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    fn sign(secret: &str, body: &[u8], timestamp: i64) -> String {
        let mut signed = format!("{timestamp}.").into_bytes();
        signed.extend_from_slice(body);
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
        let sig = ring::hmac::sign(&key, &signed)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        format!("t={timestamp},v1={sig}")
    }

    #[derive(Default)]
    struct Recorder {
        routes: Mutex<Vec<(String, StripeMode)>>,
        accepted: Mutex<Vec<(String, String, String)>>,
    }

    struct FakeRoutePort {
        route: Option<StripeAccountRoute>,
        fail: bool,
        recorder: Arc<Recorder>,
    }
    impl StripeAccountRoutePort for FakeRoutePort {
        fn route<'a>(
            &'a self,
            account_id: &'a str,
            mode: StripeMode,
        ) -> StripeFuture<'a, Option<StripeAccountRoute>> {
            self.recorder
                .routes
                .lock()
                .unwrap()
                .push((account_id.to_owned(), mode));
            let route = self.route.clone();
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    return Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "POS_TEST_ROUTE_UNAVAILABLE",
                        "Route lookup unavailable.",
                    ));
                }
                Ok(route)
            })
        }
    }

    struct FakeBackend {
        fail: bool,
        recorder: Arc<Recorder>,
    }
    impl HostStripeWebhookBackend for FakeBackend {
        fn accept<'a>(
            &'a self,
            event: &'a VerifiedStripeEvent,
            route: &'a StripeAccountRoute,
        ) -> StripeFuture<'a, ()> {
            self.recorder.accepted.lock().unwrap().push((
                event.id().to_owned(),
                route.holding_id.clone(),
                route.company_id.clone(),
            ));
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "POS_TEST_BACKEND_CONFLICT",
                        "Backend refused the event.",
                    ));
                }
                Ok(())
            })
        }
    }

    fn secrets() -> Arc<HostWebhookSecrets> {
        Arc::new(
            HostWebhookSecrets::new(
                Some(TEST_SECRET.to_owned()),
                Some(LIVE_SECRET.to_owned()),
            )
            .unwrap(),
        )
    }

    fn resolver() -> Arc<ExactHoldingHostResolver> {
        Arc::new(ExactHoldingHostResolver::new(vec![
            (HOST, "h001", "acme"),
            ("northstar.example.test", "h002", "northstar"),
            ("ezze.example.test", "h004", "ezze"),
        ]).unwrap())
    }

    fn bound_route(holding_id: &str) -> StripeAccountRoute {
        StripeAccountRoute {
            holding_id: holding_id.to_owned(),
            company_id: "company-1".to_owned(),
        }
    }

    fn router(
        route: Option<StripeAccountRoute>,
        routing_enabled: bool,
        recorder: Arc<Recorder>,
    ) -> Router {
        pos_stripe_host_webhook_router(HostStripeWebhookTarget {
            host_resolver: resolver(),
            secrets: secrets(),
            route_port: Arc::new(FakeRoutePort {
                route,
                fail: false,
                recorder: recorder.clone(),
            }),
            backend: Arc::new(FakeBackend {
                fail: false,
                recorder,
            }),
            clock: Arc::new(FixedClock(NOW_MS)),
            routing_enabled,
        })
    }

    fn post(
        body: Vec<u8>,
        host: Option<&str>,
        signature: Option<String>,
    ) -> erpx_platform_runtime_server::public::http_support::Request {
        let mut builder = Request::builder()
            .method("POST")
            .uri(HOST_WEBHOOK_PATH);
        if let Some(host) = host {
            builder = builder.header(header::HOST, host);
        }
        if let Some(signature) = signature {
            builder = builder.header("stripe-signature", signature);
        }
        builder.body(Body::from(body)).unwrap()
    }

    async fn json_of(response: Response) -> (StatusCode, axum_json::Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        (
            status,
            axum_json::from_slice(&bytes).unwrap_or(axum_json::Value::Null),
        )
    }

    #[test]
    fn host_resolver_uses_exact_match_semantics() {
        let resolver = ExactHoldingHostResolver::new(vec![(HOST, "h001", "acme")]).unwrap();
        let hit = resolver.resolve(HOST).unwrap();
        assert_eq!(hit.holding_id, "h001");
        assert_eq!(hit.holding_slug, "acme");
        // TS `holdingHostForHost` is exact string equality: a port, different
        // case, or a suffix lookalike never resolves.
        for host in [
            "ACME.example.test",
            "acme.example.test:443",
            "acme.example.test.evil.test",
            "unknown.example.test",
            "",
        ] {
            assert!(resolver.resolve(host).is_none(), "host {host:?} must not resolve");
        }
        assert!(ExactHoldingHostResolver::new(vec![
            (HOST, "h001", "acme"),
            (HOST, "h002", "northstar"),
        ])
        .is_none());
        assert!(ExactHoldingHostResolver::new(vec![("ACME.example.test", "h001", "acme")]).is_none());
        assert!(ExactHoldingHostResolver::new(vec![("acme.example.test:443", "h001", "acme")]).is_none());
    }

    #[test]
    fn dual_secret_verify_binds_signature_to_event_mode() {
        let now = TimestampMillis::new(NOW_MS);
        let both = secrets();
        let proof = both
            .verify(&sign(TEST_SECRET, BODY_TEST, NOW_S), BODY_TEST, now)
            .unwrap();
        assert_eq!(proof.mode(), StripeMode::Test);
        assert_eq!(proof.account_id(), "acct_FixtureSandbox");
        let proof = both
            .verify(&sign(LIVE_SECRET, BODY_LIVE, NOW_S), BODY_LIVE, now)
            .unwrap();
        assert_eq!(proof.mode(), StripeMode::Live);
        // Signed by the other mode's secret: TS `POS_WEBHOOK_MODE`.
        assert_eq!(
            both.verify(&sign(TEST_SECRET, BODY_LIVE, NOW_S), BODY_LIVE, now)
                .unwrap_err(),
            HostVerifyError::Mode
        );
        assert_eq!(
            both.verify(&sign(LIVE_SECRET, BODY_TEST, NOW_S), BODY_TEST, now)
                .unwrap_err(),
            HostVerifyError::Mode
        );
        // Unknown secret, tampered body and stale timestamp: TS signature 400.
        assert_eq!(
            both.verify(
                &sign("whsec_fixture_other_secret9", BODY_TEST, NOW_S),
                BODY_TEST,
                now
            )
            .unwrap_err(),
            HostVerifyError::Signature
        );
        let mut altered = BODY_TEST.to_vec();
        altered.push(b' ');
        assert_eq!(
            both.verify(&sign(TEST_SECRET, BODY_TEST, NOW_S), &altered, now)
                .unwrap_err(),
            HostVerifyError::Signature
        );
        assert_eq!(
            both.verify(&sign(TEST_SECRET, BODY_TEST, NOW_S - 301), BODY_TEST, now)
                .unwrap_err(),
            HostVerifyError::Signature
        );
        // Only the test secret configured: a live event signed by it is a mode
        // mismatch, mirroring TS when the live secret env var is absent.
        let test_only =
            HostWebhookSecrets::new(Some(TEST_SECRET.to_owned()), None).unwrap();
        assert_eq!(
            test_only
                .verify(&sign(TEST_SECRET, BODY_LIVE, NOW_S), BODY_LIVE, now)
                .unwrap_err(),
            HostVerifyError::Mode
        );
        let unconfigured = HostWebhookSecrets::new(None, None).unwrap();
        assert_eq!(
            unconfigured
                .verify(&sign(TEST_SECRET, BODY_TEST, NOW_S), BODY_TEST, now)
                .unwrap_err(),
            HostVerifyError::Signature
        );
        assert!(HostWebhookSecrets::new(Some("not-a-stripe-secret".into()), None).is_err());
    }

    #[tokio::test]
    async fn http_happy_path_verifies_then_routes_by_account_and_mode() {
        let recorder = Arc::new(Recorder::default());
        let app = router(Some(bound_route("h001")), true, recorder.clone());
        let response = app
            .oneshot(post(
                BODY_TEST.to_vec(),
                Some(HOST),
                Some(sign(TEST_SECRET, BODY_TEST, NOW_S)),
            ))
            .await
            .unwrap();
        let (status, value) = json_of(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value, axum_json::json!({"received": true}));
        assert_eq!(
            recorder.routes.lock().unwrap().as_slice(),
            [("acct_FixtureSandbox".to_owned(), StripeMode::Test)]
        );
        assert_eq!(
            recorder.accepted.lock().unwrap().as_slice(),
            [(
                "evt_FixtureTest1".to_owned(),
                "h001".to_owned(),
                "company-1".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn http_unbound_account_is_acknowledged_as_ignored() {
        let recorder = Arc::new(Recorder::default());
        let app = router(None, true, recorder.clone());
        let response = app
            .oneshot(post(
                BODY_TEST.to_vec(),
                Some(HOST),
                Some(sign(TEST_SECRET, BODY_TEST, NOW_S)),
            ))
            .await
            .unwrap();
        let (status, value) = json_of(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value, axum_json::json!({"received": true, "ignored": true}));
        assert!(recorder.accepted.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn http_holding_mismatch_is_404_and_never_reaches_backend() {
        let recorder = Arc::new(Recorder::default());
        // Host resolves to h001; the control route binds the account to h002.
        let app = router(Some(bound_route("h002")), true, recorder.clone());
        let response = app
            .oneshot(post(
                BODY_TEST.to_vec(),
                Some(HOST),
                Some(sign(TEST_SECRET, BODY_TEST, NOW_S)),
            ))
            .await
            .unwrap();
        let (status, value) = json_of(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "POS_WEBHOOK_HOLDING_MISMATCH");
        assert!(recorder.accepted.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn http_native_holding_short_circuits_before_and_after_verification() {
        // Host-resolved h004: 503 even with a garbage signature (TS order).
        let recorder = Arc::new(Recorder::default());
        let app = router(Some(bound_route("h001")), true, recorder.clone());
        let response = app
            .oneshot(post(
                BODY_TEST.to_vec(),
                Some("ezze.example.test"),
                Some("t=1800000000,v1=bad".to_owned()),
            ))
            .await
            .unwrap();
        let (status, value) = json_of(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "POS_NATIVE_PROVIDER_REQUIRED");
        assert!(recorder.routes.lock().unwrap().is_empty());
        // Control-routed h004 with a valid signature: also 503, no backend.
        let recorder = Arc::new(Recorder::default());
        let app = router(Some(bound_route("h004")), true, recorder.clone());
        let response = app
            .oneshot(post(
                BODY_TEST.to_vec(),
                Some(HOST),
                Some(sign(TEST_SECRET, BODY_TEST, NOW_S)),
            ))
            .await
            .unwrap();
        let (status, value) = json_of(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "POS_NATIVE_PROVIDER_REQUIRED");
        assert!(recorder.accepted.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn http_signature_mode_and_header_failures_are_ts_400s() {
        let recorder = Arc::new(Recorder::default());
        let app = router(Some(bound_route("h001")), true, recorder.clone());
        // Wrong secret.
        let response = app
            .clone()
            .oneshot(post(
                BODY_TEST.to_vec(),
                Some(HOST),
                Some(sign("whsec_fixture_other_secret9", BODY_TEST, NOW_S)),
            ))
            .await
            .unwrap();
        let (status, value) = json_of(response).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(value["error"]["code"], "POS_WEBHOOK_SIGNATURE");
        // Test-signed live payload: mode mismatch.
        let response = app
            .clone()
            .oneshot(post(
                BODY_LIVE.to_vec(),
                Some(HOST),
                Some(sign(TEST_SECRET, BODY_LIVE, NOW_S)),
            ))
            .await
            .unwrap();
        let (status, value) = json_of(response).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(value["error"]["code"], "POS_WEBHOOK_MODE");
        // Missing signature header.
        let response = app
            .clone()
            .oneshot(post(BODY_TEST.to_vec(), Some(HOST), None))
            .await
            .unwrap();
        let (status, value) = json_of(response).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(value["error"]["code"], "POS_WEBHOOK_SIGNATURE");
        assert!(recorder.accepted.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn http_raw_body_limit_matches_ts_at_one_million_bytes() {
        let recorder = Arc::new(Recorder::default());
        let app = router(Some(bound_route("h001")), true, recorder.clone());
        // Validly signed event padded with trailing JSON whitespace to exactly
        // the TS limit must pass capture (the holding-scoped 256 KiB limit
        // would refuse it), proving this port uses the TS 1,000,000 limit.
        let mut padded = BODY_TEST.to_vec();
        padded.resize(MAX_HOST_WEBHOOK_BODY, b' ');
        assert_eq!(padded.len(), MAX_HOST_WEBHOOK_BODY);
        let response = app
            .clone()
            .oneshot(post(
                padded.clone(),
                Some(HOST),
                Some(sign(TEST_SECRET, &padded, NOW_S)),
            ))
            .await
            .unwrap();
        let (status, value) = json_of(response).await;
        assert_eq!(status, StatusCode::OK, "body at limit refused: {value}");
        assert_eq!(recorder.accepted.lock().unwrap().len(), 1);
        // One byte over the limit: 413 before signature or routing work.
        let mut oversized = BODY_TEST.to_vec();
        oversized.resize(MAX_HOST_WEBHOOK_BODY + 1, b' ');
        let routes_before = recorder.routes.lock().unwrap().len();
        let response = app
            .oneshot(post(
                oversized.clone(),
                Some(HOST),
                Some(sign(TEST_SECRET, &oversized, NOW_S)),
            ))
            .await
            .unwrap();
        let (status, value) = json_of(response).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(value["error"]["code"], "PAYLOAD_TOO_LARGE");
        assert_eq!(recorder.routes.lock().unwrap().len(), routes_before);
    }

    #[tokio::test]
    async fn http_unknown_host_and_disabled_routing_skip_expected_holding() {
        // Unknown host: TS passes no expected holding, so the control route
        // alone decides and the event is accepted.
        let recorder = Arc::new(Recorder::default());
        let app = router(Some(bound_route("h002")), true, recorder.clone());
        let response = app
            .oneshot(post(
                BODY_TEST.to_vec(),
                Some("unknown.example.test"),
                Some(sign(TEST_SECRET, BODY_TEST, NOW_S)),
            ))
            .await
            .unwrap();
        let (status, _) = json_of(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(recorder.accepted.lock().unwrap().len(), 1);
        // Routing disabled: even a known host imposes no expected holding.
        let recorder = Arc::new(Recorder::default());
        let app = router(Some(bound_route("h002")), false, recorder.clone());
        let response = app
            .oneshot(post(
                BODY_TEST.to_vec(),
                Some(HOST),
                Some(sign(TEST_SECRET, BODY_TEST, NOW_S)),
            ))
            .await
            .unwrap();
        let (status, _) = json_of(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(recorder.accepted.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn http_only_post_on_the_exact_path_exists() {
        let recorder = Arc::new(Recorder::default());
        let app = router(Some(bound_route("h001")), true, recorder);
        let get = Request::builder()
            .method("GET")
            .uri(HOST_WEBHOOK_PATH)
            .header(header::HOST, HOST)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(get).await.unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        let wrong_path = Request::builder()
            .method("POST")
            .uri("/api/pos/stripe/webhook/extra")
            .header(header::HOST, HOST)
            .body(Body::from(BODY_TEST.to_vec()))
            .unwrap();
        let response = app.oneshot(wrong_path).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
