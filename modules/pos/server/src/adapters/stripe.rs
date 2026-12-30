//! Bounded outbound Stripe API transport. No redirect, proxy, arbitrary host,
//! live secret, or raw provider error body is exposed through POS.
use crate::application::stripe::{
    StripeFuture, StripeHttpMethod, StripeProviderPort, StripeProviderRequest,
};
use crate::domain::stripe::{MAX_PROVIDER_BODY, STRIPE_API_VERSION, StripeMode, stripe_id};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use reqwest::{
    Client,
    header::{HeaderMap, HeaderValue},
};
use serde_json::Value;
use std::{sync::Arc, time::Duration};
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STRIPE_OUTCOME_UNKNOWN",
        "Stripe could not confirm the request. Retry the original payment attempt.",
    )
}
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "POS_STRIPE_REQUEST_INVALID",
        "The native Stripe request is invalid.",
    )
}
/// Verified result of a Connect OAuth code exchange.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StripeOAuthExchange {
    pub account_id: String,
    pub livemode: bool,
}
pub struct StripeApiClient {
    mode: StripeMode,
    client: Client,
    authorization: HeaderValue,
}
impl std::fmt::Debug for StripeApiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StripeApiClient([redacted])")
    }
}
impl StripeApiClient {
    pub fn test(secret: String) -> Result<Self, BusinessError> {
        Self::build(
            StripeMode::Test,
            "sk_test_",
            "POS_STRIPE_TEST_CONFIGURATION_REQUIRED",
            "Configure the Stripe POS sandbox credential.",
            secret,
        )
    }
    pub fn live(secret: String) -> Result<Self, BusinessError> {
        Self::build(
            StripeMode::Live,
            "sk_live_",
            "POS_STRIPE_LIVE_CONFIGURATION_REQUIRED",
            "Configure the Stripe POS live credential.",
            secret,
        )
    }
    fn build(
        mode: StripeMode,
        prefix: &str,
        code: &'static str,
        message: &'static str,
        secret: String,
    ) -> Result<Self, BusinessError> {
        if !secret.starts_with(prefix)
            || secret.chars().count() < 16
            || secret.chars().count() > 512
            || !secret
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(BusinessError::new(FailureKind::Unavailable, code, message));
        }
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| unavailable())?
        .with_root_certificates(rustls::RootCertStore::from_iter(
            webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
        ))
        .with_no_client_auth();
        let client = Client::builder()
            .tls_backend_preconfigured(tls)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .referer(false)
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(5))
            .pool_max_idle_per_host(2)
            .build()
            .map_err(|_| unavailable())?;
        let mut authorization =
            HeaderValue::from_str(&format!("Bearer {secret}")).map_err(|_| invalid())?;
        authorization.set_sensitive(true);
        Ok(Self {
            mode,
            client,
            authorization,
        })
    }
    /// Connect OAuth authorization-code exchange against the fixed
    /// `connect.stripe.com` host, using this client's credential.
    /// The returned `livemode` must match this client's mode.
    pub async fn exchange_oauth_code(
        &self,
        code: &str,
    ) -> Result<StripeOAuthExchange, BusinessError> {
        if code.is_empty()
            || code.chars().count() > 4096
            || code.bytes().any(|b| b <= 0x20 || b >= 0x7f)
        {
            return Err(invalid());
        }
        let oauth_failed = || {
            BusinessError::new(
                FailureKind::Conflict,
                "POS_OAUTH_FAILED",
                "Connection failed. Start again.",
            )
        };
        let mut headers = HeaderMap::new();
        headers.insert("authorization", self.authorization.clone());
        headers.insert("accept", HeaderValue::from_static("application/json"));
        headers.insert(
            "content-type",
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        let mut url = reqwest::Url::parse("https://connect.stripe.com/oauth/token")
            .map_err(|_| invalid())?;
        url.query_pairs_mut()
            .extend_pairs([("grant_type", "authorization_code"), ("code", code)]);
        let form = url.query().ok_or_else(invalid)?.to_owned();
        let mut response = self
            .client
            .post(url)
            .headers(headers)
            .body(form)
            .send()
            .await
            .map_err(|_| unavailable())?;
        let status = response.status();
        if response
            .content_length()
            .is_some_and(|n| n > MAX_PROVIDER_BODY as u64)
        {
            return Err(unavailable());
        }
        if !response
            .headers()
            .get("content-type")
            .and_then(|h| h.to_str().ok())
            .is_some_and(|v| v.split(';').next() == Some("application/json"))
        {
            return Err(unavailable());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
            if bytes.len() + chunk.len() > MAX_PROVIDER_BODY {
                return Err(unavailable());
            }
            bytes.extend_from_slice(&chunk);
        }
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
        if !status.is_success() {
            if status.is_server_error() || status.as_u16() == 429 {
                return Err(unavailable());
            }
            return Err(oauth_failed());
        }
        if !value.is_object() {
            return Err(unavailable());
        }
        let account_id = value
            .get("stripe_user_id")
            .and_then(Value::as_str)
            .filter(|v| stripe_id(v, "acct_"))
            .ok_or_else(oauth_failed)?;
        let livemode = value
            .get("livemode")
            .and_then(Value::as_bool)
            .ok_or_else(oauth_failed)?;
        if livemode != self.mode.live() {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "POS_STRIPE_MODE",
                "Account mode does not match",
            ));
        }
        Ok(StripeOAuthExchange {
            account_id: account_id.into(),
            livemode,
        })
    }
}
fn path_allowed(value: &str) -> bool {
    // Every variable path segment is a verified Stripe identifier. Query
    // strings and user-controlled URLs are absent from this provider protocol.
    match value.split('/').collect::<Vec<_>>().as_slice() {
        ["accounts"]
        | ["account_links"]
        | ["refunds"]
        | ["checkout", "sessions"]
        | ["billing_portal", "sessions"]
        | ["payment_intents"]
        | ["payment_methods"] => true,
        ["accounts", id] => stripe_id(id, "acct_"),
        ["accounts", id, "external_accounts"] => stripe_id(id, "acct_"),
        ["customers", id] => stripe_id(id, "cus_"),
        ["invoices", id] => stripe_id(id, "in_"),
        ["country_specs", country] => {
            country.chars().count() == 2 && country.bytes().all(|b| b.is_ascii_uppercase())
        }
        ["checkout", "sessions", id] => stripe_id(id, "cs_"),
        ["checkout", "sessions", id, "expire"] => stripe_id(id, "cs_"),
        ["refunds", id] => stripe_id(id, "re_"),
        ["payment_intents", id] => stripe_id(id, "pi_"),
        ["payment_intents", id, "cancel"] => stripe_id(id, "pi_"),
        ["charges", id] => stripe_id(id, "ch_"),
        ["payouts", id] => stripe_id(id, "po_"),
        ["disputes", id] => stripe_id(id, "dp_"),
        ["balance_transactions"] => true,
        ["balance_transactions", id] => stripe_id(id, "txn_"),
        ["events"] => true,
        ["events", id] => stripe_id(id, "evt_"),
        _ => false,
    }
}
impl StripeProviderPort for StripeApiClient {
    fn execute<'a>(&'a self, request: &'a StripeProviderRequest) -> StripeFuture<'a, Value> {
        Box::pin(async move {
            if request.mode != self.mode {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "POS_STRIPE_LIVE_DISABLED",
                    "Stripe account mode does not match the configured credential.",
                ));
            }
            if !path_allowed(&request.path)
                || request.form.len() > 100
                || request
                    .form
                    .iter()
                    .any(|(k, v)| k.is_empty() || k.chars().count() > 200 || v.chars().count() > 4096)
                || request
                    .account_id
                    .as_deref()
                    .is_some_and(|id| !stripe_id(id, "acct_"))
            {
                return Err(invalid());
            }
            if request.method == StripeHttpMethod::Get
                && request.idempotency_key.is_some()
            {
                return Err(invalid());
            }
            let mut headers = HeaderMap::new();
            headers.insert("authorization", self.authorization.clone());
            headers.insert(
                "stripe-version",
                HeaderValue::from_static(STRIPE_API_VERSION),
            );
            headers.insert("accept", HeaderValue::from_static("application/json"));
            if let Some(account) = &request.account_id {
                headers.insert(
                    "stripe-account",
                    HeaderValue::from_str(account).map_err(|_| invalid())?,
                );
            }
            if request.method == StripeHttpMethod::Post {
                let key = request
                    .idempotency_key
                    .as_deref()
                    .filter(|k| {
                        !k.is_empty()
                            && k.chars().count() <= 200
                            && k.bytes().all(|b| {
                                b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':' | b'.')
                            })
                    })
                    .ok_or_else(invalid)?;
                headers.insert(
                    "idempotency-key",
                    HeaderValue::from_str(key).map_err(|_| invalid())?,
                );
                headers.insert(
                    "content-type",
                    HeaderValue::from_static("application/x-www-form-urlencoded"),
                );
            }
            let mut url =
                reqwest::Url::parse(&format!("https://api.stripe.com/v1/{}", request.path))
                    .map_err(|_| invalid())?;
            let form = if request.form.is_empty() {
                String::new()
            } else {
                url.query_pairs_mut()
                    .extend_pairs(request.form.iter().map(|(k, v)| (k.as_str(), v.as_str())));
                let form = url.query().ok_or_else(invalid)?.to_owned();
                if request.method == StripeHttpMethod::Post {
                    url.set_query(None);
                }
                form
            };
            let provider_path = request.path.clone();
            let request = match request.method {
                StripeHttpMethod::Get => self.client.get(url),
                StripeHttpMethod::Post => self.client.post(url).body(form),
            }
            .headers(headers);
            let mut response = request.send().await.map_err(|_| unavailable())?;
            let status = response.status();
            if response
                .content_length()
                .is_some_and(|n| n > MAX_PROVIDER_BODY as u64)
            {
                return Err(unavailable());
            }
            if !response
                .headers()
                .get("content-type")
                .and_then(|h| h.to_str().ok())
                .is_some_and(|v| v.split(';').next() == Some("application/json"))
            {
                return Err(unavailable());
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
                if bytes.len() + chunk.len() > MAX_PROVIDER_BODY {
                    return Err(unavailable());
                }
                bytes.extend_from_slice(&chunk);
            }
            let value: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
            if !status.is_success() {
                // TS domain/stripe.ts:3: a 400 refunds rejection whose
                // provider message starts "Cannot send email." is the
                // restricted-instruction-email outcome the refund worker
                // may replay with a corrected recipient. Only the typed
                // code crosses this boundary, never the provider body.
                if provider_path == "refunds"
                    && status.as_u16() == 400
                    && value
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .is_some_and(|message| message.starts_with("Cannot send email."))
                {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "POS_PROVIDER_REFUND_EMAIL_RESTRICTED",
                        "Stripe rejected the refund instruction email. Review the recipient.",
                    ));
                }
                if value.pointer("/error/type").and_then(Value::as_str) == Some("idempotency_error")
                {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "POS_PROVIDER_LOOKUP_REQUIRED",
                        "The original provider request needs review before another attempt.",
                    ));
                }
                if status.is_server_error() || status.as_u16() == 429 {
                    return Err(unavailable());
                }
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "POS_STRIPE_PROVIDER_REJECTED",
                    "Stripe rejected the request. Review the connected account or payment details.",
                ));
            }
            if !value.is_object() {
                return Err(unavailable());
            }
            Ok(value)
        })
    }
}

// POS-owned durable provider intentions. Provider calls happen outside this
// transaction; original payloads are persisted before dispatch and every apply
// uses the exact lease token. No other owner's table is read or mutated here.
use crate::application::stripe::{LeasedStripeWork, StripeWork, StripeWorkPayload};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use sqlx::{Connection, PgConnection, Row};
type StripeDbError = PgTransactionError<BusinessError>;
/// One `pos_oauth_states` row read for the OAuth callback claim sequence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosOAuthState {
    pub livemode: bool,
    pub expires_at: i64,
}
pub struct StoreResult<'a> {
    pub kind: &'a str,
    pub source_id: &'a str,
    pub account: &'a str,
    pub provider_id: &'a str,
    pub evidence: &'a Value,
    pub now: i64,
}
pub struct PgStripeWorkRepository<'a> {
    connection: &'a mut PgConnection,
}
impl<'a> PgStripeWorkRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
    async fn ready(&mut self) -> Result<(), StripeDbError> {
        if !self.connection.is_in_transaction()
            || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *self.connection)
                .await?
                != "serializable"
        {
            return Err(PersistenceError::new("POS_STRIPE_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }
    /// Returns the original job id on exact replay, including after completion.
    pub async fn enqueue(
        &mut self,
        id: &str,
        record_id: &str,
        payload: &StripeWorkPayload,
        now: i64,
    ) -> Result<String, StripeDbError> {
        self.ready().await?;
        payload.validate()?;
        if id.is_empty()
            || id.chars().count() > 200
            || record_id.is_empty()
            || record_id.chars().count() > 200
            || now <= 0
        {
            return Err(invalid().into());
        }
        let bytes = serde_json::to_string(payload).map_err(|_| invalid())?;
        if bytes.len() > 64 * 1024 {
            return Err(invalid().into());
        }
        sqlx::query("INSERT INTO pos_jobs(id,company_id,kind,record_id,state,payload_json,created_at) VALUES($1,$2,$3,$4,'pending',$5,$6) ON CONFLICT(kind,record_id) DO NOTHING")
            .bind(id).bind(&payload.actor.company_id).bind(payload.work.job_kind()).bind(record_id).bind(&bytes).bind(now).execute(&mut *self.connection).await?;
        let row=sqlx::query("SELECT id,company_id,payload_json FROM pos_jobs WHERE kind=$1 AND record_id=$2 FOR UPDATE")
            .bind(payload.work.job_kind()).bind(record_id).fetch_one(&mut *self.connection).await?;
        let stored: String = row.try_get("payload_json")?;
        if row.try_get::<String, _>("company_id")? != payload.actor.company_id
            || serde_json::from_str::<StripeWorkPayload>(&stored)
                .ok()
                .as_ref()
                != Some(payload)
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "POS_STRIPE_INTENT_CHANGED",
                "The original provider intention must be recovered before changing this attempt.",
            )
            .into());
        }
        Ok(row.try_get("id")?)
    }
    /// Only a fresh signed refresh can replace a legacy job that has never
    /// acquired a lease. The caller enqueues the replacement on this unit.
    pub(crate) async fn retire_unattempted_legacy_refresh(
        &mut self,
        record_id: &str,
        payload: &StripeWorkPayload,
    ) -> Result<(), StripeDbError> {
        self.ready().await?;
        let StripeWork::Refresh { holding_slug, .. } = &payload.work else {
            return Err(invalid().into());
        };
        let recovery_required = || BusinessError::new(
            FailureKind::Conflict,
            "POS_LEGACY_REFRESH_RECONCILIATION_REQUIRED",
            "Review the original Stripe refresh and its provider outcome before retrying.",
        );
        let (id, body): (String, String) = sqlx::query_as(
            "SELECT id,payload_json FROM pos_jobs WHERE company_id=$1 AND kind='connect_refresh' AND record_id=$2 \
             AND state='pending' AND attempts=0 AND lease_token IS NULL AND lease_until IS NULL FOR UPDATE",
        )
        .bind(&payload.actor.company_id)
        .bind(record_id)
        .fetch_optional(&mut *self.connection)
        .await?
        .ok_or_else(recovery_required)?;
        let original: Value = serde_json::from_str(&body).map_err(|_| recovery_required())?;
        // Legacy exception.retry resets attempts but adds resolution fields.
        // Only the producer's exact shape proves this is an untouched intent.
        let submitted = serde_json::json!({
            "livemode": payload.work.mode().live(),
            "holdingSlug": holding_slug,
            "userId": payload.actor.user_id,
            "assignmentId": payload.actor.assignment_id,
        });
        if original != submitted {
            return Err(recovery_required().into());
        }
        sqlx::query(
            "UPDATE pos_jobs SET state='exception', last_error='POS_LEGACY_REFRESH_MOVED_TO_NATIVE' WHERE id=$1",
        )
        .bind(id)
        .execute(&mut *self.connection)
        .await?;
        Ok(())
    }

    /// Claim one native job from this exact Holding. Legacy TS jobs are never
    /// reinterpreted as native intentions or given a new provider key.
    pub async fn lease(
        &mut self,
        company: &str,
        token: &str,
        now: i64,
    ) -> Result<Option<LeasedStripeWork>, StripeDbError> {
        self.ready().await?;
        if company.is_empty() || token.chars().count() < 8 || token.chars().count() > 200 || now <= 0 {
            return Err(invalid().into());
        }
        let row=sqlx::query("UPDATE pos_jobs SET state='running',lease_until=$1,lease_token=$2,attempts=attempts+1 WHERE id=(SELECT id FROM pos_jobs WHERE company_id=$3 AND kind IN ('stripe_native_connect','stripe_native_refresh','stripe_native_checkout','stripe_native_promptpay','stripe_native_check_payment','stripe_native_cancel','stripe_native_refund','stripe_native_check_refund','stripe_native_settlement','stripe_native_balance_sync') AND ((state='pending' AND next_attempt_at<=$4) OR (state='running' AND lease_until<$4)) ORDER BY created_at,id FOR UPDATE SKIP LOCKED LIMIT 1) RETURNING id,company_id,kind,record_id,payload_json,lease_until,attempts,created_at")
            .bind(now.checked_add(60_000).ok_or_else(invalid)?).bind(token).bind(company).bind(now).fetch_optional(&mut *self.connection).await?;
        let Some(row) = row else { return Ok(None) };
        let payload: StripeWorkPayload =
            serde_json::from_str(&row.try_get::<String, _>("payload_json")?)
                .map_err(|_| invalid())?;
        payload.validate()?;
        if payload.actor.company_id != company
            || row.try_get::<String, _>("company_id")? != company
            || row.try_get::<String, _>("kind")? != payload.work.job_kind()
        {
            return Err(invalid().into());
        }
        Ok(Some(LeasedStripeWork {
            id: row.try_get("id")?,
            record_id: row.try_get("record_id")?,
            payload,
            token: token.into(),
            lease_until: row.try_get("lease_until")?,
            attempts: row.try_get("attempts")?,
            created_at: row.try_get("created_at")?,
        }))
    }
    pub async fn require_lease(
        &mut self,
        job: &LeasedStripeWork,
        now: i64,
    ) -> Result<(), StripeDbError> {
        self.ready().await?;
        let row=sqlx::query("SELECT payload_json FROM pos_jobs WHERE id=$1 AND company_id=$2 AND kind=$3 AND record_id=$4 AND state='running' AND lease_token=$5 AND lease_until>$6 FOR UPDATE")
            .bind(&job.id).bind(&job.payload.actor.company_id).bind(job.payload.work.job_kind()).bind(&job.record_id).bind(&job.token).bind(now).fetch_optional(&mut *self.connection).await?;
        let Some(row) = row else {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "POS_STRIPE_LEASE_CHANGED",
                "The provider job lease changed.",
            )
            .into());
        };
        let stored: StripeWorkPayload =
            serde_json::from_str(&row.try_get::<String, _>("payload_json")?)
                .map_err(|_| invalid())?;
        if stored != job.payload {
            return Err(invalid().into());
        }
        Ok(())
    }
    pub async fn complete(
        &mut self,
        job: &LeasedStripeWork,
        now: i64,
    ) -> Result<(), StripeDbError> {
        self.require_lease(job, now).await?;
        sqlx::query("UPDATE pos_jobs SET state='completed',lease_until=NULL,lease_token=NULL,last_error=NULL WHERE id=$1 AND lease_token=$2")
            .bind(&job.id).bind(&job.token).execute(&mut *self.connection).await?;
        Ok(())
    }
    pub async fn renew(&mut self, job: &LeasedStripeWork, now: i64) -> Result<(), StripeDbError> {
        self.require_lease(job, now).await?;
        sqlx::query("UPDATE pos_jobs SET lease_until=$1 WHERE id=$2 AND lease_token=$3")
            .bind(now.checked_add(60_000).ok_or_else(invalid)?)
            .bind(&job.id)
            .bind(&job.token)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }
    /// Normal pending provider state is not a failed attempt or a new charge.
    pub async fn defer(&mut self, job: &LeasedStripeWork, now: i64) -> Result<(), StripeDbError> {
        self.require_lease(job, now).await?;
        sqlx::query("UPDATE pos_jobs SET state='pending',lease_until=NULL,lease_token=NULL,attempts=0,next_attempt_at=$1,last_error=NULL WHERE id=$2 AND lease_token=$3")
            .bind(now.saturating_add(30_000)).bind(&job.id).bind(&job.token).execute(&mut *self.connection).await?;
        Ok(())
    }
    pub async fn store_result(
        &mut self,
        job: &LeasedStripeWork,
        r: &StoreResult<'_>,
    ) -> Result<(), StripeDbError> {
        let StoreResult {
            kind,
            source_id,
            account,
            provider_id,
            evidence,
            now,
        } = *r;
        self.require_lease(job, now).await?;
        if !["connection", "checkout", "promptpay", "payment", "cancel", "refund", "settlement", "balance_sync"].contains(&kind)
            || source_id.is_empty()
            || source_id.chars().count() > 200
            || !stripe_id(account, "acct_")
            || provider_id.is_empty()
            || provider_id.chars().count() > 200
            || !evidence.is_object()
            || evidence.to_string().chars().count() > 64 * 1024
        {
            return Err(invalid().into());
        }
        use crate::application::stripe::StripeWork;
        let expected_kind = match &job.payload.work {
            StripeWork::Connect { .. } | StripeWork::Refresh { .. } => "connection",
            StripeWork::Checkout { .. } => "checkout",
            StripeWork::PromptPay { .. } => "promptpay",
            StripeWork::CheckPayment { .. } => "payment",
            StripeWork::CancelPayment { .. } => "cancel",
            StripeWork::Refund { .. } | StripeWork::CheckRefund { .. } => "refund",
            StripeWork::Settlement { .. } => "settlement",
            StripeWork::BalanceSync { .. } => "balance_sync",
        };
        let expected_source = match &job.payload.work {
            StripeWork::Refund {
                refund_payment_id, ..
            }
            | StripeWork::CheckRefund {
                refund_payment_id, ..
            } => refund_payment_id.as_str(),
            other => other
                .payment()
                .map_or(job.payload.actor.company_id.as_str(), |p| {
                    p.payment_id.as_str()
                }),
        };
        if kind != expected_kind
            || source_id != expected_source
            || job
                .payload
                .work
                .payment()
                .is_some_and(|p| p.account_id != account)
            || !(stripe_id(
                provider_id,
                if kind == "connection" {
                    "acct_"
                } else if kind == "refund" {
                    "re_"
                } else if kind == "settlement" {
                    "po_"
                } else {
                    "cs_"
                },
            ) || (matches!(kind, "promptpay" | "payment" | "cancel")
                && stripe_id(provider_id, "pi_"))
                || (kind == "settlement"
                    && (stripe_id(provider_id, "dp_")
                        || stripe_id(provider_id, "ch_")
                        || stripe_id(provider_id, "txn_")))
                || (kind == "balance_sync" && stripe_id(provider_id, "acct_")))
        {
            return Err(invalid().into());
        }
        let mode = job.payload.work.mode();
        sqlx::query("INSERT INTO pos_stripe_provider_results(job_id,company_id,kind,source_id,account_id,livemode,provider_id,evidence_json,verified_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT(job_id) DO NOTHING")
            .bind(&job.id).bind(&job.payload.actor.company_id).bind(kind).bind(source_id).bind(account).bind(mode.live()).bind(provider_id).bind(evidence).bind(now).execute(&mut *self.connection).await?;
        let exact:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pos_stripe_provider_results WHERE job_id=$1 AND company_id=$2 AND kind=$3 AND source_id=$4 AND account_id=$5 AND livemode=$6 AND provider_id=$7 AND evidence_json=$8)")
            .bind(&job.id).bind(&job.payload.actor.company_id).bind(kind).bind(source_id).bind(account).bind(mode.live()).bind(provider_id).bind(evidence).fetch_one(&mut *self.connection).await?;
        if !exact {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "POS_STRIPE_PROVIDER_EVIDENCE_CHANGED",
                "The original verified provider evidence cannot be replaced.",
            )
            .into());
        }
        Ok(())
    }
    pub async fn save_connection(
        &mut self,
        job: &LeasedStripeWork,
        profile: &crate::domain::stripe::StripeAccountProfile,
        now: i64,
    ) -> Result<(), StripeDbError> {
        self.require_lease(job, now).await?;
        match &job.payload.work {
            crate::application::stripe::StripeWork::Connect {
                country,
                settlement_currency,
                ..
            } if country == &profile.country
                && settlement_currency == &profile.settlement_currency => {}
            crate::application::stripe::StripeWork::Refresh { account_id, .. }
                if account_id == &profile.account_id => {}
            _ => return Err(invalid().into()),
        }
        if job.payload.actor.branch_id.is_some() {
            return Err(invalid().into());
        }
        let company = &job.payload.actor.company_id;
        sqlx::query(
            "INSERT INTO pos_connections(company_id) VALUES($1) ON CONFLICT(company_id) DO NOTHING",
        )
        .bind(company)
        .execute(&mut *self.connection)
        .await?;
        let row = sqlx::query(
            "SELECT account_id,livemode FROM pos_connections WHERE company_id=$1 FOR UPDATE",
        )
        .bind(company)
        .fetch_one(&mut *self.connection)
        .await?;
        let mode = job.payload.work.mode();
        let existing_account = row.try_get::<Option<String>, _>("account_id")?;
        if existing_account
            .as_deref()
            .is_some_and(|id| id != profile.account_id)
            || (existing_account.is_some()
                && row.try_get::<bool, _>("livemode")? != mode.live())
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "POS_CONNECTION_IN_USE",
                "The Company already has a different provider account or mode.",
            )
            .into());
        }
        sqlx::query("INSERT INTO pos_connection_history(company_id,account_id,livemode) VALUES($1,$2,$3) ON CONFLICT(account_id,livemode) DO NOTHING").bind(company).bind(&profile.account_id).bind(mode.live()).execute(&mut *self.connection).await?;
        let owner: String = sqlx::query_scalar(
            "SELECT company_id FROM pos_connection_history WHERE account_id=$1 AND livemode=$2",
        )
        .bind(&profile.account_id).bind(mode.live())
        .fetch_one(&mut *self.connection)
        .await?;
        if &owner != company {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "POS_CONNECTION_IN_USE",
                "The provider account belongs to a different Company.",
            )
            .into());
        }
        let bytes = serde_json::to_string(profile).map_err(|_| invalid())?;
        sqlx::query("UPDATE pos_connections SET account_id=$1,livemode=$2,charges_enabled=$3,payouts_enabled=$4,card_enabled=$5,promptpay_enabled=$6,requirements_json=$7,state=$8,native_profile_json=$9,native_profile_verified_at=$10,version=version+1 WHERE company_id=$11")
            .bind(&profile.account_id).bind(mode.live()).bind(profile.charges_enabled).bind(profile.payouts_enabled).bind(profile.card_enabled).bind(profile.promptpay_enabled).bind(serde_json::to_string(&profile.requirements).map_err(|_|invalid())?).bind(if profile.charges_enabled&&profile.card_enabled{"ready"}else{"onboarding"}).bind(&bytes).bind(now).bind(company).execute(&mut *self.connection).await?;
        Ok(())
    }
    pub async fn retry(
        &mut self,
        job: &LeasedStripeWork,
        code: &str,
        now: i64,
    ) -> Result<(), StripeDbError> {
        self.require_lease(job, now).await?;
        if code.is_empty()
            || code.chars().count() > 100
            || !code
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(invalid().into());
        }
        let terminal = job.attempts >= 8
            || [
                "QUEUED_AUTHORITY_CHANGED",
                "PERMISSION_REQUIRED",
                "WORK_CONTEXT_CHANGED",
                "POS_PROVIDER_LOOKUP_REQUIRED",
                "POS_STRIPE_REQUEST_INVALID",
                "POS_STRIPE_EVIDENCE_MISMATCH",
            ]
            .contains(&code)
            || now.saturating_sub(job.created_at) >= crate::domain::stripe::MAX_PROVIDER_AGE_MS;
        sqlx::query("UPDATE pos_jobs SET state=$1,lease_until=NULL,lease_token=NULL,last_error=$2,next_attempt_at=$3 WHERE id=$4 AND lease_token=$5")
            .bind(if terminal{"exception"}else{"pending"}).bind(code).bind(now.saturating_add(30_000*(1i64<<job.attempts.clamp(0,6)))).bind(&job.id).bind(&job.token).execute(&mut *self.connection).await?;
        Ok(())
    }
    /// Read one unused, unexpired OAuth state under row lock, matching the
    /// TS `readPosOauthStates1` predicate. The caller claims it in the same
    /// unit before the non-idempotent provider exchange.
    pub async fn read_oauth_state(
        &mut self,
        state_id: &str,
        company_id: &str,
        user_id: &str,
        now: i64,
    ) -> Result<Option<PosOAuthState>, StripeDbError> {
        self.ready().await?;
        if [state_id, company_id, user_id]
            .iter()
            .any(|v| v.is_empty() || v.chars().count() > 200)
            || now <= 0
        {
            return Err(invalid().into());
        }
        let row = sqlx::query(
            "SELECT livemode,expires_at FROM pos_oauth_states WHERE id=$1 AND company_id=$2 AND user_id=$3 AND used_at IS NULL AND expires_at>$4 FOR UPDATE",
        )
        .bind(state_id)
        .bind(company_id)
        .bind(user_id)
        .bind(now)
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(row) = row else { return Ok(None) };
        Ok(Some(PosOAuthState {
            livemode: row.try_get("livemode")?,
            expires_at: row.try_get("expires_at")?,
        }))
    }
    /// Claim a state once by stamping `used_at` (TS `writePosOauthStates1`
    /// semantics), guarded so any second claim fails closed.
    pub async fn claim_oauth_state(
        &mut self,
        state_id: &str,
        now: i64,
    ) -> Result<(), StripeDbError> {
        self.ready().await?;
        if state_id.is_empty() || state_id.chars().count() > 200 || now <= 0 {
            return Err(invalid().into());
        }
        let claimed = sqlx::query(
            "UPDATE pos_oauth_states SET used_at=$1 WHERE id=$2 AND used_at IS NULL",
        )
        .bind(now)
        .bind(state_id)
        .execute(&mut *self.connection)
        .await?;
        if claimed.rows_affected() != 1 {
            return Err(BusinessError::invalid(
                "POS_OAUTH_STATE",
                "The confirmation link expired. Connect again.",
            )
            .into());
        }
        Ok(())
    }

    /// Mint one Connect OAuth state row (TS `writePosOauthStates1` insert,
    /// registry `CORE_WRITEPOSOAUTHSTATES1_213`). Caller supplies the minted
    /// uuid, Company/user scope and `now + OAUTH_STATE_TTL_MS` expiry inside
    /// its owner transaction; the pair is claimed once by
    /// [`Self::claim_oauth_state`] before the provider exchange.
    pub async fn create_oauth_state(
        &mut self,
        state_id: &str,
        company_id: &str,
        user_id: &str,
        expires_at: i64,
        livemode: bool,
    ) -> Result<(), StripeDbError> {
        self.ready().await?;
        if [state_id, company_id, user_id]
            .iter()
            .any(|v| v.is_empty() || v.chars().count() > 200)
            || expires_at <= 0
        {
            return Err(invalid().into());
        }
        sqlx::query(
            "INSERT INTO pos_oauth_states(id,company_id,user_id,expires_at,livemode) VALUES($1,$2,$3,$4,$5)",
        )
        .bind(state_id)
        .bind(company_id)
        .bind(user_id)
        .bind(expires_at)
        .bind(livemode)
        .execute(&mut *self.connection)
        .await?;
        Ok(())
    }

    /// Bind one exchanged Connect account to its Company (TS `bindAccount`
    /// transaction: history insert, then the `writePosConnections1` upsert).
    /// The caller supplies provider-fetched facts and has already checked
    /// platform control routing; this executes only the POS-owned writes in
    /// the caller's serializable unit. An account already bound to another
    /// Company fails closed with `POS_STRIPE_ACCOUNT_BOUND`.
    pub async fn bind_oauth_connection(
        &mut self,
        company_id: &str,
        bind: &OAuthConnectionBind,
        now: i64,
    ) -> Result<(), StripeDbError> {
        self.ready().await?;
        let requirements: Value = serde_json::from_str(&bind.requirements_json)
            .map_err(|_| invalid())?;
        if company_id.is_empty()
            || company_id.chars().count() > 200
            || !stripe_id(&bind.account_id, "acct_")
            || now <= 0
            || !requirements.is_object()
            || bind.requirements_json.chars().count() > 8192
            || bind
                .payout_interval
                .as_ref()
                .is_some_and(|v| v.is_empty() || v.chars().count() > 32)
        {
            return Err(invalid().into());
        }
        sqlx::query(
            "INSERT INTO pos_connection_history(company_id,account_id,livemode) VALUES($1,$2,$3) ON CONFLICT(account_id,livemode) DO NOTHING",
        )
        .bind(company_id)
        .bind(&bind.account_id)
        .bind(bind.livemode)
        .execute(&mut *self.connection)
        .await?;
        let owner: String = sqlx::query_scalar(
            "SELECT company_id FROM pos_connection_history WHERE account_id=$1 AND livemode=$2",
        )
        .bind(&bind.account_id)
        .bind(bind.livemode)
        .fetch_one(&mut *self.connection)
        .await?;
        if owner != company_id {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "POS_STRIPE_ACCOUNT_BOUND",
                "This Stripe account is already connected to another company",
            )
            .into());
        }
        let state = crate::domain::stripe::oauth_connection_state(
            bind.charges_enabled,
            bind.payouts_enabled,
            bind.thb_bank_ready,
            bind.payout_interval.as_deref(),
        );
        sqlx::query("INSERT INTO pos_connections(company_id,account_id,livemode,charges_enabled,payouts_enabled,card_enabled,promptpay_enabled,requirements_json,state,payout_interval,thb_bank_ready,last_checked_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT(company_id) DO UPDATE SET account_id=excluded.account_id,livemode=excluded.livemode,charges_enabled=excluded.charges_enabled,payouts_enabled=excluded.payouts_enabled,card_enabled=excluded.card_enabled,promptpay_enabled=excluded.promptpay_enabled,requirements_json=excluded.requirements_json,state=excluded.state,payout_interval=excluded.payout_interval,thb_bank_ready=excluded.thb_bank_ready,last_checked_at=excluded.last_checked_at,version=pos_connections.version+1")
            .bind(company_id)
            .bind(&bind.account_id)
            .bind(bind.livemode)
            .bind(bind.charges_enabled)
            .bind(bind.payouts_enabled)
            .bind(bind.card_enabled)
            .bind(bind.promptpay_enabled)
            .bind(&bind.requirements_json)
            .bind(state)
            .bind(bind.payout_interval.as_deref())
            .bind(bind.thb_bank_ready)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }
}

/// Provider-fetched facts for one legacy OAuth account bind (TS
/// `bindAccount` facts). Composition fetches the account and its external
/// bank accounts, derives THB readiness and requirements JSON, and checks
/// platform control routing before calling
/// [`PgStripeWorkRepository::bind_oauth_connection`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OAuthConnectionBind {
    pub account_id: String,
    pub livemode: bool,
    pub charges_enabled: bool,
    pub payouts_enabled: bool,
    pub card_enabled: bool,
    pub promptpay_enabled: bool,
    pub requirements_json: String,
    pub payout_interval: Option<String>,
    pub thb_bank_ready: bool,
}

/// Opaque owner source: a public job snapshot or JSON cannot construct this.
/// It is bound to the current private row, lease, backend and transaction.
pub struct CurrentStripeDispatchSource {
    job: LeasedStripeWork,
    identity: (String, i32, String, String),
}
impl CurrentStripeDispatchSource {
    pub fn binding_json(&self) -> &str {
        &self.job.payload.actor.binding_json
    }
    pub fn job(&self) -> &LeasedStripeWork {
        &self.job
    }
}
impl PgStripeWorkRepository<'_> {
    pub async fn capture_dispatch_source(
        &mut self,
        job: &LeasedStripeWork,
        now: i64,
    ) -> Result<CurrentStripeDispatchSource, StripeDbError> {
        self.require_lease(job, now).await?;
        let identity=sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(&mut *self.connection).await?;
        Ok(CurrentStripeDispatchSource {
            job: job.clone(),
            identity,
        })
    }
    pub async fn require_dispatch_source(
        &mut self,
        source: &CurrentStripeDispatchSource,
        now: i64,
    ) -> Result<(), StripeDbError> {
        self.ready().await?;
        let identity:(String,i32,String,String)=sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(&mut *self.connection).await?;
        if identity != source.identity {
            return Err(BusinessError::invalid(
                "POS_STRIPE_SOURCE_CHANGED",
                "The native provider source belongs to another transaction.",
            )
            .into());
        }
        self.require_lease(&source.job, now).await
    }
}

impl PgStripeWorkRepository<'_> {
    /// On replay return the original request, including its original body,
    /// provider key and API version. A current clock or newer code cannot
    /// replace an already-dispatched request after an unknown outcome.
    pub async fn retain_request(
        &mut self,
        job: &LeasedStripeWork,
        candidate: &StripeProviderRequest,
        now: i64,
    ) -> Result<StripeProviderRequest, StripeDbError> {
        self.require_lease(job, now).await?;
        use crate::application::stripe::StripeWork;
        let step: String = match (&job.payload.work, candidate.path.as_str()) {
            (StripeWork::Connect { .. }, "accounts") => "create_account".to_owned(),
            (StripeWork::Connect { .. } | StripeWork::Refresh { .. }, "account_links") => {
                "onboarding_link".to_owned()
            }
            (StripeWork::Checkout { .. }, "checkout/sessions") => "create_checkout".to_owned(),
            (StripeWork::PromptPay { .. }, "payment_intents") => "create_promptpay".to_owned(),
            (StripeWork::CancelPayment { .. }, path) if path.ends_with("/expire") => {
                "expire_checkout".to_owned()
            }
            (
                StripeWork::CancelPayment { .. }
                | StripeWork::CheckPayment { .. }
                | StripeWork::PromptPay { .. },
                path,
            ) if path.ends_with("/cancel") => "cancel_promptpay".to_owned(),
            (StripeWork::Refund { .. }, "refunds") => {
                // Each corrected instruction-email body retains under
                // its own step (TS pos-stripe.ts:803 distinct keys), so
                // replay never returns the restricted original body.
                match candidate
                    .idempotency_key
                    .as_deref()
                    .and_then(|key| key.rsplit("-instructions-").next())
                    .filter(|tail| {
                        !tail.is_empty()
                            && tail.bytes().all(|byte| byte.is_ascii_digit())
                    }) {
                    Some(attempt) => format!("create_refund_instructions_{attempt}"),
                    None => "create_refund".to_owned(),
                }
            }
            _ => return Err(invalid().into()),
        };
        let expected_mode = job.payload.work.mode();
        if candidate.method != StripeHttpMethod::Post
            || candidate
                .idempotency_key
                .as_ref()
                .is_none_or(String::is_empty)
            || !path_allowed(&candidate.path)
            || candidate.mode != expected_mode
            || candidate
                .form
                .iter()
                .map(|(key, _)| key)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != candidate.form.len()
        {
            return Err(invalid().into());
        }
        if job.payload.work.payment().is_some_and(|payment| {
            candidate.account_id.as_deref() != Some(payment.account_id.as_str())
        }) {
            return Err(invalid().into());
        }
        let serialized = serde_json::to_value(candidate).map_err(|_| invalid())?;
        if serialized.to_string().chars().count() > 64 * 1024 {
            return Err(invalid().into());
        }
        sqlx::query("INSERT INTO pos_stripe_provider_requests(job_id,step,company_id,api_version,request_json,captured_at) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(job_id,step) DO NOTHING")
            .bind(&job.id).bind(&step).bind(&job.payload.actor.company_id).bind(STRIPE_API_VERSION).bind(&serialized).bind(now).execute(&mut *self.connection).await?;
        let row=sqlx::query("SELECT company_id,api_version,request_json FROM pos_stripe_provider_requests WHERE job_id=$1 AND step=$2 FOR SHARE").bind(&job.id).bind(&step).fetch_one(&mut *self.connection).await?;
        if row.try_get::<String, _>("company_id")? != job.payload.actor.company_id
            || row.try_get::<String, _>("api_version")? != STRIPE_API_VERSION
        {
            return Err(invalid().into());
        }
        let original: StripeProviderRequest =
            serde_json::from_value(row.try_get("request_json")?).map_err(|_| invalid())?;
        if original.method != StripeHttpMethod::Post
            || original.mode != candidate.mode
            || original.account_id != candidate.account_id
            || original.path != candidate.path
        {
            return Err(invalid().into());
        }
        Ok(original)
    }
}

impl PgStripeWorkRepository<'_> {
    /// Persist true provider evidence before attempting Finance posting. A
    /// closed period cannot erase money received or allow the cashier to pay
    /// again; state remains unsettled until the separate atomic owner flush.
    pub async fn record_paid_evidence(
        &mut self,
        job: &LeasedStripeWork,
        evidence: &crate::domain::stripe::StripePaymentEvidence,
        now: i64,
    ) -> Result<(), StripeDbError> {
        self.require_lease(job, now).await?;
        let crate::domain::stripe::StripePaymentEvidence::Paid {
            session_id,
            payment_intent_id,
            paid_at,
        } = evidence
        else {
            return Err(invalid().into());
        };
        let payment = job.payload.work.payment().ok_or_else(invalid)?;
        // Card payments record the cs_ provider id; PromptPay records the
        // pi_ intent itself as provider id (TS pos-stripe.ts:892).
        let provider_ok = if payment.method == "stripe_promptpay" {
            stripe_id(session_id, "pi_") && session_id == payment_intent_id
        } else {
            stripe_id(session_id, "cs_")
        };
        if !provider_ok
            || !stripe_id(payment_intent_id, "pi_")
            || *paid_at < payment.created_at / 1000 * 1000
        {
            return Err(invalid().into());
        }
        let row=sqlx::query("SELECT p.provider_id,p.provider_received_at FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE p.id=$1 AND p.sale_id=$2 AND p.company_id=$3 AND s.company_id=$3 AND s.branch_id=$4 AND s.currency=$5 AND p.method IN('stripe_card','stripe_promptpay') AND p.stripe_account=$6 AND p.livemode=$7 AND p.amount_minor=$8 FOR UPDATE OF p,s")
            .bind(&payment.payment_id).bind(&payment.sale_id).bind(&payment.company_id).bind(&payment.branch_id).bind(&payment.currency).bind(&payment.account_id).bind(payment.mode.live()).bind(payment.amount_minor).fetch_optional(&mut *self.connection).await?.ok_or_else(invalid)?;
        if row
            .try_get::<Option<String>, _>("provider_id")?
            .as_deref()
            .is_some_and(|id| id != session_id)
            || row
                .try_get::<Option<i64>, _>("provider_received_at")?
                .is_some_and(|time| time != *paid_at)
        {
            return Err(invalid().into());
        }
        let kind = match &job.payload.work {
            crate::application::stripe::StripeWork::Checkout { .. } => "checkout",
            crate::application::stripe::StripeWork::PromptPay { .. } => "promptpay",
            crate::application::stripe::StripeWork::CheckPayment { .. } => "payment",
            crate::application::stripe::StripeWork::CancelPayment { .. } => "cancel",
            _ => return Err(invalid().into()),
        };
        let facts = serde_json::json!({"state":"paid","sessionId":session_id,"paymentIntentId":payment_intent_id,"paidAt":paid_at,"amountMinor":payment.amount_minor,"currency":payment.currency});
        self.store_result(job, &StoreResult {
            kind,
            source_id: &payment.payment_id,
            account: &payment.account_id,
            provider_id: session_id,
            evidence: &facts,
            now,
        })
        .await?;
        sqlx::query("UPDATE pos_payments SET provider_id=$1,provider_received_at=COALESCE(provider_received_at,$2),updated_at=$3 WHERE id=$4 AND company_id=$5")
            .bind(session_id).bind(paid_at).bind(now).bind(&payment.payment_id).bind(&payment.company_id).execute(&mut *self.connection).await?;
        Ok(())
    }
}

impl PgStripeWorkRepository<'_> {
    pub async fn stored_paid_evidence(
        &mut self,
        job: &LeasedStripeWork,
        now: i64,
    ) -> Result<Option<crate::domain::stripe::StripePaymentEvidence>, StripeDbError> {
        self.require_lease(job, now).await?;
        let Some(payment) = job.payload.work.payment() else {
            return Ok(None);
        };
        let row=sqlx::query("SELECT provider_id,evidence_json FROM pos_stripe_provider_results WHERE job_id=$1 AND company_id=$2 AND source_id=$3 AND account_id=$4 AND livemode=$5 AND evidence_json->>'state'='paid'")
            .bind(&job.id).bind(&payment.company_id).bind(&payment.payment_id).bind(&payment.account_id).bind(payment.mode.live()).fetch_optional(&mut *self.connection).await?;
        let Some(row) = row else { return Ok(None) };
        let facts: Value = row.try_get("evidence_json")?;
        let id: String = row.try_get("provider_id")?;
        let pi = facts
            .get("paymentIntentId")
            .and_then(Value::as_str)
            .filter(|v| stripe_id(v, "pi_"))
            .ok_or_else(invalid)?;
        let paid = facts
            .get("paidAt")
            .and_then(Value::as_i64)
            .filter(|t| *t >= payment.created_at / 1000 * 1000)
            .ok_or_else(invalid)?;
        let provider_ok = if payment.method == "stripe_promptpay" {
            stripe_id(&id, "pi_") && id == pi
        } else {
            stripe_id(&id, "cs_")
        };
        if !provider_ok
            || facts.get("amountMinor").and_then(Value::as_i64) != Some(payment.amount_minor)
            || facts.get("currency").and_then(Value::as_str) != Some(payment.currency.as_str())
        {
            return Err(invalid().into());
        }
        Ok(Some(crate::domain::stripe::StripePaymentEvidence::Paid {
            session_id: id,
            payment_intent_id: pi.into(),
            paid_at: paid,
        }))
    }
    pub async fn record_open_checkout(
        &mut self,
        job: &LeasedStripeWork,
        evidence: &crate::domain::stripe::StripePaymentEvidence,
        now: i64,
    ) -> Result<bool, StripeDbError> {
        self.require_lease(job, now).await?;
        let crate::domain::stripe::StripePaymentEvidence::Open {
            session_id,
            url,
            expires_at,
        } = evidence
        else {
            return Err(invalid().into());
        };
        let payment = job.payload.work.payment().ok_or_else(invalid)?;
        if !stripe_id(session_id, "cs_")
            || !crate::domain::stripe::stripe_hosted_url(url, "checkout.stripe.com")
            || *expires_at <= now
        {
            return Err(invalid().into());
        }
        let row=sqlx::query("SELECT p.state,p.provider_id,p.provider_received_at FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE p.id=$1 AND p.sale_id=$2 AND p.company_id=$3 AND s.company_id=$3 AND s.branch_id=$4 AND s.currency=$5 AND p.stripe_account=$6 AND p.livemode=$7 AND p.method IN('stripe_card','stripe_promptpay') AND p.amount_minor=$8 FOR UPDATE OF p,s")
            .bind(&payment.payment_id).bind(&payment.sale_id).bind(&payment.company_id).bind(&payment.branch_id).bind(&payment.currency).bind(&payment.account_id).bind(payment.mode.live()).bind(payment.amount_minor).fetch_optional(&mut *self.connection).await?.ok_or_else(invalid)?;
        if row
            .try_get::<Option<String>, _>("provider_id")?
            .as_deref()
            .is_some_and(|id| id != session_id)
        {
            return Err(invalid().into());
        }
        if row
            .try_get::<Option<i64>, _>("provider_received_at")?
            .is_some()
            || row.try_get::<String, _>("state")? == "succeeded"
        {
            return Ok(false);
        }
        if !matches!(
            row.try_get::<String, _>("state")?.as_str(),
            "requested" | "pending" | "exception"
        ) {
            return Err(invalid().into());
        }
        sqlx::query("UPDATE pos_payments SET provider_id=$1,checkout_url=$2,expires_at=$3,state='pending',updated_at=$4,version=version+1 WHERE id=$5 AND company_id=$6")
            .bind(session_id).bind(url).bind(expires_at).bind(now).bind(&payment.payment_id).bind(&payment.company_id).execute(&mut *self.connection).await?;
        let facts = serde_json::json!({"state":"open","sessionId":session_id,"url":url,"expiresAt":expires_at,"amountMinor":payment.amount_minor,"currency":payment.currency});
        self.store_result(job, &StoreResult {
            kind: "checkout",
            source_id: &payment.payment_id,
            account: &payment.account_id,
            provider_id: session_id,
            evidence: &facts,
            now,
        })
        .await?;
        let mut next = job.payload.clone();
        let mut snapshot = payment.clone();
        snapshot.provider_id = Some(session_id.clone());
        next.work = crate::application::stripe::StripeWork::CheckPayment { payment: snapshot };
        let existing:Option<String>=sqlx::query_scalar("SELECT payload_json FROM pos_jobs WHERE company_id=$1 AND kind='stripe_native_check_payment' AND record_id=$2 FOR UPDATE").bind(&payment.company_id).bind(&payment.payment_id).fetch_optional(&mut *self.connection).await?;
        if let Some(existing) = existing {
            let captured: StripeWorkPayload =
                serde_json::from_str(&existing).map_err(|_| invalid())?;
            captured.validate()?;
            if captured.work != next.work
                || captured.actor.company_id != next.actor.company_id
                || captured.actor.holding_id != next.actor.holding_id
            {
                return Err(invalid().into());
            }
        } else {
            let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
                .fetch_one(&mut *self.connection)
                .await?;
            self.enqueue(&id, &payment.payment_id, &next, now).await?;
        }
        Ok(true)
    }
    /// TS pos-stripe.ts:892: record pi id + QR + 30m expiry, then enqueue
    /// the check_payment poll for the same payment.
    pub async fn record_promptpay_open(
        &mut self,
        job: &LeasedStripeWork,
        evidence: &crate::domain::stripe::StripePaymentEvidence,
        now: i64,
    ) -> Result<bool, StripeDbError> {
        self.require_lease(job, now).await?;
        let crate::domain::stripe::StripePaymentEvidence::PromptPayOpen {
            payment_intent_id,
            qr_code,
            expires_at,
        } = evidence
        else {
            return Err(invalid().into());
        };
        let payment = job.payload.work.payment().ok_or_else(invalid)?;
        if payment.method != "stripe_promptpay"
            || !stripe_id(payment_intent_id, "pi_")
            || qr_code.is_empty()
            || qr_code.chars().count() > 4096
            || *expires_at <= now
        {
            return Err(invalid().into());
        }
        let row=sqlx::query("SELECT p.state,p.provider_id,p.provider_received_at FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE p.id=$1 AND p.sale_id=$2 AND p.company_id=$3 AND s.company_id=$3 AND s.branch_id=$4 AND s.currency=$5 AND p.stripe_account=$6 AND p.livemode=$7 AND p.method='stripe_promptpay' AND p.amount_minor=$8 FOR UPDATE OF p,s")
            .bind(&payment.payment_id).bind(&payment.sale_id).bind(&payment.company_id).bind(&payment.branch_id).bind(&payment.currency).bind(&payment.account_id).bind(payment.mode.live()).bind(payment.amount_minor).fetch_optional(&mut *self.connection).await?.ok_or_else(invalid)?;
        if row
            .try_get::<Option<String>, _>("provider_id")?
            .as_deref()
            .is_some_and(|id| id != payment_intent_id)
        {
            return Err(invalid().into());
        }
        if row
            .try_get::<Option<i64>, _>("provider_received_at")?
            .is_some()
            || row.try_get::<String, _>("state")? == "succeeded"
        {
            return Ok(false);
        }
        if !matches!(
            row.try_get::<String, _>("state")?.as_str(),
            "requested" | "pending" | "exception"
        ) {
            return Err(invalid().into());
        }
        sqlx::query("UPDATE pos_payments SET provider_id=$1,qr_data=$2,expires_at=$3,state='pending',updated_at=$4,version=version+1 WHERE id=$5 AND company_id=$6")
            .bind(payment_intent_id).bind(qr_code).bind(expires_at).bind(now).bind(&payment.payment_id).bind(&payment.company_id).execute(&mut *self.connection).await?;
        let kind = match &job.payload.work {
            crate::application::stripe::StripeWork::PromptPay { .. } => "promptpay",
            crate::application::stripe::StripeWork::CheckPayment { .. } => "payment",
            crate::application::stripe::StripeWork::CancelPayment { .. } => "cancel",
            _ => return Err(invalid().into()),
        };
        let facts = serde_json::json!({"state":"open","paymentIntentId":payment_intent_id,"qrData":qr_code,"expiresAt":expires_at,"amountMinor":payment.amount_minor,"currency":payment.currency});
        self.store_result(job, &StoreResult {
            kind,
            source_id: &payment.payment_id,
            account: &payment.account_id,
            provider_id: payment_intent_id,
            evidence: &facts,
            now,
        })
        .await?;
        let mut next = job.payload.clone();
        let mut snapshot = payment.clone();
        snapshot.provider_id = Some(payment_intent_id.clone());
        next.work = crate::application::stripe::StripeWork::CheckPayment { payment: snapshot };
        let existing:Option<String>=sqlx::query_scalar("SELECT payload_json FROM pos_jobs WHERE company_id=$1 AND kind='stripe_native_check_payment' AND record_id=$2 FOR UPDATE").bind(&payment.company_id).bind(&payment.payment_id).fetch_optional(&mut *self.connection).await?;
        if let Some(existing) = existing {
            let captured: StripeWorkPayload =
                serde_json::from_str(&existing).map_err(|_| invalid())?;
            captured.validate()?;
            if captured.work != next.work
                || captured.actor.company_id != next.actor.company_id
                || captured.actor.holding_id != next.actor.holding_id
            {
                return Err(invalid().into());
            }
        } else {
            let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
                .fetch_one(&mut *self.connection)
                .await?;
            self.enqueue(&id, &payment.payment_id, &next, now).await?;
        }
        Ok(true)
    }
    /// TS pos-stripe.ts:532-540: a canceled intent cancels the payment and
    /// releases unpaid reservations (unless another payment stays active).
    pub async fn record_cancelled_promptpay(
        &mut self,
        job: &LeasedStripeWork,
        payment_intent_id: &str,
        now: i64,
    ) -> Result<bool, StripeDbError> {
        self.require_lease(job, now).await?;
        let payment = job.payload.work.payment().ok_or_else(invalid)?;
        if payment.method != "stripe_promptpay"
            || !stripe_id(payment_intent_id, "pi_")
            || payment
                .provider_id
                .as_deref()
                .is_some_and(|id| id != payment_intent_id)
        {
            return Err(invalid().into());
        }
        let row=sqlx::query("SELECT p.state,p.provider_received_at,p.provider_id FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE p.id=$1 AND p.sale_id=$2 AND p.company_id=$3 AND s.company_id=$3 AND s.branch_id=$4 AND s.currency=$5 AND p.stripe_account=$6 AND p.livemode=$7 AND p.method='stripe_promptpay' AND p.amount_minor=$8 FOR UPDATE OF p,s")
            .bind(&payment.payment_id).bind(&payment.sale_id).bind(&payment.company_id).bind(&payment.branch_id).bind(&payment.currency).bind(&payment.account_id).bind(payment.mode.live()).bind(payment.amount_minor).fetch_optional(&mut *self.connection).await?.ok_or_else(invalid)?;
        if row
            .try_get::<Option<i64>, _>("provider_received_at")?
            .is_some()
            || row.try_get::<String, _>("state")? == "succeeded"
        {
            return Ok(false);
        }
        if row
            .try_get::<Option<String>, _>("provider_id")?
            .as_deref()
            .is_some_and(|id| id != payment_intent_id)
        {
            return Err(invalid().into());
        }
        sqlx::query("UPDATE pos_payments SET state='cancelled',provider_id=COALESCE(provider_id,$1),version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4")
            .bind(payment_intent_id).bind(now).bind(&payment.payment_id).bind(&payment.company_id).execute(&mut *self.connection).await?;
        let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pos_payments WHERE sale_id=$1 AND company_id=$2 AND (state IN ('requested','pending','exception') OR (state='succeeded' AND amount_minor>refunded_minor)))")
            .bind(&payment.sale_id).bind(&payment.company_id).fetch_one(&mut *self.connection).await?;
        if !active {
            sqlx::query("DELETE FROM pos_reservations WHERE fulfillment_id IN(SELECT f.id FROM pos_fulfillments f JOIN pos_lines l ON l.fulfillment_id=f.id WHERE l.sale_id=$1 AND f.company_id=$2 AND f.state='draft')").bind(&payment.sale_id).bind(&payment.company_id).execute(&mut *self.connection).await?;
            sqlx::query("UPDATE pos_fulfillments SET reserved=false WHERE company_id=$2 AND state='draft' AND id IN(SELECT fulfillment_id FROM pos_lines WHERE sale_id=$1)").bind(&payment.sale_id).bind(&payment.company_id).execute(&mut *self.connection).await?;
            sqlx::query("UPDATE pos_sales SET state='open',version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND state='payment_pending'").bind(now).bind(&payment.sale_id).bind(&payment.company_id).execute(&mut *self.connection).await?;
        }
        let kind = match &job.payload.work {
            crate::application::stripe::StripeWork::PromptPay { .. } => "promptpay",
            crate::application::stripe::StripeWork::CheckPayment { .. } => "payment",
            crate::application::stripe::StripeWork::CancelPayment { .. } => "cancel",
            _ => return Err(invalid().into()),
        };
        self.store_result(job, &StoreResult {
            kind,
            source_id: &payment.payment_id,
            account: &payment.account_id,
            provider_id: payment_intent_id,
            evidence: &serde_json::json!({"state":"cancelled","paymentIntentId":payment_intent_id}),
            now,
        })
        .await?;
        Ok(true)
    }
    /// TS pos-stripe.ts:884-893 (requires_action QR + 30m expiry, enqueue
    /// check_payment) and :532-540 (canceled PI cancels the payment and
    /// releases unpaid reservations). Paid PI reuses the Paid evidence arm
    /// (composition -> record_paid_evidence) and is deliberately not handled.
    pub async fn record_promptpay_evidence(
        &mut self,
        job: &LeasedStripeWork,
        evidence: &crate::domain::stripe::StripePaymentEvidence,
        now: i64,
    ) -> Result<bool, StripeDbError> {
        match evidence {
            crate::domain::stripe::StripePaymentEvidence::PromptPayOpen { .. } => {
                self.record_promptpay_open(job, evidence, now).await
            }
            crate::domain::stripe::StripePaymentEvidence::PromptPayCancelled {
                payment_intent_id,
            } => {
                self.record_cancelled_promptpay(job, payment_intent_id, now)
                    .await
            }
            _ => Err(invalid().into()),
        }
    }
    pub async fn record_expired_checkout(
        &mut self,
        job: &LeasedStripeWork,
        session: &str,
        now: i64,
    ) -> Result<bool, StripeDbError> {
        self.require_lease(job, now).await?;
        let payment = job.payload.work.payment().ok_or_else(invalid)?;
        if !stripe_id(session, "cs_")
            || payment
                .provider_id
                .as_deref()
                .is_some_and(|id| id != session)
        {
            return Err(invalid().into());
        }
        let row=sqlx::query("SELECT p.state,p.provider_received_at,p.provider_id FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE p.id=$1 AND p.sale_id=$2 AND p.company_id=$3 AND s.company_id=$3 AND s.branch_id=$4 AND s.currency=$5 AND p.stripe_account=$6 AND p.livemode=$7 AND p.amount_minor=$8 FOR UPDATE OF p,s")
            .bind(&payment.payment_id).bind(&payment.sale_id).bind(&payment.company_id).bind(&payment.branch_id).bind(&payment.currency).bind(&payment.account_id).bind(payment.mode.live()).bind(payment.amount_minor).fetch_optional(&mut *self.connection).await?.ok_or_else(invalid)?;
        if row
            .try_get::<Option<i64>, _>("provider_received_at")?
            .is_some()
            || row.try_get::<String, _>("state")? == "succeeded"
        {
            return Ok(false);
        }
        if row
            .try_get::<Option<String>, _>("provider_id")?
            .as_deref()
            .is_some_and(|id| id != session)
        {
            return Err(invalid().into());
        }
        let cancel = matches!(
            job.payload.work,
            crate::application::stripe::StripeWork::CancelPayment { .. }
        );
        sqlx::query("UPDATE pos_payments SET state=$1,provider_id=COALESCE(provider_id,$2),version=version+1,updated_at=$3 WHERE id=$4 AND company_id=$5")
            .bind(if cancel{"cancelled"}else{"failed"}).bind(session).bind(now).bind(&payment.payment_id).bind(&payment.company_id).execute(&mut *self.connection).await?;
        let active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pos_payments WHERE sale_id=$1 AND company_id=$2 AND (state IN ('requested','pending','exception') OR (state='succeeded' AND amount_minor>refunded_minor)))")
            .bind(&payment.sale_id).bind(&payment.company_id).fetch_one(&mut *self.connection).await?;
        if !active {
            sqlx::query("DELETE FROM pos_reservations WHERE fulfillment_id IN(SELECT f.id FROM pos_fulfillments f JOIN pos_lines l ON l.fulfillment_id=f.id WHERE l.sale_id=$1 AND f.company_id=$2 AND f.state='draft')").bind(&payment.sale_id).bind(&payment.company_id).execute(&mut *self.connection).await?;
            sqlx::query("UPDATE pos_fulfillments SET reserved=false WHERE company_id=$2 AND state='draft' AND id IN(SELECT fulfillment_id FROM pos_lines WHERE sale_id=$1)").bind(&payment.sale_id).bind(&payment.company_id).execute(&mut *self.connection).await?;
            sqlx::query("UPDATE pos_sales SET state='open',version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND state='payment_pending'").bind(now).bind(&payment.sale_id).bind(&payment.company_id).execute(&mut *self.connection).await?;
        }
        let kind = match &job.payload.work {
            crate::application::stripe::StripeWork::Checkout { .. } => "checkout",
            crate::application::stripe::StripeWork::CheckPayment { .. } => "payment",
            crate::application::stripe::StripeWork::CancelPayment { .. } => "cancel",
            _ => return Err(invalid().into()),
        };
        self.store_result(job, &StoreResult {
            kind,
            source_id: &payment.payment_id,
            account: &payment.account_id,
            provider_id: session,
            evidence: &serde_json::json!({"state":"expired","sessionId":session}),
            now,
        })
        .await?;
        Ok(true)
    }
}

impl PgStripeWorkRepository<'_> {
    pub async fn record_refund_evidence(
        &mut self,
        job: &LeasedStripeWork,
        provider: &str,
        state: crate::domain::stripe::StripeRefundEvidence,
        now: i64,
    ) -> Result<(), StripeDbError> {
        self.require_lease(job, now).await?;
        use crate::application::stripe::StripeWork;
        let (payment, rp, amount, intent) = match &job.payload.work {
            StripeWork::Refund {
                payment,
                refund_payment_id,
                amount_minor,
                payment_intent_id,
                ..
            }
            | StripeWork::CheckRefund {
                payment,
                refund_payment_id,
                amount_minor,
                payment_intent_id,
                ..
            } => (payment, refund_payment_id, *amount_minor, payment_intent_id),
            _ => return Err(invalid().into()),
        };
        if !stripe_id(provider, "re_") {
            return Err(invalid().into());
        }
        let original=sqlx::query("SELECT rp.state,rp.provider_id,f.state refund_state FROM pos_refund_payments rp JOIN pos_payments p ON p.id=rp.payment_id JOIN pos_refunds f ON f.id=rp.refund_id WHERE rp.id=$1 AND p.id=$2 AND p.sale_id=$3 AND p.company_id=$4 AND f.company_id=$4 AND f.sale_id=p.sale_id AND p.state='succeeded' AND p.stripe_account=$5 AND p.livemode=$6 AND rp.amount_minor=$7 FOR UPDATE OF rp,p,f")
   .bind(rp).bind(&payment.payment_id).bind(&payment.sale_id).bind(&payment.company_id).bind(&payment.account_id).bind(payment.mode.live()).bind(amount).fetch_optional(&mut *self.connection).await?.ok_or_else(invalid)?;
        if original
            .try_get::<Option<String>, _>("provider_id")?
            .as_deref()
            .is_some_and(|id| id != provider)
        {
            return Err(invalid().into());
        }
        if original.try_get::<String, _>("state")? == "succeeded" {
            return Ok(());
        }
        if original.try_get::<String, _>("refund_state")? != "processing"
            || !matches!(
                original.try_get::<String, _>("state")?.as_str(),
                "requested" | "pending"
            )
        {
            return Err(invalid().into());
        }
        sqlx::query("UPDATE pos_refund_payments SET provider_id=$1,state=CASE WHEN $2 THEN 'failed' ELSE 'pending' END WHERE id=$3").bind(provider).bind(state==crate::domain::stripe::StripeRefundEvidence::Failed).bind(rp).execute(&mut *self.connection).await?;
        let name = match state {
            crate::domain::stripe::StripeRefundEvidence::Pending => "pending",
            crate::domain::stripe::StripeRefundEvidence::Succeeded => "succeeded",
            crate::domain::stripe::StripeRefundEvidence::Failed => "failed",
        };
        if state != crate::domain::stripe::StripeRefundEvidence::Pending
            || matches!(job.payload.work, StripeWork::Refund { .. })
        {
            self.store_result(job,&StoreResult{kind:"refund",source_id:rp,account:&payment.account_id,provider_id:provider,evidence:&serde_json::json!({"state":name,"paymentId":payment.payment_id,"paymentIntentId":intent,"amountMinor":amount,"currency":payment.currency}),now}).await?;
        }
        if state == crate::domain::stripe::StripeRefundEvidence::Pending
            && matches!(job.payload.work, StripeWork::Refund { .. })
        {
            let mut next = job.payload.clone();
            next.work = StripeWork::CheckRefund {
                payment: payment.clone(),
                refund_payment_id: rp.clone(),
                payment_intent_id: intent.clone(),
                amount_minor: amount,
                provider_id: provider.into(),
            };
            let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
                .fetch_one(&mut *self.connection)
                .await?;
            self.enqueue(&id, rp, &next, now).await?;
        }
        if state == crate::domain::stripe::StripeRefundEvidence::Failed {
            // Retain the approved reservation and liability for explicit reviewed recovery.
            sqlx::query("UPDATE pos_refunds SET state='exception',version=version+1 WHERE id=(SELECT refund_id FROM pos_refund_payments WHERE id=$1) AND state='processing'").bind(rp).execute(&mut *self.connection).await?;
        }
        Ok(())
    }
    pub async fn stored_refund_success(
        &mut self,
        job: &LeasedStripeWork,
        now: i64,
    ) -> Result<Option<String>, StripeDbError> {
        self.require_lease(job, now).await?;
        let rp = match &job.payload.work {
            crate::application::stripe::StripeWork::Refund {
                refund_payment_id, ..
            }
            | crate::application::stripe::StripeWork::CheckRefund {
                refund_payment_id, ..
            } => refund_payment_id,
            _ => return Ok(None),
        };
        let p = job.payload.work.payment().ok_or_else(invalid)?;
        Ok(sqlx::query_scalar("SELECT provider_id FROM pos_stripe_provider_results WHERE job_id=$1 AND source_id=$2 AND company_id=$3 AND account_id=$4 AND livemode=$5 AND evidence_json->>'state'='succeeded'")
   .bind(&job.id).bind(rp).bind(&p.company_id).bind(&p.account_id).bind(p.mode.live()).fetch_optional(&mut *self.connection).await?)
    }
    pub async fn refund_business_date(
        &mut self,
        job: &LeasedStripeWork,
        now: i64,
    ) -> Result<String, StripeDbError> {
        self.require_lease(job, now).await?;
        let rp = match &job.payload.work {
            crate::application::stripe::StripeWork::Refund {
                refund_payment_id, ..
            }
            | crate::application::stripe::StripeWork::CheckRefund {
                refund_payment_id, ..
            } => refund_payment_id,
            _ => return Err(invalid().into()),
        };
        Ok(sqlx::query_scalar("SELECT f.accounting_date FROM pos_refunds f JOIN pos_refund_payments rp ON rp.refund_id=f.id WHERE rp.id=$1 AND f.company_id=$2 FOR UPDATE OF f,rp").bind(rp).bind(&job.payload.actor.company_id).fetch_one(&mut *self.connection).await?)
    }
}

impl PgStripeWorkRepository<'_> {
    pub async fn record_pending_checkout(
        &mut self,
        job: &LeasedStripeWork,
        session: &str,
        now: i64,
    ) -> Result<(), StripeDbError> {
        self.require_lease(job, now).await?;
        let p = job.payload.work.payment().ok_or_else(invalid)?;
        if !stripe_id(session, "cs_") {
            return Err(invalid().into());
        }
        let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE p.id=$1 AND p.sale_id=$2 AND p.company_id=$3 AND s.company_id=$3 AND s.currency=$4 AND p.stripe_account=$5 AND p.livemode=$6 AND p.amount_minor=$7 AND (p.provider_id IS NULL OR p.provider_id=$8))")
   .bind(&p.payment_id).bind(&p.sale_id).bind(&p.company_id).bind(&p.currency).bind(&p.account_id).bind(p.mode.live()).bind(p.amount_minor).bind(session).fetch_one(&mut *self.connection).await?;
        if !valid {
            return Err(invalid().into());
        }
        sqlx::query("UPDATE pos_payments SET provider_id=$1,state='pending',version=version+1,updated_at=$2 WHERE id=$3 AND company_id=$4 AND state IN('requested','pending','exception') AND provider_received_at IS NULL").bind(session).bind(now).bind(&p.payment_id).bind(&p.company_id).execute(&mut *self.connection).await?;
        self.store_result(job,&StoreResult{kind:"checkout",source_id:&p.payment_id,account:&p.account_id,provider_id:session,evidence:&serde_json::json!({"state":"pending","sessionId":session,"amountMinor":p.amount_minor,"currency":p.currency}),now}).await?;
        let mut next = job.payload.clone();
        let mut payment = p.clone();
        payment.provider_id = Some(session.into());
        next.work = crate::application::stripe::StripeWork::CheckPayment { payment };
        let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
            .fetch_one(&mut *self.connection)
            .await?;
        self.enqueue(&id, &p.payment_id, &next, now).await?;
        Ok(())
    }
}

impl PgStripeWorkRepository<'_> {
    pub async fn accept_webhook(
        &mut self,
        company: &str,
        event: &crate::domain::stripe::VerifiedStripeEvent,
        now: i64,
    ) -> Result<(), StripeDbError> {
        self.ready().await?;
        let bound:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pos_connections WHERE company_id=$1 AND account_id=$2 AND livemode=$3 AND native_profile_json IS NOT NULL AND native_profile_verified_at IS NOT NULL)").bind(company).bind(event.account_id()).bind(event.mode().live()).fetch_one(&mut *self.connection).await?;
        if !bound {
            return Err(
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into(),
            );
        }
        let object = event.object();
        let object_id = object
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        // TS pos-stripe.ts:611-638 derives checkPayment for checkout.session.*
        // and payment_intent.*; the worker re-polls the provider (:524-566).
        let intent_event = event.event_type().starts_with("payment_intent.");
        let payment_event = intent_event
            || matches!(
                event.event_type(),
                "checkout.session.completed"
                    | "checkout.session.async_payment_succeeded"
                    | "checkout.session.expired"
            );
        let refund_event = matches!(
            event.event_type(),
            "refund.created" | "refund.updated" | "refund.failed"
        );
        // Native account.updated parity: the retained TS worker re-reads the
        // provider account and rebinds the connection profile. Here the
        // signed event only derives an owned stripe_native_refresh job from
        // the earliest connect/refresh intention for this Company+account,
        // so a provider replay derives the identical payload (enqueue is
        // conflict-checked on kind+record_id) and the worker revalidates
        // current authority and account metadata before saving.
        let account_event = event.event_type() == "account.updated";
        // Native deauthorized parity: the retained TS worker disconnects the
        // bound profile locally (no provider call, no derived job). Applying
        // the disconnect only when this event row is first inserted keeps an
        // exact provider replay from disconnecting a later reconnection or
        // bumping the version again, matching the TS event-job dedup.
        let deauthorized_event = event.event_type() == "account.application.deauthorized";
        // Native external_account parity: the retained TS worker rebinds the
        // connection profile on any account.external_account.* event. The
        // signed event object is the bank account/card itself, not the
        // connected account, so it derives the same stripe_native_refresh
        // intention as account.updated from the earliest connect/refresh
        // intention for this Company+account; the worker revalidates
        // current authority and account metadata before saving.
        let external_account_event = event.event_type().starts_with("account.external_account.");
        // Native settlement parity (TS pos-stripe.ts:659-663): payout.*
        // and charge.dispute.* events derive a stripe_native_settlement
        // job from the earliest connect/refresh intention for this
        // Company+account (the account arm's actor source); the worker
        // re-reads the payout/dispute and its balance transactions from
        // the provider before any settlement row or journal is written.
        let settlement_event = event.event_type().starts_with("payout.")
            || event.event_type().starts_with("charge.dispute.");
        // Native charge parity (TS :665-673): charge.succeeded derives
        // the same settlement job from the charge id; the worker reads
        // the charge's balance_transaction and settles that movement.
        let charge_event = event.event_type() == "charge.succeeded";
        if !payment_event
            && !refund_event
            && !account_event
            && !deauthorized_event
            && !external_account_event
            && !settlement_event
            && !charge_event
        {
            return Ok(());
        }
        if (account_event || deauthorized_event) && object_id != event.account_id() {
            return Err(invalid().into());
        }
        let object_valid = if external_account_event {
            stripe_id(object_id, "ba_") || stripe_id(object_id, "card_")
        } else {
            stripe_id(
                object_id,
                if intent_event {
                    "pi_"
                } else if payment_event {
                    "cs_"
                } else if refund_event {
                    "re_"
                } else if settlement_event {
                    if event.event_type().starts_with("payout.") {
                        "po_"
                    } else {
                        "dp_"
                    }
                } else if charge_event {
                    "ch_"
                } else {
                    "acct_"
                },
            )
        };
        if !object_valid {
            return Err(invalid().into());
        }
        let inserted = sqlx::query("INSERT INTO pos_stripe_events(id,account_id,livemode,company_id,event_type,payload_json,received_at,provider_created_at,native_verified) VALUES($1,$2,$3,$4,$5,$6,$7,$8,true) ON CONFLICT(id) DO NOTHING")
   .bind(event.id()).bind(event.account_id()).bind(event.mode().live()).bind(company).bind(event.event_type()).bind(object.to_string()).bind(now).bind(event.created_at()).execute(&mut *self.connection).await?.rows_affected();
        let exact:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pos_stripe_events WHERE id=$1 AND account_id=$2 AND livemode=$3 AND company_id=$4 AND event_type=$5 AND payload_json::jsonb=$6 AND provider_created_at=$7 AND native_verified=true)")
   .bind(event.id()).bind(event.account_id()).bind(event.mode().live()).bind(company).bind(event.event_type()).bind(object).bind(event.created_at()).fetch_one(&mut *self.connection).await?;
        if !exact {
            return Err(invalid().into());
        }
        // TS pos-stripe.ts:630-634: metadata.pos_payment_id -> payment row
        // scoped company/account/livemode; card PI events carry pi_ while
        // the payment stores cs_, so provider_id alone can never match.
        let metadata_payment_id = object
            .get("metadata")
            .and_then(|m| m.get("pos_payment_id"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let source = if payment_event {
            Some(sqlx::query("SELECT j.payload_json, p.provider_id AS payment_provider_id FROM pos_jobs j JOIN pos_payments p ON p.id=j.payload_json::jsonb->'work'->'payment'->>'paymentId' WHERE j.company_id=$1 AND p.company_id=$1 AND j.kind IN ('stripe_native_checkout','stripe_native_promptpay','stripe_native_check_payment') AND (p.provider_id=$2 OR p.id=$5) AND p.stripe_account=$3 AND p.livemode=$4 ORDER BY (p.provider_id=$2) DESC,j.created_at,j.id LIMIT 1")
   .bind(company).bind(object_id).bind(event.account_id()).bind(event.mode().live()).bind(metadata_payment_id).fetch_optional(&mut *self.connection).await?)
        } else if refund_event {
            Some(sqlx::query("SELECT j.payload_json FROM pos_jobs j JOIN pos_refund_payments rp ON rp.id=j.payload_json::jsonb->'work'->>'refund_payment_id' JOIN pos_payments p ON p.id=rp.payment_id WHERE j.company_id=$1 AND p.company_id=$1 AND j.kind='stripe_native_refund' AND rp.provider_id=$2 AND p.stripe_account=$3 AND p.livemode=$4 ORDER BY j.created_at,j.id LIMIT 1")
   .bind(company).bind(object_id).bind(event.account_id()).bind(event.mode().live()).fetch_optional(&mut *self.connection).await?)
        } else if account_event || external_account_event || settlement_event || charge_event {
            Some(sqlx::query("SELECT payload_json FROM pos_jobs WHERE company_id=$1 AND kind IN ('stripe_native_connect','stripe_native_refresh') AND (kind='stripe_native_connect' OR payload_json::jsonb->'work'->>'account_id'=$2) ORDER BY created_at,id LIMIT 1")
   .bind(company).bind(event.account_id()).fetch_optional(&mut *self.connection).await?)
        } else {
            // Deauthorized applies locally below; it derives no job.
            None
        };
        if deauthorized_event && inserted == 1 {
            sqlx::query("UPDATE pos_connections SET state='disconnected',charges_enabled=false,payouts_enabled=false,version=version+1 WHERE company_id=$1 AND account_id=$2 AND livemode=$3")
   .bind(company).bind(event.account_id()).bind(event.mode().live()).execute(&mut *self.connection).await?;
        }
        if let Some(source) = source.flatten() {
            let source_provider_id = if payment_event {
                source.try_get::<Option<String>, _>("payment_provider_id")?
            } else {
                None
            };
            let mut payload: StripeWorkPayload =
                serde_json::from_str(&source.try_get::<String, _>("payload_json")?)
                    .map_err(|_| invalid())?;
            payload.validate()?;
            use crate::application::stripe::StripeWork;
            payload.work = match payload.work {
                StripeWork::Checkout { mut payment, .. }
                | StripeWork::PromptPay { mut payment }
                | StripeWork::CheckPayment { mut payment }
                    if payment_event =>
                {
                    // TS :524-548 checkPayment polls pi_ only for PromptPay;
                    // card polls checkout/sessions/<stored cs_>, so a card
                    // payment_intent.* wake-up must keep cs_, never set pi_.
                    let session_id: Option<String> = source_provider_id
                        .as_deref()
                        .filter(|id| stripe_id(id, "cs_"))
                        .or_else(|| {
                            payment
                                .provider_id
                                .as_deref()
                                .filter(|id| stripe_id(id, "cs_"))
                        })
                        .map(Into::into);
                    if intent_event && payment.method != "stripe_promptpay" {
                        if let Some(cs) = session_id {
                            payment.provider_id = Some(cs);
                        }
                    } else {
                        payment.provider_id = Some(object_id.into());
                    }
                    StripeWork::CheckPayment { payment }
                }
                StripeWork::Refund {
                    payment,
                    refund_payment_id,
                    payment_intent_id,
                    amount_minor,
                    ..
                } if refund_event => StripeWork::CheckRefund {
                    payment,
                    refund_payment_id,
                    payment_intent_id,
                    amount_minor,
                    provider_id: object_id.into(),
                },
                StripeWork::Connect {
                    holding_slug,
                    return_url,
                    ..
                }
                | StripeWork::Refresh {
                    holding_slug,
                    return_url,
                    ..
                } if account_event || external_account_event => StripeWork::Refresh {
                    account_id: event.account_id().into(),
                    holding_slug,
                    return_url,
                    mode: event.mode(),
                },
                StripeWork::Connect { .. } | StripeWork::Refresh { .. }
                    if settlement_event || charge_event =>
                {
                    StripeWork::Settlement {
                        account_id: event.account_id().into(),
                        mode: event.mode(),
                        event_type: event.event_type().into(),
                        object_id: object_id.into(),
                    }
                }
                _ => return Err(invalid().into()),
            };
            let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
                .fetch_one(&mut *self.connection)
                .await?;
            self.enqueue(&id, &format!("event:{}", event.id()), &payload, now)
                .await?;
        }
        sqlx::query("UPDATE pos_stripe_events SET applied_at=COALESCE(applied_at,$1) WHERE id=$2 AND company_id=$3 AND native_verified=true").bind(now).bind(event.id()).bind(company).execute(&mut *self.connection).await?;
        Ok(())
    }

    /// Legacy host-webhook accept (TS `posStripeWebhook` holding
    /// transaction, application/pos-stripe.ts:455-459): insert the signed
    /// event, stamp `provider_created_at`, and enqueue the legacy `event`
    /// job for the legacy drain. Statement SQL mirrors the retained
    /// registry (`stripe_writeposstripeevents1_49`,
    /// `stripe_writeposstripeevents2_53`, `writePosJobs1` with the default
    /// `{}` payload). Both writes are conflict-do-nothing, so an exact
    /// provider replay is an acknowledged no-op. Unlike
    /// [`Self::accept_webhook`] (the native holding-scoped lane) this
    /// requires no native-bound connection, matching the TS control-route
    /// binding in `pos_stripe_routes`.
    pub async fn accept_host_webhook(
        &mut self,
        company: &str,
        event: &crate::domain::stripe::VerifiedStripeEvent,
        now: i64,
    ) -> Result<(), StripeDbError> {
        self.ready().await?;
        if company.is_empty() || company.chars().count() > 200 || now <= 0 {
            return Err(invalid().into());
        }
        sqlx::query("INSERT INTO pos_stripe_events(id,account_id,livemode,company_id,event_type,payload_json,received_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(id) DO NOTHING")
            .bind(event.id())
            .bind(event.account_id())
            .bind(event.mode().live())
            .bind(company)
            .bind(event.event_type())
            .bind(event.object().to_string())
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
        sqlx::query(
            "UPDATE pos_stripe_events SET provider_created_at=COALESCE(provider_created_at,$1) WHERE id=$2",
        )
        .bind(event.created_at())
        .bind(event.id())
        .execute(&mut *self.connection)
        .await?;
        let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
            .fetch_one(&mut *self.connection)
            .await?;
        sqlx::query("INSERT INTO pos_jobs(id,company_id,kind,record_id,payload_json,created_at) VALUES($1,$2,'event',$3,'{}',$4) ON CONFLICT(kind,record_id) DO NOTHING")
            .bind(id)
            .bind(company)
            .bind(event.id())
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::path_allowed;
    #[test]
    fn billing_payment_paths_are_admitted() {
        for path in [
            "billing_portal/sessions",
            "payment_methods",
            "customers/cus_Test123",
            "invoices/in_Test123",
            "checkout/sessions",
        ] {
            assert!(path_allowed(path), "{path}");
        }
    }
    #[test]
    fn billing_payment_paths_keep_id_guards() {
        for path in [
            "billing_portal",
            "billing_portal/sessions/extra",
            "billing_portal/other",
            "payment_methods/pm_Test123",
            "customers",
            "customers/acct_Test123",
            "customers/cus_",
            "customers/cus_Test-123",
            "customers/cus_Test123/extra",
            "invoices",
            "invoices/pi_Test123",
            "invoices/in_",
            "invoices/in_Test-123",
            "invoices/in_Test123/extra",
            "subscriptions/sub_Test123",
            "payment_methods?customer=cus_Test123",
        ] {
            assert!(!path_allowed(path), "{path}");
        }
    }
    #[test]
    fn existing_pos_paths_are_unchanged() {
        for path in [
            "accounts",
            "accounts/acct_Test123",
            "account_links",
            "refunds",
            "refunds/re_Test123",
            "checkout/sessions/cs_Test123",
            "checkout/sessions/cs_Test123/expire",
            "payment_intents/pi_Test123",
            "payment_intents/pi_Test123/cancel",
            "charges/ch_Test123",
            "payouts/po_Test123",
            "disputes/dp_Test123",
            "balance_transactions",
            "balance_transactions/txn_Test123",
            "events",
            "events/evt_Test123",
            "country_specs/TH",
        ] {
            assert!(path_allowed(path), "{path}");
        }
        for path in [
            "accounts/cus_Test123",
            "country_specs/th",
            "country_specs/THA",
            "events/pi_Test123",
            "",
            "/accounts",
            "accounts/",
            "accounts//acct_Test123",
        ] {
            assert!(!path_allowed(path), "{path}");
        }
    }
    #[test]
    fn promptpay_create_path_is_admitted_without_broadening() {
        assert!(path_allowed("payment_intents"));
        for path in [
            "payment_intents/",
            "payment_intents/pi_",
            "payment_intents/pi_Test-123",
            "payment_intents/pi_Test123/confirm",
            "payment_intents/pi_Test123/extra",
            "payment_intents/cancel",
            "payment_intent",
            "payment_intentss",
            "payment_intents?currency=thb",
            "/payment_intents",
            "PAYMENT_INTENTS",
        ] {
            assert!(!path_allowed(path), "{path}");
        }
    }
}
