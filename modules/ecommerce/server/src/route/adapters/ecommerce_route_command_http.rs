//! Native exact-path `POST /ecommerce` dispatch ingress.
//!
//! The retained TypeScript route classifies one POST body into the native
//! listing fence (create / retitle / review) and the retained branches
//! (channel create/review, cart create/line/abandon, checkout create and
//! checkout actions); this router owns that dispatch at the exact path by
//! reusing the three existing sub-path backends and their typed parsers.
//! Checkout creation and checkout actions carry only the TypeScript
//! schema facts, so their sales-order and fulfillment/return derivations
//! stay composition duties behind [`EcommerceRouteCommandHttpBackend`].
//! Session, scope, purchase admission and the serializable owner unit
//! remain composition duties behind those backends; this router never
//! mints an actor, reads a database or falls back to TypeScript.
use crate::cart::adapters::ecommerce_cart_http::{parse_abandon, parse_cart, parse_line};
use crate::http::adapters::ecommerce_http::{
    EcommerceCatalogHttpRequest, EcommerceChannelHttpRequest, EcommerceHttpBackend,
    EcommerceHttpResponse, EcommerceReviewHttpRequest, bounded, error_response, parse_channel,
    parse_review, unique_header, valid_command, valid_origin,
};
use crate::http::adapters::ecommerce_listing_http::{
    EcommerceListingChangeHttpRequest, EcommerceListingCreateHttpRequest,
    EcommerceListingHttpBackend, parse_change, parse_create,
};
use crate::cart::domain::cart::{AbandonCart, AddCartLine, CreateCart, valid_cart_identifier};
use crate::shared::domain::command::request_invalid;
use crate::route::domain::ecommerce_route_command::{EcommerceRouteCommand, ecommerce_route_command};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State, body::to_bytes, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type EcommerceRouteCommandHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<EcommerceHttpResponse, BusinessError>> + Send + 'a>>;

pub struct EcommerceRouteCheckoutCreateHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub cart_id: &'a str,
    pub expected_version: i64,
    pub order_date: &'a str,
    pub due_date: &'a str,
    pub headers: &'a HeaderMap,
}

/// Checkout action request. `body` is the stripped TypeScript
/// `actionSchema` subset (`action`, `expectedVersion`, `reason` plus the
/// optional action fields); composition derives the sales-order version,
/// fulfillment links or commerce return and then calls the existing cart
/// backend's typed checkout action.
pub struct EcommerceRouteCheckoutActionHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub checkout_id: &'a str,
    pub body: &'a Value,
    pub headers: &'a HeaderMap,
}

/// Composition-owned checkout derivation port: create the Commerce sales
/// order (and submit it) before the checkout write, and derive the
/// order/link/return facts checkout actions need. The router never
/// invents a sales order, order version, fulfillment link or return id.
pub trait EcommerceRouteCommandHttpBackend: Send + Sync {
    fn create_cart<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        command: CreateCart,
    ) -> EcommerceRouteCommandHttpFuture<'a>;

    fn add_cart_line<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        command: AddCartLine,
    ) -> EcommerceRouteCommandHttpFuture<'a>;

    fn abandon_cart<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        command: AbandonCart,
    ) -> EcommerceRouteCommandHttpFuture<'a>;

    fn create_checkout<'a>(
        &'a self,
        request: EcommerceRouteCheckoutCreateHttpRequest<'a>,
    ) -> EcommerceRouteCommandHttpFuture<'a>;

    fn checkout_action<'a>(
        &'a self,
        request: EcommerceRouteCheckoutActionHttpRequest<'a>,
    ) -> EcommerceRouteCommandHttpFuture<'a>;
}

/// Exact browser-origin target carrying the three existing Ecommerce
/// sub-path backends plus the checkout derivation port.
pub struct EcommerceRouteCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub company_id: String,
    pub channel_backend: Arc<dyn EcommerceHttpBackend>,
    pub listing_backend: Arc<dyn EcommerceListingHttpBackend>,
    pub route_backend: Arc<dyn EcommerceRouteCommandHttpBackend>,
}

pub struct EcommerceRouteCommandHttpState {
    targets: BTreeMap<(String, String, String), EcommerceRouteCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a EcommerceRouteCommandHttpTarget,
    host: &'a str,
    selection: Result<(), BusinessError>,
}

impl ParsedTarget<'_> {
    async fn require_selection(&self, headers: &HeaderMap) -> Result<(), BusinessError> {
        let Err(selection) = &self.selection else {
            return Ok(());
        };
        let selection = selection.clone();
        self.target
            .channel_backend
            .authenticate(EcommerceCatalogHttpRequest {
                host: self.host,
                holding_slug: &self.target.holding_slug,
                headers,
            })
            .await?;
        Err(selection)
    }
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

fn company_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_COMPANY_REQUIRED",
        "Select the Company before reading this Holding workspace.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_ROUTE_COMMAND_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn receipt_invalid(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ECOMMERCE_SOURCE_INVALID",
        message,
    )
}

fn stripped_bytes(body: &Value) -> Result<Vec<u8>, BusinessError> {
    serde_json::to_vec(body).map_err(|_| request_invalid())
}

fn cart_record_id(value: &str) -> Result<RecordId, BusinessError> {
    if !valid_cart_identifier(value) {
        return Err(request_invalid());
    }
    RecordId::new(value).map_err(|_| request_invalid())
}

fn checkout_record_id(value: &str) -> Result<RecordId, BusinessError> {
    if value.chars().any(char::is_whitespace) {
        return Err(request_invalid());
    }
    RecordId::new(value).map_err(|_| request_invalid())
}

fn finish(response: EcommerceHttpResponse, message: &'static str) -> Result<Value, BusinessError> {
    if !valid_command(&response.data) || !response.context.is_object() {
        return Err(receipt_invalid(message));
    }
    Ok(response.value())
}

impl EcommerceRouteCommandHttpState {
    pub fn new(targets: Vec<EcommerceRouteCommandHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || target.company_id.is_empty()
                || configured
                    .insert(
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.company_id.clone(),
                        ),
                        target,
                    )
                    .is_some()
            {
                return Err(configuration_invalid());
            }
        }
        if configured.is_empty() {
            return Err(configuration_invalid());
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let requested = unique_header(headers, "x-erpx-context-company")?;
        let mut candidates = self
            .targets
            .iter()
            .filter(|((h, slug, _), _)| h == host && slug == holding_slug);
        let Some((_, first)) = candidates.next() else {
            return Err(missing());
        };
        let (target, selection) = match requested {
            Some(company) => match self.targets.get(&(
                host.to_owned(),
                holding_slug.to_owned(),
                company.to_owned(),
            )) {
                Some(target) => (target, Ok(())),
                None => (first, Err(context_changed())),
            },
            None => {
                if candidates.next().is_some() {
                    (first, Err(company_required()))
                } else {
                    (first, Ok(()))
                }
            }
        };
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget {
            target,
            host,
            selection,
        })
    }

    fn content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
        let content_type = unique_header(headers, "content-type")?
            .ok_or_else(request_invalid)?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(request_invalid());
        }
        Ok(())
    }

    fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(command_key_required)?;
        CommandKey::new(key)
    }

    /// Exact POST handler used by the Router and owner tests.
    pub async fn dispatch(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        raw: &[u8],
    ) -> Response {
        match self.dispatch_inner(headers, holding_slug, query, raw).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn dispatch_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        raw: &[u8],
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let found = self.target(headers, holding_slug)?;
        if unique_header(headers, "origin")?.is_none()
            || unique_header(headers, "sec-fetch-site")?.is_some_and(|site| site != "same-origin")
        {
            return Err(origin_forbidden());
        }
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        if raw.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let value: Value = serde_json::from_slice(raw).map_err(|_| request_invalid())?;
        found.require_selection(headers).await?;
        let host = found.host;
        let slug = &found.target.holding_slug;
        let command = ecommerce_route_command(&value)?;
        if matches!(&command, EcommerceRouteCommand::CheckoutCreate { .. })
            && value.as_object().is_none_or(|object| object.len() != 5)
        {
            return Err(request_invalid());
        }
        match command {
            EcommerceRouteCommand::ListingCreate { body } => {
                let listing = parse_create(&stripped_bytes(&body)?, key)?;
                let validated = listing.validate()?;
                let response = found
                    .target
                    .listing_backend
                    .create_listing(EcommerceListingCreateHttpRequest {
                        host,
                        holding_slug: slug,
                        key: listing.key.as_str(),
                        channel_id: &validated.channel_id,
                        product_id: &validated.product_id,
                        title: &validated.title,
                        currency: &validated.currency,
                        price: &listing.price,
                        headers,
                    })
                    .await?;
                finish(
                    response,
                    "The Ecommerce listing receipt could not be read back.",
                )
            }
            EcommerceRouteCommand::ListingChange { listing_id, body } => {
                let listing_id = RecordId::new(listing_id).map_err(|_| request_invalid())?;
                let change = parse_change(&stripped_bytes(&body)?, key, listing_id)?;
                let validated = change.validate()?;
                let response = found
                    .target
                    .listing_backend
                    .change_listing(EcommerceListingChangeHttpRequest {
                        host,
                        holding_slug: slug,
                        key: change.key.as_str(),
                        id: &validated.id,
                        expected_version: validated.expected_version,
                        title: &validated.title,
                        headers,
                    })
                    .await?;
                finish(
                    response,
                    "The Ecommerce listing receipt could not be read back.",
                )
            }
            EcommerceRouteCommand::ListingReview { body } => {
                let review = parse_review(&stripped_bytes(&body)?, key)?;
                let response = found
                    .target
                    .channel_backend
                    .review(EcommerceReviewHttpRequest {
                        host,
                        holding_slug: slug,
                        key: review.key.as_str(),
                        kind: review.kind,
                        id: review.id.as_str(),
                        action: review.action,
                        expected_version: review.expected_version,
                        reason: &review.reason,
                        headers,
                    })
                    .await?;
                finish(
                    response,
                    "The Ecommerce review receipt could not be read back.",
                )
            }
            EcommerceRouteCommand::ChannelCreate { body } => {
                let (name, channel_type, configuration) = parse_channel(&stripped_bytes(&body)?)?;
                let response = found
                    .target
                    .channel_backend
                    .create_channel(EcommerceChannelHttpRequest {
                        host,
                        holding_slug: slug,
                        key: key.as_str(),
                        name: &name,
                        channel_type: &channel_type,
                        configuration: &configuration,
                        headers,
                    })
                    .await?;
                finish(
                    response,
                    "The Ecommerce channel receipt could not be read back.",
                )
            }
            EcommerceRouteCommand::ChannelReview { body } => {
                let review = parse_review(&stripped_bytes(&body)?, key)?;
                let response = found
                    .target
                    .channel_backend
                    .review(EcommerceReviewHttpRequest {
                        host,
                        holding_slug: slug,
                        key: review.key.as_str(),
                        kind: review.kind,
                        id: review.id.as_str(),
                        action: review.action,
                        expected_version: review.expected_version,
                        reason: &review.reason,
                        headers,
                    })
                    .await?;
                finish(
                    response,
                    "The Ecommerce review receipt could not be read back.",
                )
            }
            EcommerceRouteCommand::CartCreate { body } => {
                let cart = parse_cart(&stripped_bytes(&body)?, key)?;
                cart.validate()?;
                let response = found
                    .target
                    .route_backend
                    .create_cart(host, headers, cart)
                    .await?;
                finish(
                    response,
                    "The Ecommerce cart/checkout receipt could not be read back.",
                )
            }
            EcommerceRouteCommand::CartLine { cart_id, body } => {
                let cart_id = cart_record_id(cart_id)?;
                let command = parse_line(&stripped_bytes(&body)?, key, cart_id)?;
                command.validate()?;
                let response = found
                    .target
                    .route_backend
                    .add_cart_line(host, headers, command)
                    .await?;
                finish(
                    response,
                    "The Ecommerce cart/checkout receipt could not be read back.",
                )
            }
            EcommerceRouteCommand::CartAbandon { cart_id, body } => {
                let cart_id = cart_record_id(cart_id)?;
                let command = parse_abandon(&stripped_bytes(&body)?, key, cart_id)?;
                command.validate()?;
                let response = found
                    .target
                    .route_backend
                    .abandon_cart(host, headers, command)
                    .await?;
                finish(
                    response,
                    "The Ecommerce cart/checkout receipt could not be read back.",
                )
            }
            EcommerceRouteCommand::CheckoutCreate {
                cart_id,
                expected_version,
                order_date,
                due_date,
            } => {
                cart_record_id(cart_id)?;
                let response = found
                    .target
                    .route_backend
                    .create_checkout(EcommerceRouteCheckoutCreateHttpRequest {
                        host,
                        holding_slug: slug,
                        key: key.as_str(),
                        cart_id,
                        expected_version,
                        order_date,
                        due_date,
                        headers,
                    })
                    .await?;
                finish(
                    response,
                    "The Ecommerce cart/checkout receipt could not be read back.",
                )
            }
            EcommerceRouteCommand::CheckoutAction {
                checkout_id,
                body: action_body,
            } => {
                checkout_record_id(checkout_id)?;
                let response = found
                    .target
                    .route_backend
                    .checkout_action(EcommerceRouteCheckoutActionHttpRequest {
                        host,
                        holding_slug: slug,
                        key: key.as_str(),
                        checkout_id,
                        body: &action_body,
                        headers,
                    })
                    .await?;
                finish(
                    response,
                    "The Ecommerce cart/checkout receipt could not be read back.",
                )
            }
        }
    }
}

pub fn ecommerce_route_command_http_router(
    targets: Vec<EcommerceRouteCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/ecommerce",
            post(command_ecommerce_route),
        )
        .with_state(Arc::new(EcommerceRouteCommandHttpState::new(targets)?)))
}

async fn command_ecommerce_route(
    State(state): State<Arc<EcommerceRouteCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .dispatch(&parts.headers, &slug, parts.uri.query(), &body)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::adapters::ecommerce_http::{EcommerceCatalogHttpRequest, EcommerceHttpFuture};
    use erpx_platform_runtime_server::public::http_support::{HeaderValue, header, serve};
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
        unauthenticated: bool,
    }

    fn ok() -> EcommerceHttpFuture<'static, EcommerceHttpResponse> {
        Box::pin(async {
            Ok(EcommerceHttpResponse {
                data: json!({"id":"x-1","status":"open","version":2}),
                context: json!({}),
            })
        })
    }

    impl Probe {
        fn record(&self, label: String) {
            self.seen.lock().unwrap().push(label);
        }
    }

    impl EcommerceHttpBackend for Probe {
        fn catalog<'a>(
            &'a self,
            _request: EcommerceCatalogHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            self.record("catalog".into());
            if self.unauthenticated {
                return Box::pin(async {
                    Err(BusinessError::new(
                        FailureKind::Unauthenticated,
                        "UNAUTHENTICATED",
                        "Sign in before continuing.",
                    ))
                });
            }
            ok()
        }

        fn create_channel<'a>(
            &'a self,
            request: EcommerceChannelHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            self.record(format!(
                "channel-create:{}:{}",
                request.name, request.channel_type
            ));
            ok()
        }

        fn review<'a>(
            &'a self,
            request: EcommerceReviewHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            self.record(format!(
                "review:{}:{}:{}",
                request.kind.as_str(),
                request.id,
                request.action.as_str()
            ));
            ok()
        }
    }

    impl EcommerceListingHttpBackend for Probe {
        fn create_listing<'a>(
            &'a self,
            request: EcommerceListingCreateHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            self.record(format!(
                "listing-create:{}:{}:{}:{}",
                request.channel_id, request.product_id, request.currency, request.price
            ));
            ok()
        }

        fn change_listing<'a>(
            &'a self,
            request: EcommerceListingChangeHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            self.record(format!("listing-change:{}:{}", request.id, request.title));
            ok()
        }
    }

    impl EcommerceRouteCommandHttpBackend for Probe {
        fn create_cart<'a>(
            &'a self,
            _: &'a str,
            _: &'a HeaderMap,
            command: CreateCart,
        ) -> EcommerceRouteCommandHttpFuture<'a> {
            let request = command.validate().unwrap();
            self.record(format!(
                "cart-create:{}:{}:{}:{}",
                request.channel_id, request.party_id, request.warehouse_id, request.currency
            ));
            ok()
        }

        fn add_cart_line<'a>(
            &'a self,
            _: &'a str,
            _: &'a HeaderMap,
            command: AddCartLine,
        ) -> EcommerceRouteCommandHttpFuture<'a> {
            let request = command.validate().unwrap();
            self.record(format!(
                "cart-line:{}:{}:{}",
                request.cart_id, request.listing_id, request.quantity_milli
            ));
            ok()
        }

        fn abandon_cart<'a>(
            &'a self,
            _: &'a str,
            _: &'a HeaderMap,
            command: AbandonCart,
        ) -> EcommerceRouteCommandHttpFuture<'a> {
            let request = command.validate().unwrap();
            self.record(format!(
                "cart-abandon:{}:{}",
                request.cart_id, request.expected_version
            ));
            ok()
        }

        fn create_checkout<'a>(
            &'a self,
            request: EcommerceRouteCheckoutCreateHttpRequest<'a>,
        ) -> EcommerceRouteCommandHttpFuture<'a> {
            self.record(format!(
                "route-checkout-create:{}:{}:{}:{}",
                request.cart_id, request.expected_version, request.order_date, request.due_date
            ));
            Box::pin(async {
                Ok(EcommerceHttpResponse {
                    data: json!({"id":"x-1","status":"open","version":2}),
                    context: json!({}),
                })
            })
        }

        fn checkout_action<'a>(
            &'a self,
            request: EcommerceRouteCheckoutActionHttpRequest<'a>,
        ) -> EcommerceRouteCommandHttpFuture<'a> {
            self.record(format!(
                "route-checkout-action:{}:{}",
                request.checkout_id, request.body
            ));
            Box::pin(async {
                Ok(EcommerceHttpResponse {
                    data: json!({"id":"x-1","status":"open","version":2}),
                    context: json!({}),
                })
            })
        }
    }

    fn target(probe: Arc<Probe>) -> EcommerceRouteCommandHttpTarget {
        target_for(probe, "company-1")
    }

    fn target_for(probe: Arc<Probe>, company_id: &str) -> EcommerceRouteCommandHttpTarget {
        EcommerceRouteCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: company_id.into(),
            channel_backend: probe.clone(),
            listing_backend: probe.clone(),
            route_backend: probe,
        }
    }

    #[test]
    fn router_requires_exact_distinct_targets() {
        let probe = Arc::new(Probe::default());
        assert!(ecommerce_route_command_http_router(vec![target(probe.clone())]).is_ok());
        assert!(ecommerce_route_command_http_router(vec![]).is_err());
        assert!(
            ecommerce_route_command_http_router(vec![target(probe.clone()), target(probe)])
                .is_err()
        );
    }

    fn shop_state(companies: &[&str]) -> EcommerceRouteCommandHttpState {
        let probe = Arc::new(Probe::default());
        EcommerceRouteCommandHttpState::new(
            companies
                .iter()
                .map(|c| target_for(probe.clone(), c))
                .collect(),
        )
        .unwrap()
    }

    fn shop_headers(company: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("acme.example.test"));
        if let Some(company) = company {
            headers.insert(
                header::HeaderName::from_static("x-erpx-context-company"),
                HeaderValue::from_str(company).unwrap(),
            );
        }
        headers
    }

    fn shop_err(result: Result<ParsedTarget<'_>, BusinessError>) -> BusinessError {
        match result {
            Err(error) => error,
            Ok(_) => panic!("expected target selection error"),
        }
    }

    #[test]
    fn configuration_keys_by_exact_host_holding_company_triple() {
        let probe = Arc::new(Probe::default());
        assert!(ecommerce_route_command_http_router(vec![target(probe.clone())]).is_ok());
        assert!(
            ecommerce_route_command_http_router(vec![
                target_for(probe.clone(), "company-1"),
                target_for(probe.clone(), "company-2"),
            ])
            .is_ok()
        );
        assert!(
            ecommerce_route_command_http_router(vec![
                target_for(probe.clone(), "company-1"),
                target_for(probe.clone(), "company-1"),
            ])
            .is_err()
        );
        assert!(ecommerce_route_command_http_router(vec![target_for(probe, "")]).is_err());
    }

    #[test]
    fn selection_picks_exact_company_and_preserves_single_target() {
        let multi = shop_state(&["company-1", "company-2"]);
        let exact_headers = shop_headers(Some("company-2"));
        let exact = multi.target(&exact_headers, "acme").unwrap();
        assert_eq!(exact.target.company_id, "company-2");
        assert!(exact.selection.is_ok());
        let single = shop_state(&["company-1"]);
        let only_headers = shop_headers(None);
        let only = single.target(&only_headers, "acme").unwrap();
        assert_eq!(only.target.company_id, "company-1");
        assert!(only.selection.is_ok());
    }

    #[test]
    fn selection_defers_mismatch_or_ambiguity_to_fallback_target() {
        let multi = shop_state(&["company-1", "company-2"]);
        let ambiguous_headers = shop_headers(None);
        let ambiguous = multi.target(&ambiguous_headers, "acme").unwrap();
        assert_eq!(ambiguous.target.company_id, "company-1");
        let missing_company = ambiguous.selection.unwrap_err();
        assert_eq!(missing_company.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(missing_company.kind, FailureKind::Conflict);
        let forged_headers = shop_headers(Some("company-unknown"));
        let forged = multi.target(&forged_headers, "acme").unwrap();
        assert_eq!(forged.target.company_id, "company-1");
        let forged = forged.selection.unwrap_err();
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let single = shop_state(&["company-1"]);
        let mismatched_headers = shop_headers(Some("company-unknown"));
        let mismatched = single.target(&mismatched_headers, "acme").unwrap();
        assert_eq!(mismatched.target.company_id, "company-1");
        let mismatched = mismatched.selection.unwrap_err();
        assert_eq!(mismatched.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(mismatched.kind, FailureKind::Conflict);
        let mut duplicate = shop_headers(Some("company-1"));
        duplicate.append(
            header::HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-2"),
        );
        assert_eq!(
            shop_err(multi.target(&duplicate, "acme")).kind,
            FailureKind::InvalidInput
        );
        let mut wrong_host = shop_headers(Some("company-1"));
        wrong_host.insert(header::HOST, HeaderValue::from_static("unknown.example.test"));
        assert_eq!(shop_err(single.target(&wrong_host, "acme")).code, "NOT_FOUND");
        assert_eq!(
            shop_err(multi.target(&shop_headers(Some("company-1")), "unknown")).code,
            "NOT_FOUND"
        );
    }

    fn gate_state(unauthenticated: bool) -> (EcommerceRouteCommandHttpState, Arc<Probe>) {
        let probe = Arc::new(Probe {
            unauthenticated,
            ..Probe::default()
        });
        let state = EcommerceRouteCommandHttpState::new(vec![
            target_for(probe.clone(), "company-1"),
            target_for(probe.clone(), "company-2"),
        ])
        .unwrap();
        (state, probe)
    }

    fn gate_headers(company: Option<&str>) -> HeaderMap {
        let mut headers = shop_headers(company);
        headers.insert(header::ORIGIN, HeaderValue::from_static("https://acme.example.test"));
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(
            header::HeaderName::from_static("idempotency-key"),
            HeaderValue::from_static("key-one-1"),
        );
        headers
    }

    const GATE_BODY: &[u8] =
        br#"{"entity":"channel","name":"Web shop","channelType":"web","configuration":{}}"#;

    #[tokio::test]
    async fn cart_writes_never_dispatch_on_forged_or_ambiguous_company() {
        let (state, probe) = gate_state(true);
        for company in [Some("foreign-company"), None] {
            let mut headers = gate_headers(company);
            for (name, value) in [
                ("x-erpx-context-user", "forged-user"),
                ("x-erpx-context-permissions", "commerce.read,commerce.sales"),
                ("x-erpx-context-branch", "forged-branch"),
            ] {
                headers.insert(
                    header::HeaderName::from_static(name),
                    HeaderValue::from_static(value),
                );
            }
            for command in [
                r#"{"entity":"cart","channelId":"channel-1","partyId":"party-1","warehouseId":"warehouse-1","currency":"usd"}"#,
                r#"{"entity":"cart-line","cartId":"cart-1","expectedVersion":1,"listingId":"listing-1","listingVersion":1,"quantity":"2"}"#,
                r#"{"entity":"cart","id":"cart-1","action":"abandon","expectedVersion":2,"reason":"Customer cancelled"}"#,
            ] {
                let error = state
                    .dispatch_inner(&headers, "acme", None, command.as_bytes())
                    .await
                    .unwrap_err();
                assert_eq!(error.kind, FailureKind::Unauthenticated);
            }
        }
        assert_eq!(probe.seen.lock().unwrap().as_slice(), ["catalog"; 6]);
    }

    #[tokio::test]
    async fn checkout_requires_origin_and_rejects_client_order_identity() {
        let (state, probe) = gate_state(false);
        let mut headers = gate_headers(Some("company-1"));
        headers.remove(header::ORIGIN);
        let checkout = br#"{"entity":"checkout","cartId":"cart-1","expectedVersion":1,"orderDate":"2026-03-01","dueDate":"2026-03-05"}"#;
        assert_eq!(
            state
                .dispatch_inner(&headers, "acme", None, checkout)
                .await
                .unwrap_err()
                .code,
            "ORIGIN_FORBIDDEN"
        );
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://acme.example.test"),
        );
        let forged = br#"{"entity":"checkout","cartId":"cart-1","expectedVersion":1,"orderDate":"2026-03-01","dueDate":"2026-03-05","salesOrderId":"forged"}"#;
        assert!(
            state
                .dispatch_inner(&headers, "acme", None, forged)
                .await
                .is_err()
        );
        assert!(probe.seen.lock().unwrap().is_empty());
        assert!(
            state
                .dispatch_inner(&headers, "acme", None, checkout)
                .await
                .is_ok()
        );
        assert_eq!(probe.seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn unauthenticated_forged_or_ambiguous_selection_never_reveals_409() {
        let (state, probe) = gate_state(true);
        for company in [Some("company-unknown"), None] {
            let error = state
                .dispatch_inner(&gate_headers(company), "acme", None, GATE_BODY)
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::Unauthenticated);
            assert_ne!(error.code, "WORK_CONTEXT_CHANGED");
            assert_ne!(error.code, "WORK_COMPANY_REQUIRED");
        }
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            ["catalog", "catalog"]
        );
    }

    #[tokio::test]
    async fn authenticated_forged_or_ambiguous_selection_defers_then_conflicts() {
        let (state, probe) = gate_state(false);
        let forged = state
            .dispatch_inner(
                &gate_headers(Some("company-unknown")),
                "acme",
                None,
                GATE_BODY,
            )
            .await
            .unwrap_err();
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let ambiguous = state
            .dispatch_inner(&gate_headers(None), "acme", None, GATE_BODY)
            .await
            .unwrap_err();
        assert_eq!(ambiguous.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(ambiguous.kind, FailureKind::Conflict);
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            ["catalog", "catalog"]
        );
        let single_probe = Arc::new(Probe::default());
        let single = EcommerceRouteCommandHttpState::new(vec![target_for(
            single_probe.clone(),
            "company-1",
        )])
        .unwrap();
        let mismatched = single
            .dispatch_inner(
                &gate_headers(Some("company-unknown")),
                "acme",
                None,
                GATE_BODY,
            )
            .await
            .unwrap_err();
        assert_eq!(mismatched.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(mismatched.kind, FailureKind::Conflict);
        assert_eq!(single_probe.seen.lock().unwrap().as_slice(), ["catalog"]);
    }

    fn post(body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/ecommerce HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: key-one-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
    }

    async fn roundtrip(addr: std::net::SocketAddr, raw: String) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status line");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body)
    }

    #[tokio::test]
    async fn dispatch_reaches_each_existing_backend() {
        let probe = Arc::new(Probe::default());
        let router =
            ecommerce_route_command_http_router(vec![target(probe.clone())]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        for body in [
            r#"{"entity":"listing","channelId":"channel-1","productId":"product-1","title":"Valid title","currency":"usd","price":"12.50"}"#,
            r#"{"entity":"listing","id":"listing-1","expectedVersion":1,"title":"New title"}"#,
            r#"{"entity":"listing","id":"listing-1","action":"publish","expectedVersion":1,"reason":"Ready to sell"}"#,
            r#"{"entity":"channel","name":"Web shop","channelType":"web","configuration":{}}"#,
            r#"{"entity":"channel","id":"channel-1","action":"activate","expectedVersion":1,"reason":"Approved channel"}"#,
            r#"{"entity":"cart","channelId":"channel-1","partyId":"party-1","warehouseId":"warehouse-1","currency":"usd"}"#,
            r#"{"entity":"cart-line","cartId":"cart-1","expectedVersion":1,"listingId":"listing-1","listingVersion":1,"quantity":"2"}"#,
            r#"{"entity":"cart","id":"cart-1","action":"abandon","expectedVersion":2,"reason":"Customer cancelled"}"#,
            r#"{"entity":"checkout","cartId":"cart-1","expectedVersion":1,"orderDate":"2026-03-01","dueDate":"2026-03-05"}"#,
            r#"{"entity":"checkout","id":"checkout-1","action":"approve-order","expectedVersion":1,"reason":"Order approved","expiresAt":999}"#,
        ] {
            let (status, text) = roundtrip(addr, post(body)).await;
            assert_eq!(status, 200, "{body} -> {text}");
        }

        let no_key = "POST /api/v1/holdings/acme/ecommerce HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, text) = roundtrip(addr, no_key.to_owned()).await;
        assert_eq!(status, 422, "{text}");
        assert!(text.contains("COMMAND_KEY_REQUIRED"), "{text}");

        let (status, text) = roundtrip(
            addr,
            post(r#"{"entity":"listing","id":"listing-1","action":"archive","expectedVersion":1,"reason":"Nope"}"#),
        )
        .await;
        assert_eq!(status, 422, "{text}");
        assert!(
            text.contains("NATIVE_ECOMMERCE_LISTING_REQUEST_INVALID"),
            "{text}"
        );

        let (status, text) = roundtrip(addr, post(r#"{"entity":"mystery"}"#)).await;
        assert_eq!(status, 422, "{text}");
        assert!(text.contains("ECOMMERCE_ENTITY_REQUIRED"), "{text}");

        server.abort();
        let seen = probe.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 10, "{seen:?}");
        assert_eq!(seen[0], "listing-create:channel-1:product-1:USD:12.50");
        assert_eq!(seen[1], "listing-change:listing-1:New title");
        assert_eq!(seen[2], "review:listing:listing-1:publish");
        assert_eq!(seen[3], "channel-create:Web shop:web");
        assert_eq!(seen[4], "review:channel:channel-1:activate");
        assert_eq!(seen[5], "cart-create:channel-1:party-1:warehouse-1:USD");
        assert_eq!(seen[6], "cart-line:cart-1:listing-1:2000");
        assert_eq!(seen[7], "cart-abandon:cart-1:2");
        assert_eq!(
            seen[8],
            "route-checkout-create:cart-1:1:2026-03-01:2026-03-05"
        );
        assert!(
            seen[9].starts_with("route-checkout-action:checkout-1:"),
            "{seen:?}"
        );
        assert!(seen[9].contains("\"approve-order\""), "{seen:?}");
        assert!(!seen[9].contains("entity"), "{seen:?}");
    }

    #[tokio::test]
    async fn dispatch_denies_malformed_cart_ids_before_backend() {
        let probe = Arc::new(Probe::default());
        let router =
            ecommerce_route_command_http_router(vec![target(probe.clone())]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        for cart_id in ["bad id", "a/b", "..", "../cart-1", "a\\b", " cart-1"] {
            let line = json!({
                "entity": "cart-line",
                "cartId": cart_id,
                "expectedVersion": 1,
                "listingId": "listing-1",
                "listingVersion": 1,
                "quantity": "2"
            })
            .to_string();
            let (status, text) = roundtrip(addr, post(&line)).await;
            assert_eq!(status, 422, "{line} -> {text}");
            assert!(text.contains("ECOMMERCE_REQUEST_INVALID"), "{text}");
            let abandon = json!({
                "entity": "cart",
                "id": cart_id,
                "action": "abandon",
                "expectedVersion": 2,
                "reason": "Customer cancelled"
            })
            .to_string();
            let (status, text) = roundtrip(addr, post(&abandon)).await;
            assert_eq!(status, 422, "{abandon} -> {text}");
            assert!(text.contains("ECOMMERCE_REQUEST_INVALID"), "{text}");
            let checkout = json!({
                "entity": "checkout",
                "cartId": cart_id,
                "expectedVersion": 1,
                "orderDate": "2026-03-01",
                "dueDate": "2026-03-05"
            })
            .to_string();
            let (status, text) = roundtrip(addr, post(&checkout)).await;
            assert_eq!(status, 422, "{checkout} -> {text}");
            assert!(text.contains("ECOMMERCE_REQUEST_INVALID"), "{text}");
        }
        server.abort();
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn dispatch_denies_malformed_checkout_ids_before_backend() {
        let probe = Arc::new(Probe::default());
        let router =
            ecommerce_route_command_http_router(vec![target(probe.clone())]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let denied = vec![
            "".to_owned(),
            "   ".to_owned(),
            "bad id".to_owned(),
            " checkout-1".to_owned(),
            "checkout-1 ".to_owned(),
            format!("bad{}id", char::from_u32(9).unwrap()),
            format!("bad{}id", char::from_u32(1).unwrap()),
            "x".repeat(201),
        ];
        for checkout_id in &denied {
            let body = json!({
                "entity": "checkout",
                "id": checkout_id,
                "action": "approve-order",
                "expectedVersion": 1,
                "reason": "Order approved"
            })
            .to_string();
            let (status, text) = roundtrip(addr, post(&body)).await;
            assert_eq!(status, 422, "{body} -> {text}");
            assert!(text.contains("ECOMMERCE_REQUEST_INVALID"), "{text}");
        }
        assert!(probe.seen.lock().unwrap().is_empty());
        let backslash = format!("a{}b", char::from_u32(92).unwrap());
        let allowed = vec![backslash.clone(), "a/b".to_owned(), "..".to_owned()];
        for checkout_id in &allowed {
            let body = json!({
                "entity": "checkout",
                "id": checkout_id,
                "action": "approve-order",
                "expectedVersion": 1,
                "reason": "Order approved"
            })
            .to_string();
            let (status, text) = roundtrip(addr, post(&body)).await;
            assert_eq!(status, 200, "{body} -> {text}");
        }
        server.abort();
        let seen = probe.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 3, "{seen:?}");
        assert!(
            seen[0].starts_with(&format!("route-checkout-action:{backslash}:")),
            "{seen:?}"
        );
        assert!(seen[1].starts_with("route-checkout-action:a/b:"), "{seen:?}");
        assert!(seen[2].starts_with("route-checkout-action:..:"), "{seen:?}");
    }
}
