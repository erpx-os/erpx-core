//! Public provider ingress authenticates the exact raw body before owner I/O.
use crate::{
    adapters::stripe_webhook::{StripeWebhookSecret, verify_stripe_webhook},
    application::stripe::StripeFuture,
    domain::stripe::{MAX_WEBHOOK_BODY, VerifiedStripeEvent},
};
use erpx_platform_runtime_server::public::http_support::{
    IntoResponse, Json, Path, Request, Response, Router, State, StatusCode, body::to_bytes,
    routing::post,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use std::{collections::BTreeMap, sync::Arc};
pub trait PosStripeWebhookBackend: Send + Sync {
    fn accept<'a>(&'a self, event: &'a VerifiedStripeEvent) -> StripeFuture<'a, ()>;
}
pub struct PosStripeWebhookTarget {
    pub host: String,
    pub holding_slug: String,
    pub secret: Arc<StripeWebhookSecret>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub backend: Arc<dyn PosStripeWebhookBackend>,
}
struct WebhookState {
    targets: BTreeMap<(String, String), PosStripeWebhookTarget>,
}
fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "POS_STRIPE_SIGNATURE_INVALID",
        "The Stripe webhook could not be authenticated.",
    )
}
pub fn pos_stripe_webhook_router(
    targets: Vec<PosStripeWebhookTarget>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for t in targets {
        if t.host.is_empty()
            || !t
                .host
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
            || t.holding_slug.is_empty()
            || !t
                .holding_slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
        {
            return Err(invalid());
        }
        if map
            .insert((t.host.clone(), t.holding_slug.clone()), t)
            .is_some()
        {
            return Err(invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pos/stripe/webhook",
            post(webhook),
        )
        .with_state(Arc::new(WebhookState { targets: map })))
}
async fn webhook(
    State(state): State<Arc<WebhookState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let result = async {
        let unique = |name: &str| {
            let mut values = parts.headers.get_all(name).iter();
            let value = values
                .next()
                .ok_or_else(invalid)?
                .to_str()
                .map_err(|_| invalid())?;
            if values.next().is_some() {
                return Err(invalid());
            }
            Ok(value)
        };
        let host = unique("host")?;
        let signature = unique("stripe-signature")?.to_owned();
        let target = state
            .targets
            .get(&(host.to_owned(), slug))
            .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
        let bytes = to_bytes(body, MAX_WEBHOOK_BODY)
            .await
            .map_err(|_| invalid())?;
        let event = verify_stripe_webhook(&target.secret, &signature, &bytes, target.clock.now())?;
        target.backend.accept(&event).await?;
        Ok::<(), BusinessError>(())
    }
    .await;
    let mut response = match result {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({"received":true}))).into_response(),
        Err(e) => {
            let status = match e.kind {
                FailureKind::Forbidden => StatusCode::FORBIDDEN,
                FailureKind::NotFound => StatusCode::NOT_FOUND,
                FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
                _ => StatusCode::SERVICE_UNAVAILABLE,
            };
            (
                status,
                Json(serde_json::json!({"error":{"code":e.code,"message":e.message}})),
            )
                .into_response()
        }
    };
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    response
}
