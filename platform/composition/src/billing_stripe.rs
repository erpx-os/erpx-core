use erpx_billing_server::public::approve_target::StripeCustomerPort;
use erpx_billing_server::public::jobs::{
    AddProviderLine, BillingJobProviderPort, BillingFuture as JobBillingFuture,
    CreateProviderInvoice, MaskedCard, ProviderFault, ProviderInvoiceSnapshot,
    SetupIntentSnapshot,
};
use erpx_billing_server::public::enroll::{LegacySubscriptionList, StripeLegacySubscriptionsPort};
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

fn rejected(code: &'static str) -> ProviderFault {
    ProviderFault::Rejected(port_error(code))
}

fn retry_fault() -> ProviderFault {
    rejected("STRIPE_RETRY_REQUIRED")
}

fn api_url(segments: &[&str]) -> Result<reqwest::Url, ProviderFault> {
    let mut url =
        reqwest::Url::parse("https://api.stripe.com/v1").map_err(|_| retry_fault())?;
    {
        let mut path = url.path_segments_mut().map_err(|_| retry_fault())?;
        for segment in segments {
            path.push(segment);
        }
    }
    Ok(url)
}

fn num_i64(value: &serde_json::Value) -> Option<i64> {
    if let Some(number) = value.as_i64() {
        return Some(number);
    }
    let number = value.as_f64()?;
    let integral = number.is_finite()
        && number.fract() == 0.0
        && number >= i64::MIN as f64
        && number <= i64::MAX as f64;
    if integral {
        Some(number as i64)
    } else {
        None
    }
}

fn stripe_url(
    value: Option<&serde_json::Value>,
    hosts: &[&str],
) -> Result<Option<String>, ProviderFault> {
    let Some(value) = value else {
        return Ok(None);
    };
    let Some(raw) = value.as_str() else {
        return Ok(None);
    };
    if raw.is_empty() || raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(rejected("INVALID_STRIPE_URL"));
    }
    let url = reqwest::Url::parse(raw).map_err(|_| rejected("INVALID_STRIPE_URL"))?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(rejected("INVALID_STRIPE_URL"));
    }
    match url.host_str() {
        Some(host) if hosts.contains(&host) => Ok(Some(raw.to_owned())),
        _ => Err(rejected("INVALID_STRIPE_URL")),
    }
}

fn metadata_matches(
    value: &serde_json::Value,
    invoice_id: &str,
    holding_id: &str,
) -> bool {
    let metadata = value.get("metadata");
    metadata
        .and_then(|metadata| metadata.get("erpx_invoice_id"))
        .and_then(serde_json::Value::as_str)
        == Some(invoice_id)
        && metadata
            .and_then(|metadata| metadata.get("holding_id"))
            .and_then(serde_json::Value::as_str)
            == Some(holding_id)
}

fn check_metadata(
    value: &serde_json::Value,
    invoice_id: &str,
    holding_id: &str,
) -> Result<(), ProviderFault> {
    if metadata_matches(value, invoice_id, holding_id) {
        Ok(())
    } else {
        Err(rejected("STRIPE_METADATA_MISMATCH"))
    }
}

fn ref_id(value: &serde_json::Value, key: &str) -> Option<String> {
    match value.get(key) {
        Some(serde_json::Value::String(id)) if !id.is_empty() => Some(id.clone()),
        Some(object @ serde_json::Value::Object(_)) => object
            .get("id")
            .and_then(serde_json::Value::as_str)
            .filter(|id| !id.is_empty())
            .map(ToOwned::to_owned),
        _ => None,
    }
}

fn invoice_snapshot(
    value: &serde_json::Value,
) -> Result<ProviderInvoiceSnapshot, ProviderFault> {
    Transport::reject_livemode(value).map_err(ProviderFault::from)?;
    let id = value
        .get("id")
        .and_then(serde_json::Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(retry_fault)?
        .to_owned();
    let status = value
        .get("status")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(retry_fault)?
        .to_owned();
    let payment_intent_status = match value.get("payment_intent") {
        Some(intent @ serde_json::Value::Object(_)) => {
            Transport::reject_livemode(intent).map_err(ProviderFault::from)?;
            intent
                .get("status")
                .and_then(serde_json::Value::as_str)
                .map(ToOwned::to_owned)
        }
        _ => None,
    };
    Ok(ProviderInvoiceSnapshot {
        id,
        status,
        total_satang: value.get("total").and_then(num_i64),
        test_object: value.get("livemode").and_then(serde_json::Value::as_bool) == Some(false),
        collection_method: value
            .get("collection_method")
            .and_then(serde_json::Value::as_str)
            .map(ToOwned::to_owned),
        auto_advance: value
            .get("auto_advance")
            .and_then(serde_json::Value::as_bool),
        hosted_invoice_url: stripe_url(value.get("hosted_invoice_url"), &["invoice.stripe.com"])?,
        invoice_pdf: stripe_url(
            value.get("invoice_pdf"),
            &["pay.stripe.com", "invoice.stripe.com"],
        )?,
        due_at: value
            .get("due_date")
            .and_then(num_i64)
            .and_then(|seconds| seconds.checked_mul(1000)),
        payment_intent_status,
    })
}

fn find_snapshot(
    value: &serde_json::Value,
    invoice_id: &str,
    holding_id: &str,
) -> Result<Option<ProviderInvoiceSnapshot>, ProviderFault> {
    Transport::reject_livemode(value).map_err(ProviderFault::from)?;
    let items = value
        .get("data")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(retry_fault)?;
    for item in items {
        if metadata_matches(item, invoice_id, holding_id) {
            return invoice_snapshot(item).map(Some);
        }
    }
    Ok(None)
}

fn page_has_more(value: &serde_json::Value) -> Result<bool, ProviderFault> {
    value
        .get("has_more")
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(retry_fault)
}

fn last_page_id(value: &serde_json::Value) -> Option<String> {
    value
        .get("data")?
        .as_array()?
        .last()?
        .get("id")?
        .as_str()
        .filter(|id| !id.is_empty())
        .map(ToOwned::to_owned)
}

fn masked_card(value: &serde_json::Value) -> Result<Option<MaskedCard>, ProviderFault> {
    Transport::reject_livemode(value).map_err(ProviderFault::from)?;
    let Some(card) = value.get("card") else {
        return Ok(None);
    };
    if card.is_null() {
        return Ok(None);
    }
    let id = value
        .get("id")
        .and_then(serde_json::Value::as_str)
        .filter(|id| !id.is_empty())
        .ok_or_else(retry_fault)?
        .to_owned();
    let brand = card
        .get("brand")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(retry_fault)?
        .to_owned();
    let last4 = card
        .get("last4")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(retry_fault)?
        .to_owned();
    let exp_month = card.get("exp_month").and_then(num_i64).ok_or_else(retry_fault)?;
    let exp_year = card.get("exp_year").and_then(num_i64).ok_or_else(retry_fault)?;
    Ok(Some(MaskedCard {
        id,
        brand,
        last4,
        exp_month,
        exp_year,
        test_object: value.get("livemode").and_then(serde_json::Value::as_bool) == Some(false),
    }))
}

fn setup_snapshot(value: &serde_json::Value) -> Result<SetupIntentSnapshot, ProviderFault> {
    Transport::reject_livemode(value).map_err(ProviderFault::from)?;
    let status = value
        .get("status")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(retry_fault)?
        .to_owned();
    Ok(SetupIntentSnapshot {
        customer_id: ref_id(value, "customer"),
        status,
        payment_method_id: ref_id(value, "payment_method"),
        test_object: value.get("livemode").and_then(serde_json::Value::as_bool) == Some(false),
    })
}

enum DefaultCard {
    Expanded(serde_json::Value),
    Id(String),
    List,
}

fn default_card_ref(customer: &serde_json::Value) -> DefaultCard {
    match customer
        .get("invoice_settings")
        .and_then(|settings| settings.get("default_payment_method"))
    {
        Some(value @ serde_json::Value::Object(_)) => DefaultCard::Expanded(value.clone()),
        Some(serde_json::Value::String(id)) if !id.is_empty() => {
            DefaultCard::Id(id.clone())
        }
        _ => DefaultCard::List,
    }
}

fn line_index(key: &str) -> Option<usize> {
    key.rsplit_once("-line-")?.1.parse().ok()
}

enum LineScan {
    Recorded,
    Exhausted,
    More(String, usize),
}

fn line_scan(
    value: &serde_json::Value,
    seen: usize,
    index: usize,
) -> Result<LineScan, ProviderFault> {
    Transport::reject_livemode(value).map_err(ProviderFault::from)?;
    let items = value
        .get("data")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(retry_fault)?;
    if seen.saturating_add(items.len()) > index {
        return Ok(LineScan::Recorded);
    }
    if !page_has_more(value)? {
        return Ok(LineScan::Exhausted);
    }
    let cursor = last_page_id(value).ok_or(ProviderFault::Unknown)?;
    Ok(LineScan::More(cursor, items.len()))
}

fn payment_fields(methods: &[String]) -> Vec<(String, String)> {
    methods
        .iter()
        .enumerate()
        .map(|(index, method)| {
            (
                format!("payment_settings[payment_method_types][{index}]"),
                method.clone(),
            )
        })
        .collect()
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
        if let Some(items) = value.get("data").and_then(serde_json::Value::as_array)
            && items.iter().any(|item| {
                item.get("livemode").and_then(serde_json::Value::as_bool) == Some(true)
            }) {
                return Err(port_error("LIVE_STRIPE_OBJECT_REJECTED"));
            }
        Ok(())
    }

    async fn create_customer(&self, holding_id: &str) -> Result<String, BusinessError> {
        let secret = self.secret("STRIPE_CUSTOMER_PORT_UNAVAILABLE")?;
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

    fn job_secret(&self) -> Result<String, ProviderFault> {
        self.secret("SANDBOX_REQUIRED").map_err(ProviderFault::from)
    }

    fn form_body(pairs: &[(String, String)]) -> Result<String, ProviderFault> {
        if pairs.is_empty() {
            return Ok(String::new());
        }
        let mut url =
            reqwest::Url::parse("https://api.stripe.com/v1/").map_err(|_| retry_fault())?;
        url.query_pairs_mut()
            .extend_pairs(pairs.iter().map(|(key, value)| (key.as_str(), value.as_str())));
        url.query()
            .map(ToOwned::to_owned)
            .ok_or_else(retry_fault)
    }

    async fn request(
        &self,
        url: reqwest::Url,
        fields: Option<Vec<(String, String)>>,
        key: Option<&str>,
    ) -> Result<serde_json::Value, ProviderFault> {
        let secret = self.job_secret()?;
        if let Some(key) = key
            && key.is_empty()
        {
            return Err(retry_fault());
        }
        let post = fields.is_some();
        let mut builder = self
            .client
            .request(
                if post {
                    reqwest::Method::POST
                } else {
                    reqwest::Method::GET
                },
                url,
            )
            .header(
                reqwest::header::AUTHORIZATION,
                Self::authorization(&secret).map_err(ProviderFault::from)?,
            )
            .header("Stripe-Version", STRIPE_VERSION);
        if let Some(key) = key {
            builder = builder.header("Idempotency-Key", key);
        }
        if let Some(fields) = fields {
            builder = builder
                .header(
                    reqwest::header::CONTENT_TYPE,
                    "application/x-www-form-urlencoded",
                )
                .body(Self::form_body(&fields)?);
        }
        let response = builder.send().await.map_err(|_| {
            if post {
                ProviderFault::Unknown
            } else {
                retry_fault()
            }
        })?;
        let status = response.status();
        if status.as_u16() == 401 {
            return Err(rejected("STRIPE_AUTHENTICATION_REQUIRED"));
        }
        if status.as_u16() == 403 {
            return Err(rejected("STRIPE_PERMISSION_REQUIRED"));
        }
        if !status.is_success() {
            return Err(if post && status.is_server_error() {
                ProviderFault::Unknown
            } else {
                retry_fault()
            });
        }
        let value: serde_json::Value = response.json().await.map_err(|_| {
            if post {
                ProviderFault::Unknown
            } else {
                retry_fault()
            }
        })?;
        Self::reject_livemode(&value).map_err(ProviderFault::from)?;
        Ok(value)
    }

    async fn get(
        &self,
        url: reqwest::Url,
    ) -> Result<serde_json::Value, ProviderFault> {
        self.request(url, None, None).await
    }

    async fn post(
        &self,
        url: reqwest::Url,
        fields: Vec<(String, String)>,
        key: &str,
    ) -> Result<serde_json::Value, ProviderFault> {
        self.request(url, Some(fields), Some(key)).await
    }

    async fn create_invoice_job(
        &self,
        request: &CreateProviderInvoice,
    ) -> Result<ProviderInvoiceSnapshot, ProviderFault> {
        let mut fields = vec![
            ("customer".to_owned(), request.customer_id.clone()),
            ("auto_advance".to_owned(), "false".to_owned()),
            (
                "collection_method".to_owned(),
                request.collection_method.clone(),
            ),
        ];
        if let Some(days) = request.days_until_due {
            fields.push(("days_until_due".to_owned(), days.to_string()));
        }
        fields.extend(payment_fields(&request.payment_method_types));
        fields.push((
            "metadata[erpx_invoice_id]".to_owned(),
            request.invoice_id.clone(),
        ));
        fields.push((
            "metadata[holding_id]".to_owned(),
            request.holding_id.clone(),
        ));
        fields.push(("description".to_owned(), request.description.clone()));
        fields.push((
            "pending_invoice_items_behavior".to_owned(),
            "exclude".to_owned(),
        ));
        let value = self
            .post(api_url(&["invoices"])?, fields, &request.key)
            .await?;
        check_metadata(&value, &request.invoice_id, &request.holding_id)?;
        invoice_snapshot(&value)
    }

    async fn add_line_job(
        &self,
        request: &AddProviderLine,
    ) -> Result<(), ProviderFault> {
        let fields = vec![
            ("customer".to_owned(), request.customer_id.clone()),
            ("invoice".to_owned(), request.stripe_invoice_id.clone()),
            ("currency".to_owned(), "thb".to_owned()),
            ("amount".to_owned(), request.amount_satang.to_string()),
            ("description".to_owned(), request.description.clone()),
            (
                "period[start]".to_owned(),
                request.service_start.div_euclid(1000).to_string(),
            ),
            (
                "period[end]".to_owned(),
                request.service_end.div_euclid(1000).to_string(),
            ),
        ];
        let value = self
            .post(api_url(&["invoiceitems"])?, fields, &request.key)
            .await?;
        if value.get("livemode").and_then(serde_json::Value::as_bool) != Some(false) {
            return Err(rejected("TEST_STRIPE_OBJECT_REQUIRED"));
        }
        Ok(())
    }

    async fn get_invoice_job(
        &self,
        stripe_invoice_id: &str,
    ) -> Result<ProviderInvoiceSnapshot, ProviderFault> {
        let mut url = api_url(&["invoices", stripe_invoice_id])?;
        url.query_pairs_mut()
            .extend_pairs([("expand[]", "payment_intent")]);
        invoice_snapshot(&self.get(url).await?)
    }

    async fn invoice_mutation(
        &self,
        stripe_invoice_id: &str,
        action: Option<&str>,
        fields: Vec<(String, String)>,
        key: &str,
    ) -> Result<(), ProviderFault> {
        let mut segments = vec!["invoices", stripe_invoice_id];
        if let Some(action) = action {
            segments.push(action);
        }
        self.post(api_url(&segments)?, fields, key).await?;
        Ok(())
    }

    async fn find_invoice_job(
        &self,
        invoice_id: &str,
        holding_id: &str,
    ) -> Result<Option<ProviderInvoiceSnapshot>, ProviderFault> {
        let mut after: Option<String> = None;
        loop {
            let mut url = api_url(&["invoices"])?;
            {
                let mut query = url.query_pairs_mut();
                query.append_pair("limit", "100");
                if let Some(after) = &after {
                    query.append_pair("starting_after", after);
                }
            }
            let value = self.get(url).await?;
            if let Some(snapshot) = find_snapshot(&value, invoice_id, holding_id)? {
                return Ok(Some(snapshot));
            }
            if !page_has_more(&value)? {
                return Ok(None);
            }
            let cursor = last_page_id(&value).ok_or(ProviderFault::Unknown)?;
            if after.as_deref() == Some(cursor.as_str()) {
                return Err(ProviderFault::Unknown);
            }
            after = Some(cursor);
        }
    }

    async fn line_recorded_job(
        &self,
        stripe_invoice_id: &str,
        key: &str,
    ) -> Result<bool, ProviderFault> {
        let Some(index) = line_index(key) else {
            return Err(ProviderFault::Unknown);
        };
        let mut seen: usize = 0;
        let mut after: Option<String> = None;
        loop {
            let mut url = api_url(&["invoices", stripe_invoice_id, "lines"])?;
            {
                let mut query = url.query_pairs_mut();
                query.append_pair("limit", "100");
                if let Some(after) = &after {
                    query.append_pair("starting_after", after);
                }
            }
            let value = self.get(url).await?;
            match line_scan(&value, seen, index)? {
                LineScan::Recorded => return Ok(true),
                LineScan::Exhausted => return Ok(false),
                LineScan::More(cursor, count) => {
                    if after.as_deref() == Some(cursor.as_str()) {
                        return Err(ProviderFault::Unknown);
                    }
                    seen = seen.saturating_add(count);
                    after = Some(cursor);
                }
            }
        }
    }

    async fn sent_job(
        &self,
        stripe_invoice_id: &str,
        key: &str,
    ) -> Result<bool, ProviderFault> {
        self.invoice_mutation(stripe_invoice_id, Some("send"), Vec::new(), key)
            .await?;
        Ok(true)
    }

    async fn setup_intent_job(
        &self,
        setup_id: &str,
    ) -> Result<SetupIntentSnapshot, ProviderFault> {
        setup_snapshot(&self.get(api_url(&["setup_intents", setup_id])?).await?)
    }

    async fn payment_method_card_job(
        &self,
        payment_method_id: &str,
    ) -> Result<Option<MaskedCard>, ProviderFault> {
        masked_card(&self.get(api_url(&["payment_methods", payment_method_id])?).await?)
    }

    async fn customer_default_card_job(
        &self,
        customer_id: &str,
    ) -> Result<Option<MaskedCard>, ProviderFault> {
        let mut url = api_url(&["customers", customer_id])?;
        url.query_pairs_mut()
            .extend_pairs([("expand[]", "invoice_settings.default_payment_method")]);
        match default_card_ref(&self.get(url).await?) {
            DefaultCard::Expanded(value) => masked_card(&value),
            DefaultCard::Id(id) => self.payment_method_card_job(&id).await,
            DefaultCard::List => {
                let mut url = api_url(&["payment_methods"])?;
                url.query_pairs_mut().extend_pairs([
                    ("customer", customer_id),
                    ("type", "card"),
                    ("limit", "1"),
                ]);
                let value = self.get(url).await?;
                Transport::reject_livemode(&value).map_err(ProviderFault::from)?;
                match value.get("data").and_then(serde_json::Value::as_array) {
                    Some(items) => match items.first() {
                        Some(item) => masked_card(item),
                        None => Ok(None),
                    },
                    None => Err(retry_fault()),
                }
            }
        }
    }
}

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

pub struct SandboxBillingJobProvider {
    transport: Transport,
}

impl SandboxBillingJobProvider {
    pub fn from_env() -> Result<Self, BusinessError> {
        Ok(Self {
            transport: Transport::from_env()?,
        })
    }
}

impl BillingJobProviderPort for SandboxBillingJobProvider {
    fn create_invoice<'a>(
        &'a self,
        request: &'a CreateProviderInvoice,
    ) -> JobBillingFuture<'a, ProviderInvoiceSnapshot, ProviderFault> {
        Box::pin(async move { self.transport.create_invoice_job(request).await })
    }

    fn add_line<'a>(
        &'a self,
        request: &'a AddProviderLine,
    ) -> JobBillingFuture<'a, (), ProviderFault> {
        Box::pin(async move { self.transport.add_line_job(request).await })
    }

    fn get_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
    ) -> JobBillingFuture<'a, ProviderInvoiceSnapshot, ProviderFault> {
        Box::pin(async move { self.transport.get_invoice_job(stripe_invoice_id).await })
    }

    fn configure_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        collection_method: &'a str,
        days_until_due: Option<i64>,
        payment_method_types: &'a [String],
        key: &'a str,
    ) -> JobBillingFuture<'a, (), ProviderFault> {
        Box::pin(async move {
            let mut fields = vec![(
                "collection_method".to_owned(),
                collection_method.to_owned(),
            )];
            if let Some(days) = days_until_due {
                fields.push(("days_until_due".to_owned(), days.to_string()));
            }
            fields.extend(payment_fields(payment_method_types));
            fields.push(("auto_advance".to_owned(), "false".to_owned()));
            self.transport
                .invoice_mutation(stripe_invoice_id, None, fields, key)
                .await
        })
    }

    fn finalize_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> JobBillingFuture<'a, (), ProviderFault> {
        Box::pin(async move {
            self.transport
                .invoice_mutation(
                    stripe_invoice_id,
                    Some("finalize"),
                    vec![("auto_advance".to_owned(), "false".to_owned())],
                    key,
                )
                .await
        })
    }

    fn advance_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> JobBillingFuture<'a, (), ProviderFault> {
        Box::pin(async move {
            self.transport
                .invoice_mutation(
                    stripe_invoice_id,
                    None,
                    vec![("auto_advance".to_owned(), "true".to_owned())],
                    key,
                )
                .await
        })
    }

    fn send_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> JobBillingFuture<'a, (), ProviderFault> {
        Box::pin(async move {
            self.transport
                .invoice_mutation(stripe_invoice_id, Some("send"), Vec::new(), key)
                .await
        })
    }

    fn void_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> JobBillingFuture<'a, (), ProviderFault> {
        Box::pin(async move {
            self.transport
                .invoice_mutation(stripe_invoice_id, Some("void"), Vec::new(), key)
                .await
        })
    }

    fn pause_invoice<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> JobBillingFuture<'a, (), ProviderFault> {
        Box::pin(async move {
            self.transport
                .invoice_mutation(
                    stripe_invoice_id,
                    None,
                    vec![("auto_advance".to_owned(), "false".to_owned())],
                    key,
                )
                .await
        })
    }

    fn find_invoice_by_metadata<'a>(
        &'a self,
        invoice_id: &'a str,
        holding_id: &'a str,
    ) -> JobBillingFuture<'a, Option<ProviderInvoiceSnapshot>, ProviderFault> {
        Box::pin(async move { self.transport.find_invoice_job(invoice_id, holding_id).await })
    }

    fn invoice_line_recorded<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> JobBillingFuture<'a, bool, ProviderFault> {
        Box::pin(async move { self.transport.line_recorded_job(stripe_invoice_id, key).await })
    }

    fn invoice_sent<'a>(
        &'a self,
        stripe_invoice_id: &'a str,
        key: &'a str,
    ) -> JobBillingFuture<'a, bool, ProviderFault> {
        Box::pin(async move { self.transport.sent_job(stripe_invoice_id, key).await })
    }

    fn setup_intent<'a>(
        &'a self,
        setup_id: &'a str,
    ) -> JobBillingFuture<'a, SetupIntentSnapshot, ProviderFault> {
        Box::pin(async move { self.transport.setup_intent_job(setup_id).await })
    }

    fn payment_method_card<'a>(
        &'a self,
        payment_method_id: &'a str,
    ) -> JobBillingFuture<'a, Option<MaskedCard>, ProviderFault> {
        Box::pin(async move { self.transport.payment_method_card_job(payment_method_id).await })
    }

    fn customer_default_card<'a>(
        &'a self,
        customer_id: &'a str,
    ) -> JobBillingFuture<'a, Option<MaskedCard>, ProviderFault> {
        Box::pin(async move { self.transport.customer_default_card_job(customer_id).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn code(error: &ProviderFault) -> &str {
        match error {
            ProviderFault::Rejected(error) => error.code,
            ProviderFault::Unknown => "UNKNOWN",
        }
    }

    fn invoice() -> serde_json::Value {
        json!({
            "id": "in_test_1",
            "status": "open",
            "total": 12345,
            "livemode": false,
            "collection_method": "send_invoice",
            "auto_advance": false,
            "hosted_invoice_url": "https://invoice.stripe.com/x",
            "invoice_pdf": "https://pay.stripe.com/x",
            "due_date": 1700000000,
            "payment_intent": {"id": "pi_test_1", "status": "requires_payment_method"},
            "metadata": {"erpx_invoice_id": "inv-1", "holding_id": "h001"}
        })
    }

    #[test]
    fn snapshot_parses_test_invoice() {
        let snapshot = invoice_snapshot(&invoice()).unwrap();
        assert_eq!(snapshot.id, "in_test_1");
        assert_eq!(snapshot.status, "open");
        assert_eq!(snapshot.total_satang, Some(12345));
        assert!(snapshot.test_object);
        assert_eq!(snapshot.due_at, Some(1700000000000));
        assert_eq!(
            snapshot.payment_intent_status.as_deref(),
            Some("requires_payment_method")
        );
        assert_eq!(
            snapshot.hosted_invoice_url.as_deref(),
            Some("https://invoice.stripe.com/x")
        );
    }

    #[test]
    fn snapshot_rejects_live_and_missing_livemode_is_not_test() {
        let mut live = invoice();
        live["livemode"] = json!(true);
        assert_eq!(
            code(&invoice_snapshot(&live).unwrap_err()),
            "LIVE_STRIPE_OBJECT_REJECTED"
        );
        let mut unmarked = invoice();
        unmarked.as_object_mut().unwrap().remove("livemode");
        assert!(!invoice_snapshot(&unmarked).unwrap().test_object);
    }

    #[test]
    fn snapshot_rejects_unsafe_urls() {
        for (field, url) in [
            ("hosted_invoice_url", "http://invoice.stripe.com/x"),
            ("hosted_invoice_url", "https://evil.example/x"),
            ("hosted_invoice_url", "https://user@invoice.stripe.com/x"),
            ("invoice_pdf", "https://invoice.stripe.com.evil.example/x"),
        ] {
            let mut value = invoice();
            value[field] = json!(url);
            assert_eq!(
                code(&invoice_snapshot(&value).unwrap_err()),
                "INVALID_STRIPE_URL",
                "{field}={url}"
            );
        }
        let mut null_url = invoice();
        null_url["hosted_invoice_url"] = serde_json::Value::Null;
        assert_eq!(invoice_snapshot(&null_url).unwrap().hosted_invoice_url, None);
    }

    #[test]
    fn metadata_must_match_tenant_and_invoice() {
        assert!(check_metadata(&invoice(), "inv-1", "h001").is_ok());
        assert_eq!(
            code(&check_metadata(&invoice(), "inv-1", "h002").unwrap_err()),
            "STRIPE_METADATA_MISMATCH"
        );
        assert_eq!(
            code(&check_metadata(&invoice(), "inv-2", "h001").unwrap_err()),
            "STRIPE_METADATA_MISMATCH"
        );
    }

    #[test]
    fn find_snapshot_skips_other_tenants() {
        let mut other = invoice();
        other["id"] = json!("in_test_other");
        other["metadata"] = json!({"erpx_invoice_id": "inv-1", "holding_id": "h002"});
        let list = json!({"data": [other, invoice()], "has_more": false});
        assert_eq!(
            find_snapshot(&list, "inv-1", "h001").unwrap().unwrap().id,
            "in_test_1"
        );
        let only_other = json!({"data": [list["data"][0].clone()], "has_more": false});
        assert_eq!(find_snapshot(&only_other, "inv-1", "h001").unwrap(), None);
    }

    #[test]
    fn sandbox_gate_rejects_missing_and_live_keys() {
        let transport = |secret_key: Option<&str>| Transport {
            client: stripe_client().unwrap(),
            secret_key: secret_key.map(ToOwned::to_owned),
        };
        assert_eq!(code(&transport(None).job_secret().unwrap_err()), "SANDBOX_REQUIRED");
        assert_eq!(
            code(&transport(Some("sk_live_x")).job_secret().unwrap_err()),
            "SANDBOX_REQUIRED"
        );
        assert_eq!(
            transport(Some("sk_test_x")).job_secret().unwrap(),
            "sk_test_x"
        );
    }

    #[test]
    fn masked_card_parses_only_card_details() {
        let value = json!({
            "id": "pm_test_1",
            "livemode": false,
            "card": {"brand": "visa", "last4": "4242", "exp_month": 12, "exp_year": 2030}
        });
        let card = masked_card(&value).unwrap().unwrap();
        assert_eq!(card.id, "pm_test_1");
        assert_eq!(card.last4, "4242");
        assert!(card.test_object);
        assert_eq!(
            masked_card(&json!({"id": "pm_test_1", "livemode": false})).unwrap(),
            None
        );
        let mut broken = value;
        broken["card"]["brand"] = serde_json::Value::Null;
        assert_eq!(code(&masked_card(&broken).unwrap_err()), "STRIPE_RETRY_REQUIRED");
    }

    #[test]
    fn setup_snapshot_reads_string_and_expanded_refs() {
        let value = json!({
            "id": "seti_test_1",
            "status": "succeeded",
            "livemode": false,
            "customer": {"id": "cus_test_1"},
            "payment_method": "pm_test_1"
        });
        let setup = setup_snapshot(&value).unwrap();
        assert_eq!(setup.customer_id.as_deref(), Some("cus_test_1"));
        assert_eq!(setup.payment_method_id.as_deref(), Some("pm_test_1"));
        assert!(setup.test_object);
    }

    #[test]
    fn default_card_ref_covers_expanded_id_and_list() {
        let expanded = json!({
            "invoice_settings": {"default_payment_method": {"id": "pm_test_1"}}
        });
        assert!(matches!(default_card_ref(&expanded), DefaultCard::Expanded(_)));
        let by_id = json!({
            "invoice_settings": {"default_payment_method": "pm_test_1"}
        });
        assert!(matches!(default_card_ref(&by_id), DefaultCard::Id(id) if id == "pm_test_1"));
        assert!(matches!(
            default_card_ref(&json!({"invoice_settings": {}})),
            DefaultCard::List
        ));
    }

    #[test]
    fn find_pages_advance_from_last_id_until_exhausted() {
        let first = json!({
            "data": [{"id": "in_test_100", "metadata": {"erpx_invoice_id": "inv-2", "holding_id": "h001"}}],
            "has_more": true
        });
        assert!(page_has_more(&first).unwrap());
        assert_eq!(last_page_id(&first).as_deref(), Some("in_test_100"));
        assert_eq!(find_snapshot(&first, "inv-1", "h001").unwrap(), None);
        let second = json!({"data": [invoice()], "has_more": false});
        assert!(!page_has_more(&second).unwrap());
        assert_eq!(
            find_snapshot(&second, "inv-1", "h001").unwrap().unwrap().id,
            "in_test_1"
        );
        assert_eq!(
            code(&page_has_more(&json!({"data": []})).unwrap_err()),
            "STRIPE_RETRY_REQUIRED"
        );
        assert_eq!(last_page_id(&json!({"data": [], "has_more": true})), None);
    }

    #[test]
    fn line_pages_cover_key_index_across_pages() {
        assert_eq!(line_index("erpx-invoice-inv-1-line-2"), Some(2));
        assert_eq!(line_index("erpx-invoice-inv-line-1-line-3"), Some(3));
        assert_eq!(line_index("erpx-invoice-inv-1"), None);
        let first = json!({"data": [{"id": "il_1"}, {"id": "il_2"}], "has_more": true});
        assert!(matches!(line_scan(&first, 0, 1).unwrap(), LineScan::Recorded));
        assert!(matches!(
            line_scan(&first, 0, 5).unwrap(),
            LineScan::More(cursor, 2) if cursor.as_str() == "il_2"
        ));
        let second = json!({"data": [{"id": "il_3"}], "has_more": false});
        assert!(matches!(line_scan(&second, 2, 2).unwrap(), LineScan::Recorded));
        assert!(matches!(
            line_scan(&second, 2, 5).unwrap(),
            LineScan::Exhausted
        ));
        let empty_more = json!({"data": [], "has_more": true});
        assert!(matches!(
            line_scan(&empty_more, 0, 0),
            Err(ProviderFault::Unknown)
        ));
    }

    #[test]
    fn send_replay_targets_invoice_send_action() {
        let url = api_url(&["invoices", "in_test_1", "send"]).unwrap();
        assert_eq!(url.path(), "/v1/invoices/in_test_1/send");
        assert_eq!(api_url(&["invoices"]).unwrap().path(), "/v1/invoices");
        assert_eq!(api_url(&[]).unwrap().path(), "/v1");
        assert!(!api_url(&["invoices", "in_test_1", "send"]).unwrap().path().contains("//"));
    }

    #[test]
    fn form_body_encodes_stripe_field_names() {
        let body = Transport::form_body(&[
            ("metadata[holding_id]".to_owned(), "h 001".to_owned()),
            (
                "payment_settings[payment_method_types][0]".to_owned(),
                "card".to_owned(),
            ),
        ])
        .unwrap();
        assert_eq!(
            body,
            "metadata%5Bholding_id%5D=h+001&payment_settings%5Bpayment_method_types%5D%5B0%5D=card"
        );
        assert_eq!(Transport::form_body(&[]).unwrap(), "");
        assert_eq!(
            payment_fields(&["card".to_owned(), "promptpay".to_owned()]),
            vec![
                (
                    "payment_settings[payment_method_types][0]".to_owned(),
                    "card".to_owned()
                ),
                (
                    "payment_settings[payment_method_types][1]".to_owned(),
                    "promptpay".to_owned()
                ),
            ]
        );
    }
}
