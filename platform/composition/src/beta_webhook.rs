//! Composition binds for the Billing owner's beta Stripe webhook ingress.
//!
//! Postgres counterpart of the TypeScript `nativeBetaBilling` ports
//! (`modules/billing/server/src/adapters/beta-billing.ts`): every bind runs
//! on the control pool (`pools[0]`, the TS `CONTROL_DB`) with the owner SQL
//! from `billing_owner_write` (`?` placeholders become `$n`). The router
//! path needs only [`BetaWebhookBindBackend`] as [`BetaWebhookBackend`];
//! [`BetaLegacyApplyBackend`] and [`BetaStripeSubscriptionRetriever`] serve
//! the jobs drain ([`drain_legacy_beta_events`], which calls
//! `apply_legacy_stripe_event`). Secrets are the platform
//! beta pair `STRIPE_WEBHOOK_SECRET` / `STRIPE_SECRET_KEY`, read unset as
//! `None` and set-empty as `Some("")` exactly like TS env access; the POS
//! `POS_STRIPE_*` pair is never consulted here.
use erpx_billing_server::public::beta_webhook_http::{
    BetaApplyFacts, BetaLegacyApplyBackend, BetaStripeEvent, BetaSubscription,
    BetaSubscriptionRetriever, BetaWebhookBackend, BetaWebhookFuture, BetaWebhookTarget,
    apply_legacy_stripe_event,
};
use erpx_billing_server::public::jobs::ATTENTION_ATTEMPTS;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseBinding, DatabaseManifest, DatabasePool, PoolLimits, connect_pool,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, TimestampMillis};
use std::{path::Path, sync::Arc, time::Duration, time::SystemTime};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_UNAVAILABLE",
        "Beta billing is temporarily unavailable.",
    )
}

fn not_configured() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_NOT_CONFIGURED",
        "Test billing is not configured. Beta remains free.",
    )
}

/// Control-pool binds for the beta inbox (`stripe_inbox`) and legacy
/// billing row (`beta_billing`): `beta_enqueue_event`, `beta_inbox_state`,
/// `beta_legacy_customer`, `beta_ignore_event`, and the batched
/// `beta_apply_subscription` + `beta_apply_event` pair.
pub struct BetaWebhookBindBackend {
    control: DatabasePool,
}

impl BetaWebhookBindBackend {
    pub fn new(control: DatabasePool) -> Self {
        Self { control }
    }
}

impl BetaWebhookBackend for BetaWebhookBindBackend {
    fn enqueue_event<'a>(
        &'a self,
        event: &'a BetaStripeEvent,
        raw: &'a str,
    ) -> BetaWebhookFuture<'a, ()> {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO stripe_inbox(id,event_type,created_at,payload_json) VALUES($1,$2,$3,$4) ON CONFLICT DO NOTHING",
            )
            .bind(&event.id)
            .bind(&event.event_type)
            .bind(event.created)
            .bind(raw)
            .execute(self.control.raw())
            .await
            .map_err(|_| unavailable())?;
            Ok(())
        })
    }
}

impl BetaLegacyApplyBackend for BetaWebhookBindBackend {
    fn inbox_state<'a>(&'a self, event_id: &'a str) -> BetaWebhookFuture<'a, Option<String>> {
        Box::pin(async move {
            sqlx::query_scalar::<_, String>("SELECT state FROM stripe_inbox WHERE id=$1")
                .bind(event_id)
                .fetch_optional(self.control.raw())
                .await
                .map_err(|_| unavailable())
        })
    }

    fn legacy_customer<'a>(
        &'a self,
        customer_id: &'a str,
    ) -> BetaWebhookFuture<'a, Option<String>> {
        Box::pin(async move {
            sqlx::query_scalar::<_, String>(
                "SELECT holding_id FROM beta_billing WHERE customer_id=$1",
            )
            .bind(customer_id)
            .fetch_optional(self.control.raw())
            .await
            .map_err(|_| unavailable())
        })
    }

    fn ignore_event<'a>(&'a self, event_id: &'a str, now_ms: i64) -> BetaWebhookFuture<'a, ()> {
        Box::pin(async move {
            sqlx::query("UPDATE stripe_inbox SET state='ignored',applied_at=$1 WHERE id=$2")
                .bind(now_ms)
                .bind(event_id)
                .execute(self.control.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn apply_event<'a>(&'a self, facts: &'a BetaApplyFacts) -> BetaWebhookFuture<'a, ()> {
        Box::pin(async move {
            // TS `db.batch([beta_apply_subscription, beta_apply_event])`:
            // both writes commit or neither does. A `None` current maps to
            // the TS defaults (null id/period end, `free_beta` status);
            // `current_period_end` is BIGINT epoch seconds in control.
            let subscription_id = facts.current.as_ref().map(|current| current.id.clone());
            let status = facts
                .current
                .as_ref()
                .map_or_else(|| "free_beta".to_owned(), |current| current.status.clone());
            let current_period_end = facts
                .current
                .as_ref()
                .and_then(|current| current.current_period_end)
                .map(|period_end| period_end as i64);
            let mut transaction = self
                .control
                .raw()
                .begin()
                .await
                .map_err(|_| unavailable())?;
            sqlx::query(
                "UPDATE beta_billing SET subscription_id=$1,status=$2,current_period_end=$3,last_event_at=$4,updated_at=$5 WHERE holding_id=$6 AND last_event_at<=$7",
            )
            .bind(subscription_id)
            .bind(status)
            .bind(current_period_end)
            .bind(facts.event_created)
            .bind(facts.updated_at)
            .bind(&facts.holding_id)
            .bind(facts.event_created)
            .execute(&mut *transaction)
            .await
            .map_err(|_| unavailable())?;
            sqlx::query("UPDATE stripe_inbox SET state='applied',applied_at=$1 WHERE id=$2")
                .bind(facts.applied_at)
                .bind(&facts.event_id)
                .execute(&mut *transaction)
                .await
                .map_err(|_| unavailable())?;
            transaction.commit().await.map_err(|_| unavailable())
        })
    }
}

/// `GET https://api.stripe.com/v1/<path>` retriever for the jobs drain:
/// `sk_test_`-gated (else 503 `BILLING_NOT_CONFIGURED`), 15 s timeout,
/// `Stripe-Version: 2025-02-24.acacia`; non-2xx or transport failure maps
/// to 503 `BILLING_UNAVAILABLE`. The response must be an object whose
/// `data`, when present, is an array of schema-valid subscription items
/// (`legacyStripeObjectSchema`); any invalid shape fails closed with
/// 503 `BILLING_UNAVAILABLE` so the drain retries, while a missing
/// `data` yields an empty list.
pub struct BetaStripeSubscriptionRetriever {
    secret_key: Option<String>,
    client: reqwest::Client,
}

impl BetaStripeSubscriptionRetriever {
    pub fn new(secret_key: Option<String>) -> Result<Self, BusinessError> {
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|_| unavailable())?
        .with_root_certificates(rustls::RootCertStore::from_iter(
            webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
        ))
        .with_no_client_auth();
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .referer(false)
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(5))
            .pool_max_idle_per_host(2)
            .build()
            .map_err(|_| unavailable())?;
        Ok(Self { secret_key, client })
    }
}

fn beta_subscription(value: &serde_json::Value) -> Option<BetaSubscription> {
    let object = value.as_object()?;
    let current_period_end = match object.get("current_period_end") {
        None | Some(serde_json::Value::Null) => None,
        Some(period_end) => Some(period_end.as_f64()?),
    };
    Some(BetaSubscription {
        id: object.get("id")?.as_str()?.to_owned(),
        livemode: object.get("livemode")?.as_bool()?,
        created: object.get("created")?.as_f64()?,
        status: object.get("status")?.as_str()?.to_owned(),
        current_period_end,
    })
}

fn beta_subscriptions(value: &serde_json::Value) -> Result<Vec<BetaSubscription>, BusinessError> {
    let object = value.as_object().ok_or_else(unavailable)?;
    if object.get("id").is_some_and(|v| !v.is_string())
        || object.get("url").is_some_and(|v| !v.is_string())
        || object.get("livemode").is_some_and(|v| !v.is_boolean())
    {
        return Err(unavailable());
    }
    match object.get("data") {
        None => Ok(Vec::new()),
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .map(|item| beta_subscription(item).ok_or_else(unavailable))
            .collect(),
        Some(_) => Err(unavailable()),
    }
}

impl BetaSubscriptionRetriever for BetaStripeSubscriptionRetriever {
    fn retrieve<'a>(&'a self, path: &'a str) -> BetaWebhookFuture<'a, Vec<BetaSubscription>> {
        Box::pin(async move {
            let secret = self
                .secret_key
                .as_deref()
                .filter(|secret| secret.starts_with("sk_test_"))
                .ok_or_else(not_configured)?;
            let mut authorization =
                reqwest::header::HeaderValue::from_str(&format!("Bearer {secret}"))
                    .map_err(|_| unavailable())?;
            authorization.set_sensitive(true);
            let response = self
                .client
                .get(format!("https://api.stripe.com/v1/{path}"))
                .header(reqwest::header::AUTHORIZATION, authorization)
                .header("Stripe-Version", "2025-02-24.acacia")
                .send()
                .await
                .map_err(|_| unavailable())?;
            if !response.status().is_success() {
                return Err(unavailable());
            }
            let value: serde_json::Value = response.json().await.map_err(|_| unavailable())?;
            beta_subscriptions(&value)
        })
    }
}

/// Unconditional beta webhook target: secrets come from the process
/// environment (`STRIPE_WEBHOOK_SECRET`, `STRIPE_SECRET_KEY`; unset ->
/// `None`, set-empty -> `Some("")`, mirroring TS env access so the owner
/// keeps answering 400 instead of the route disappearing).
pub fn beta_webhook_target(
    control: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
) -> BetaWebhookTarget {
    BetaWebhookTarget {
        webhook_secret: std::env::var("STRIPE_WEBHOOK_SECRET").ok(),
        secret_key: std::env::var("STRIPE_SECRET_KEY").ok(),
        clock,
        backend: Arc::new(BetaWebhookBindBackend::new(control)),
    }
}

/// Pending legacy-only inbox rows (TS `billing_rd_legacy_events`): pending,
/// due, and no `billing_accounts` customer match — rows whose customer
/// matches a billing account belong to the per-Holding billing drain, not
/// this one. No `ORDER BY` in TS; kept verbatim. Columns narrowed to the
/// two the TS `BillingInboxRow` reads.
const LEGACY_EVENTS_SQL: &str = "SELECT id,payload_json FROM stripe_inbox WHERE state='pending' AND next_at<=$1 AND (attempts<$2 OR last_error IS NULL) AND NOT EXISTS(SELECT 1 FROM billing_accounts a WHERE a.customer_id=stripe_inbox.payload_json::jsonb #>> '{data,object,customer}') LIMIT 20";

/// TS `jobs_retry_legacy_event` bind (`$n` form): attempts+1, reschedule,
/// record the error. No state guard in TS; an applied row keeps its state.
const RETRY_LEGACY_SQL: &str =
    "UPDATE stripe_inbox SET attempts=attempts+1,next_at=$1,last_error=$2 WHERE id=$3";

/// One drain pass counts. `acknowledged` covers applied, ignored, and
/// non-pending no-ops alike (owner `apply_legacy_stripe_event` returns
/// `Ok` for all three, TS `{received:true}`); the applied/ignored split
/// is observable only in `stripe_inbox.state`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BetaLegacyDrainReport {
    pub examined: usize,
    pub acknowledged: usize,
    pub retried: usize,
}

fn parse_inbox_payload(payload_json: &str) -> Option<BetaStripeEvent> {
    let value: serde_json::Value = serde_json::from_str(payload_json).ok()?;
    BetaStripeEvent::from_value(value)
}

/// Drain one bounded pass (LIMIT 20) of legacy-only pending beta events
/// on the control pool: the TS `drainBilling` legacy tail
/// (`application/jobs.ts` legacy loop) against the landed binds. Any
/// per-row failure (payload parse, retriever, live-subscription
/// rejection, bind error) reschedules that row at `now+60_000` with
/// `last_error='STRIPE_RECONCILIATION_REQUIRED'` exactly as TS, and the
/// pass continues; a failed retry bind aborts the pass. The retriever
/// client is built only when the selection is non-empty.
pub async fn drain_legacy_beta_events(
    control: &DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<BetaLegacyDrainReport, BusinessError> {
    let now = clock.now().get();
    let rows: Vec<(String, String)> = sqlx::query_as(LEGACY_EVENTS_SQL)
        .bind(now)
        .bind(ATTENTION_ATTEMPTS)
        .fetch_all(control.raw())
        .await
        .map_err(|_| unavailable())?;
    let mut report = BetaLegacyDrainReport {
        examined: rows.len(),
        acknowledged: 0,
        retried: 0,
    };
    if rows.is_empty() {
        return Ok(report);
    }
    let backend = BetaWebhookBindBackend::new(control.clone());
    let retriever = BetaStripeSubscriptionRetriever::new(std::env::var("STRIPE_SECRET_KEY").ok())?;
    for (event_id, payload_json) in &rows {
        let outcome = match parse_inbox_payload(payload_json) {
            Some(event) => {
                apply_legacy_stripe_event(&event, &backend, &retriever, clock.as_ref()).await
            }
            None => Err(unavailable()),
        };
        match outcome {
            Ok(()) => report.acknowledged += 1,
            Err(_) => {
                sqlx::query(RETRY_LEGACY_SQL)
                    .bind(now + 60_000)
                    .bind("STRIPE_RECONCILIATION_REQUIRED")
                    .bind(event_id)
                    .execute(control.raw())
                    .await
                    .map_err(|_| unavailable())?;
                report.retried += 1;
            }
        }
    }
    Ok(report)
}

struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
                .try_into()
                .unwrap_or(i64::MAX),
        )
    }
}

/// CLI entry: `beta-webhook-legacy-worker --once --database-manifest
/// <path>`. Opens only the control pool from the reviewed jobs manifest
/// (no Holding attestation: the inbox is control-owned) and drains one
/// pass. The native jobs supervisor runs the same drain every cycle.
pub async fn run_once_file(path: &Path) -> Result<String, &'static str> {
    if !path.is_absolute() {
        return Err("BETA_WEBHOOK_DRAIN_ABSOLUTE_MANIFEST_REQUIRED");
    }
    let manifest = DatabaseManifest::load(path)
        .await
        .map_err(|_| "BETA_WEBHOOK_DRAIN_MANIFEST_INVALID")?;
    let config = manifest
        .database(DatabaseBinding::ControlWrite)
        .map_err(|_| "BETA_WEBHOOK_DRAIN_CONTROL_INVALID")?;
    let control = connect_pool(
        &config,
        PoolLimits {
            max_connections: 1,
            acquire_timeout: Duration::from_secs(5),
        },
    )
    .await
    .map_err(|_| "BETA_WEBHOOK_DRAIN_DATABASE_UNAVAILABLE")?;
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(SystemClock);
    let report = drain_legacy_beta_events(&control, clock)
        .await
        .map_err(|_| "BETA_WEBHOOK_DRAIN_FAILED")?;
    control.close().await;
    Ok(serde_json::json!({
        "worker": "beta-webhook-legacy",
        "examined": report.examined,
        "acknowledged": report.acknowledged,
        "retried": report.retried,
    })
    .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn subscription_item_requires_schema_fields() {
        let valid = beta_subscription(&json!({
            "id": "sub_1", "livemode": false, "created": 1735689600,
            "status": "active", "current_period_end": 1735689600
        }))
        .expect("schema-valid item");
        assert_eq!(valid.current_period_end, Some(1735689600.0));
        assert!(beta_subscription(&json!({"id": "sub_1"})).is_none());
        assert!(
            beta_subscription(&json!({
                "id": "sub_1", "livemode": false, "created": 1, "status": "active",
                "current_period_end": "never"
            }))
            .is_none()
        );
        let no_period = beta_subscription(&json!({
            "id": "sub_1", "livemode": true, "created": 1, "status": "trialing",
            "current_period_end": null
        }))
        .expect("nullable period end");
        assert_eq!(no_period.current_period_end, None);
    }

    #[test]
    fn subscription_list_fails_closed_on_invalid_shape() {
        let valid_item = json!({
            "id": "sub_1", "livemode": true, "created": 2, "status": "active"
        });
        assert!(beta_subscriptions(&json!({}))
            .expect("missing data")
            .is_empty());
        assert!(beta_subscriptions(&json!({"data": []}))
            .expect("empty data")
            .is_empty());
        assert_eq!(
            beta_subscriptions(&json!({"data": [valid_item.clone()]}))
                .expect("valid item")
                .len(),
            1
        );
        assert_eq!(
            beta_subscriptions(&json!({"data": null}))
                .expect_err("null data")
                .code,
            "BILLING_UNAVAILABLE"
        );
        assert!(beta_subscriptions(&json!({"data": {}})).is_err());
        assert!(beta_subscriptions(&json!("sub_1")).is_err());
        assert!(beta_subscriptions(&json!([])).is_err());
        assert!(beta_subscriptions(&json!({"data": [null]})).is_err());
        assert!(beta_subscriptions(&json!({"data": [{"id": "sub_1"}]})).is_err());
        assert!(beta_subscriptions(&json!({"id": 1})).is_err());
        assert!(beta_subscriptions(&json!({"url": 1})).is_err());
        assert!(beta_subscriptions(&json!({"livemode": 1})).is_err());
        assert!(beta_subscriptions(&json!({"id": null})).is_err());
        assert!(beta_subscriptions(&json!({"url": null})).is_err());
        assert!(beta_subscriptions(&json!({"livemode": null})).is_err());
        assert!(beta_subscriptions(&json!({"url": 123, "data": [valid_item.clone()]})).is_err());
        assert!(
            beta_subscriptions(&json!({
                "id": "cus_1", "url": "https://example.com", "livemode": false, "data": []
            }))
            .expect("valid top-level fields")
            .is_empty()
        );
        assert!(beta_subscriptions(&json!({"data": [valid_item, {"id": "sub_2"}]})).is_err());
    }

    #[test]
    fn inbox_payload_parse_requires_event_shape() {
        let event = parse_inbox_payload(
            r#"{"id":"evt_1","type":"invoice.paid","created":100,"data":{"object":{"customer":"cus_1"}}}"#,
        )
        .expect("valid payload");
        assert_eq!(event.id, "evt_1");
        assert_eq!(event.customer(), Some("cus_1"));
        assert!(parse_inbox_payload("not json").is_none());
        assert!(parse_inbox_payload(r#"{"id":"evt_1"}"#).is_none());
    }

    #[test]
    fn legacy_drain_sql_keeps_ts_selection_and_retry_shape() {
        assert!(LEGACY_EVENTS_SQL.contains("state='pending' AND next_at<=$1"));
        assert!(LEGACY_EVENTS_SQL.contains("(attempts<$2 OR last_error IS NULL)"));
        assert_eq!(ATTENTION_ATTEMPTS, 5);
        assert!(LEGACY_EVENTS_SQL.contains("NOT EXISTS(SELECT 1 FROM billing_accounts a"));
        assert!(LEGACY_EVENTS_SQL.ends_with("LIMIT 20"));
        assert_eq!(
            RETRY_LEGACY_SQL,
            "UPDATE stripe_inbox SET attempts=attempts+1,next_at=$1,last_error=$2 WHERE id=$3"
        );
    }
}
