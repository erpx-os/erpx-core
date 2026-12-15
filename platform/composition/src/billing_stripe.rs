//! Real Stripe Sandbox ports for the Billing `enroll` and `approve-target`
//! composition mounts.
//!
//! Mirrors the retained TS transport (`application/stripe.ts`): `sk_test_`
//! key gate, 15 s timeout, `Stripe-Version: 2025-02-24.acacia`, 401/403
//! mapped to typed repair-required 503s, every other failure to
//! `STRIPE_RETRY_REQUIRED`, and livemode objects rejected. A missing or
//! non-test key fails closed with the owner stub codes
//! (`STRIPE_CUSTOMER_PORT_UNAVAILABLE` /
//! `STRIPE_SUBSCRIPTIONS_PORT_UNAVAILABLE`) — never a fake success.
//! Secrets come from the platform pair (`STRIPE_SECRET_KEY`); the POS
//! `POS_STRIPE_*` pair is never consulted (same rule as `beta_webhook`).
//!
//! Deviation from the TS `customer()` mint: the TS form also sent the
//! actor email. `BillingActor` carries no email, so the mint sends only
//! `metadata[holding_id]`; the retained customer id and idempotency key
//! are identical.
use erpx_billing_server::public::approve_target::StripeCustomerPort;
use erpx_billing_server::public::enroll::{LegacySubscriptionList, StripeLegacySubscriptionsPort};
use erpx_billing_server::public::payment_command::{StripeCardCandidate, StripePaymentPort};
use erpx_billing_server::public::workspace::{BillingActor, BillingFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use std::{sync::Arc, time::Duration};

const STRIPE_VERSION: &str = "2025-02-24.acacia";

fn port_error(code: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        code,
        "The Billing Stripe operation is unavailable.",
    )
}

fn retry_required() -> BusinessError {
    port_error("STRIPE_RETRY_REQUIRED")
}

fn stripe_client() -> Result<reqwest::Client, BusinessError> {
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| port_error("STRIPE_RETRY_REQUIRED"))?
    .with_root_certificates(rustls::RootCertStore::from_iter(
        webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
    ))
    .with_no_client_auth();
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .referer(false)
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(5))
        .pool_max_idle_per_host(2)
        .build()
        .map_err(|_| port_error("STRIPE_RETRY_REQUIRED"))
}

struct Transport {
    client: reqwest::Client,
    secret_key: Option<String>,
}

impl Transport {
    fn from_env() -> Result<Self, BusinessError> {
        Ok(Self {
            client: stripe_client()?,
            secret_key: std::env::var("STRIPE_SECRET_KEY").ok(),
        })
    }

    fn secret(&self, missing_code: &'static str) -> Result<String, BusinessError> {
        self.secret_key
            .as_deref()
            .filter(|secret| secret.starts_with("sk_test_"))
            .map(ToOwned::to_owned)
            .ok_or_else(|| port_error(missing_code))
    }

    fn authorization(secret: &str) -> Result<reqwest::header::HeaderValue, BusinessError> {
        let mut authorization =
            reqwest::header::HeaderValue::from_str(&format!("Bearer {secret}"))
                .map_err(|_| retry_required())?;
        authorization.set_sensitive(true);
        Ok(authorization)
    }

    async fn json_response(
        response: reqwest::Response,
    ) -> Result<serde_json::Value, BusinessError> {
        let status = response.status();
        if status.as_u16() == 401 {
            return Err(port_error("STRIPE_AUTHENTICATION_REQUIRED"));
        }
        if status.as_u16() == 403 {
            return Err(port_error("STRIPE_PERMISSION_REQUIRED"));
        }
        if !status.is_success() {
            return Err(retry_required());
        }
        response.json().await.map_err(|_| retry_required())
    }

    fn reject_livemode(value: &serde_json::Value) -> Result<(), BusinessError> {
        if value.get("livemode").and_then(serde_json::Value::as_bool) == Some(true) {
            return Err(port_error("LIVE_STRIPE_OBJECT_REJECTED"));
        }
        if let Some(items) = value.get("data").and_then(serde_json::Value::as_array) {
            if items.iter().any(|item| {
                item.get("livemode").and_then(serde_json::Value::as_bool) == Some(true)
            }) {
                return Err(port_error("LIVE_STRIPE_OBJECT_REJECTED"));
            }
        }
        Ok(())
    }

    async fn create_customer(&self, holding_id: &str) -> Result<String, BusinessError> {
        let secret = self.secret("STRIPE_CUSTOMER_PORT_UNAVAILABLE")?;
        // Workspace reqwest has no `form` feature; POS stripe precedent:
        // encode pairs on a Url, then send the query string as the body.
        let mut url = reqwest::Url::parse("https://api.stripe.com/v1/customers")
            .map_err(|_| retry_required())?;
        url.query_pairs_mut()
            .extend_pairs([("metadata[holding_id]", holding_id)]);
        let form = url.query().ok_or_else(retry_required)?.to_owned();
        url.set_query(None);
        let response = self
            .client
            .post(url)
            .header(reqwest::header::AUTHORIZATION, Self::authorization(&secret)?)
            .header("Stripe-Version", STRIPE_VERSION)
            .header(
                "Idempotency-Key",
                format!("erpx-billing-customer-{holding_id}"),
            )
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(form)
            .send()
            .await
            .map_err(|_| retry_required())?;
        let value = Self::json_response(response).await?;
        Self::reject_livemode(&value)?;
        value
            .get("id")
            .and_then(serde_json::Value::as_str)
            .filter(|id| !id.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(retry_required)
    }

    async fn list_subscriptions(
        &self,
        customer_id: &str,
    ) -> Result<LegacySubscriptionList, BusinessError> {
        let secret = self.secret("STRIPE_SUBSCRIPTIONS_PORT_UNAVAILABLE")?;
        let mut url = reqwest::Url::parse("https://api.stripe.com/v1/subscriptions")
            .map_err(|_| retry_required())?;
        url.query_pairs_mut()
            .extend_pairs([("customer", customer_id), ("status", "all"), ("limit", "100")]);
        let response = self
            .client
            .get(url)
            .header(reqwest::header::AUTHORIZATION, Self::authorization(&secret)?)
            .header("Stripe-Version", STRIPE_VERSION)
            .send()
            .await
            .map_err(|_| retry_required())?;
        let value = Self::json_response(response).await?;
        Self::reject_livemode(&value)?;
        let has_more = value
            .get("has_more")
            .and_then(serde_json::Value::as_bool)
            .ok_or_else(retry_required)?;
        let items = value
            .get("data")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(retry_required)?;
        let mut statuses = Vec::with_capacity(items.len());
        for item in items {
            statuses.push(
                item.get("status")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(retry_required)?
                    .to_owned(),
            );
        }
        Ok(LegacySubscriptionList { has_more, statuses })
    }
    async fn post_form(
        &self,
        path: &str,
        pairs: &[(&str, &str)],
        key: &str,
    ) -> Result<serde_json::Value, BusinessError> {
        let secret = self.secret("STRIPE_PAYMENT_PORT_UNAVAILABLE")?;
        // Same encoding trick as `create_customer`: reqwest has no `form`
        // feature, so encode pairs on a Url and send the query as the body.
        let mut url = reqwest::Url::parse(&format!("https://api.stripe.com/v1/{path}"))
            .map_err(|_| retry_required())?;
        url.query_pairs_mut().extend_pairs(pairs.iter().copied());
        let form = url.query().ok_or_else(retry_required)?.to_owned();
        url.set_query(None);
        let response = self
            .client
            .post(url)
            .header(
                reqwest::header::AUTHORIZATION,
                Self::authorization(&secret)?,
            )
            .header("Stripe-Version", STRIPE_VERSION)
            .header("Idempotency-Key", key)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(form)
            .send()
            .await
            .map_err(|_| retry_required())?;
        let value = Self::json_response(response).await?;
        Self::reject_livemode(&value)?;
        Ok(value)
    }

    async fn session_url(
        &self,
        path: &str,
        pairs: &[(&str, &str)],
        key: &str,
    ) -> Result<Option<String>, BusinessError> {
        let value = self.post_form(path, pairs, key).await?;
        // Retained omitted-link case: no string `url` becomes `None`; the
        // owner domain owns the Stripe session-host allow-list judgement.
        Ok(value
            .get("url")
            .and_then(serde_json::Value::as_str)
            .map(ToOwned::to_owned))
    }

    async fn create_portal_session(
        &self,
        customer_id: &str,
        return_url: &str,
        key: &str,
    ) -> Result<Option<String>, BusinessError> {
        self.session_url(
            "billing_portal/sessions",
            &[("customer", customer_id), ("return_url", return_url)],
            key,
        )
        .await
    }

    async fn create_setup_session(
        &self,
        customer_id: &str,
        return_url: &str,
        holding_id: &str,
        key: &str,
    ) -> Result<Option<String>, BusinessError> {
        self.session_url(
            "checkout/sessions",
            &[
                ("customer", customer_id),
                ("mode", "setup"),
                ("currency", "thb"),
                ("payment_method_types[0]", "card"),
                ("success_url", return_url),
                ("cancel_url", return_url),
                ("setup_intent_data[metadata][holding_id]", holding_id),
            ],
            key,
        )
        .await
    }

    async fn first_card_payment_method(
        &self,
        customer_id: &str,
    ) -> Result<Option<StripeCardCandidate>, BusinessError> {
        let secret = self.secret("STRIPE_PAYMENT_PORT_UNAVAILABLE")?;
        let mut url = reqwest::Url::parse("https://api.stripe.com/v1/payment_methods")
            .map_err(|_| retry_required())?;
        url.query_pairs_mut().extend_pairs([
            ("customer", customer_id),
            ("type", "card"),
            ("limit", "1"),
        ]);
        let response = self
            .client
            .get(url)
            .header(
                reqwest::header::AUTHORIZATION,
                Self::authorization(&secret)?,
            )
            .header("Stripe-Version", STRIPE_VERSION)
            .send()
            .await
            .map_err(|_| retry_required())?;
        let value = Self::json_response(response).await?;
        Self::reject_livemode(&value)?;
        let Some(item) = value
            .get("data")
            .and_then(serde_json::Value::as_array)
            .and_then(|items| items.first())
        else {
            return Ok(None);
        };
        let card = item.get("card");
        let text = |field: &str| {
            card.and_then(|card| card.get(field))
                .and_then(serde_json::Value::as_str)
                .map(ToOwned::to_owned)
        };
        let number = |field: &str| {
            card.and_then(|card| card.get(field))
                .and_then(serde_json::Value::as_i64)
        };
        Ok(Some(StripeCardCandidate {
            id: item
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            livemode: item.get("livemode").and_then(serde_json::Value::as_bool),
            brand: text("brand"),
            last4: text("last4"),
            exp_month: number("exp_month"),
            exp_year: number("exp_year"),
        }))
    }

    async fn set_default_payment_method(
        &self,
        customer_id: &str,
        card_id: &str,
        key: &str,
    ) -> Result<(), BusinessError> {
        self.post_form(
            &format!("customers/{customer_id}"),
            &[("invoice_settings[default_payment_method]", card_id)],
            key,
        )
        .await?;
        Ok(())
    }

    async fn pause_invoice_auto_advance(
        &self,
        invoice_stripe_id: &str,
        key: &str,
    ) -> Result<(), BusinessError> {
        self.post_form(
            &format!("invoices/{invoice_stripe_id}"),
            &[("auto_advance", "false")],
            key,
        )
        .await?;
        Ok(())
    }
}

/// Stripe customer mint for `enroll` / `approve-target`: creates the
/// customer with `metadata[holding_id]` under the retained idempotency
/// key and returns its real id for owner retention.
pub struct CompositionStripeCustomer {
    transport: Transport,
}

impl CompositionStripeCustomer {
    pub fn from_env() -> Result<Self, BusinessError> {
        Ok(Self {
            transport: Transport::from_env()?,
        })
    }
}

impl StripeCustomerPort for CompositionStripeCustomer {
    type Error = BusinessError;

    fn ensure_customer<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        _actor: &'a BillingActor,
    ) -> BillingFuture<'a, String, Self::Error> {
        Box::pin(async move { self.transport.create_customer(holding.as_str()).await })
    }
}

/// Legacy subscription history for `enroll`: exact
/// `status=all&limit=100` projection, never an invented empty list.
pub struct CompositionStripeSubscriptions {
    transport: Transport,
}

impl CompositionStripeSubscriptions {
    pub fn from_env() -> Result<Self, BusinessError> {
        Ok(Self {
            transport: Transport::from_env()?,
        })
    }
}

impl StripeLegacySubscriptionsPort for CompositionStripeSubscriptions {
    type Error = BusinessError;

    fn legacy_subscriptions<'a>(
        &'a mut self,
        customer_id: &'a str,
    ) -> BillingFuture<'a, LegacySubscriptionList, Self::Error> {
        Box::pin(async move { self.transport.list_subscriptions(customer_id).await })
    }
}

/// Stripe payment operations for the native Billing payment-command
/// mount (`portal` / `setup` / `resolve-legacy` / `payment-mode`):
/// portal and setup session links, the first saved card, the customer
/// default payment method and the invoice auto-advance pause. Every
/// call goes through the shared sandbox transport above; a missing or
/// non-test key fails closed, never a fake success.
pub struct CompositionStripePayment {
    transport: Transport,
}

impl CompositionStripePayment {
    pub fn from_env() -> Result<Self, BusinessError> {
        Ok(Self {
            transport: Transport::from_env()?,
        })
    }
}

impl StripePaymentPort for CompositionStripePayment {
    type Error = BusinessError;

    fn create_portal_session<'a>(
        &'a mut self,
        customer_id: &'a str,
        return_url: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            self.transport
                .create_portal_session(customer_id, return_url, key)
                .await
        })
    }

    fn create_setup_session<'a>(
        &'a mut self,
        customer_id: &'a str,
        return_url: &'a str,
        holding: &'a HoldingId,
        key: &'a str,
    ) -> BillingFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            self.transport
                .create_setup_session(customer_id, return_url, holding.as_str(), key)
                .await
        })
    }

    fn first_card_payment_method<'a>(
        &'a mut self,
        customer_id: &'a str,
    ) -> BillingFuture<'a, Option<StripeCardCandidate>, Self::Error> {
        Box::pin(async move { self.transport.first_card_payment_method(customer_id).await })
    }

    fn set_default_payment_method<'a>(
        &'a mut self,
        customer_id: &'a str,
        card_id: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.transport
                .set_default_payment_method(customer_id, card_id, key)
                .await
        })
    }

    fn pause_invoice_auto_advance<'a>(
        &'a mut self,
        invoice_stripe_id: &'a str,
        key: &'a str,
    ) -> BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.transport
                .pause_invoice_auto_advance(invoice_stripe_id, key)
                .await
        })
    }
}
