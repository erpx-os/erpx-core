//! Stripe facts captured by the native POS owner. Provider evidence must match
//! the original Company, connected account, mode, currency and amount.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const STRIPE_API_VERSION: &str = "2025-02-24.acacia";
pub const MAX_PROVIDER_BODY: usize = 1024 * 1024;
pub const MAX_WEBHOOK_BODY: usize = 256 * 1024;
pub const MAX_PROVIDER_AGE_MS: i64 = 23 * 60 * 60 * 1000;

pub fn stripe_invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
pub fn provider_mismatch() -> BusinessError {
    stripe_invalid(
        "POS_STRIPE_EVIDENCE_MISMATCH",
        "The provider evidence does not match this POS payment.",
    )
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, BusinessError> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.chars().count() <= if key == "url" { 4096 } else { 512 })
        .ok_or_else(provider_mismatch)
}
fn integer(v: &Value, key: &str) -> Result<i64, BusinessError> {
    v.get(key)
        .and_then(Value::as_i64)
        .filter(|n| *n >= 0 && *n <= 9_007_199_254_740_991)
        .ok_or_else(provider_mismatch)
}
fn boolean(v: &Value, key: &str) -> Result<bool, BusinessError> {
    v.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(provider_mismatch)
}
pub fn stripe_id(value: &str, prefix: &str) -> bool {
    value.starts_with(prefix)
        && value.chars().count() > prefix.chars().count()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StripeMode {
    #[default]
    Test,
    Live,
}
impl StripeMode {
    pub fn live(self) -> bool {
        self == Self::Live
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StripeAccountProfile {
    pub account_id: String,
    pub country: String,
    pub settlement_currency: String,
    pub supported_presentment_currencies: Vec<String>,
    pub charges_enabled: bool,
    pub payouts_enabled: bool,
    pub card_enabled: bool,
    pub promptpay_enabled: bool,
    pub requirements: Vec<String>,
}
impl StripeAccountProfile {
    /// Country-spec evidence is fetched from Stripe, never from a request body.
    /// Account settlement currency is deliberately distinct from presentment.
    pub fn from_provider(
        account: &Value,
        spec: &Value,
        expected_account: &str,
    ) -> Result<Self, BusinessError> {
        if !stripe_id(expected_account, "acct_")
            || text(account, "id")? != expected_account
            || text(account, "object")? != "account"
        {
            return Err(provider_mismatch());
        }
        let country = text(account, "country")?;
        if country.chars().count() != 2
            || !country.bytes().all(|b| b.is_ascii_uppercase())
            || text(spec, "id")? != country
            || text(spec, "object")? != "country_spec"
        {
            return Err(provider_mismatch());
        }
        let currency = text(account, "default_currency")?;
        if currency.chars().count() != 3 || !currency.bytes().all(|b| b.is_ascii_lowercase()) {
            return Err(provider_mismatch());
        }
        let currencies = spec
            .get("supported_payment_currencies")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty() && a.len() <= 200)
            .ok_or_else(provider_mismatch)?;
        let mut supported = Vec::new();
        for v in currencies {
            let c = v
                .as_str()
                .filter(|c| c.chars().count() == 3 && c.bytes().all(|b| b.is_ascii_lowercase()))
                .ok_or_else(provider_mismatch)?;
            supported.push(c.to_ascii_uppercase());
        }
        supported.sort();
        supported.dedup();
        let requirements = account
            .get("requirements")
            .and_then(|r| r.get("currently_due"))
            .and_then(Value::as_array)
            .ok_or_else(provider_mismatch)?;
        if requirements.len() > 100 {
            return Err(provider_mismatch());
        }
        let requirements = requirements
            .iter()
            .map(|v| {
                v.as_str()
                    .filter(|s| !s.is_empty() && s.chars().count() <= 200)
                    .map(str::to_owned)
                    .ok_or_else(provider_mismatch)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let capabilities = account
            .get("capabilities")
            .and_then(Value::as_object)
            .ok_or_else(provider_mismatch)?;
        Ok(Self {
            account_id: expected_account.into(),
            country: country.into(),
            settlement_currency: currency.to_ascii_uppercase(),
            supported_presentment_currencies: supported,
            charges_enabled: boolean(account, "charges_enabled")?,
            payouts_enabled: boolean(account, "payouts_enabled")?,
            card_enabled: capabilities.get("card_payments").and_then(Value::as_str)
                == Some("active"),
            promptpay_enabled: capabilities
                .get("promptpay_payments")
                .and_then(Value::as_str)
                == Some("active"),
            requirements,
        })
    }
    pub fn require_tender(&self, currency: &str, method: &str) -> Result<(), BusinessError> {
        if !self.charges_enabled
            || !self
                .supported_presentment_currencies
                .iter()
                .any(|c| c == currency)
        {
            return Err(stripe_invalid(
                "POS_STRIPE_CURRENCY_UNAVAILABLE",
                "The connected account cannot accept this bill currency.",
            ));
        }
        match method {
            "stripe_card" if self.card_enabled => Ok(()),
            "stripe_promptpay"
                if self.country == "TH" && currency == "THB" && self.promptpay_enabled =>
            {
                Ok(())
            }
            _ => Err(stripe_invalid(
                "POS_TENDER_UNAVAILABLE",
                "This tender is not supported by the connected account and bill currency.",
            )),
        }
    }
}
fn default_stripe_method() -> String {
    "stripe_card".into()
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StripePaymentSnapshot {
    pub payment_id: String,
    pub sale_id: String,
    pub company_id: String,
    pub holding_id: String,
    pub holding_slug: String,
    pub branch_id: String,
    pub account_id: String,
    pub mode: StripeMode,
    pub currency: String,
    pub amount_minor: i64,
    pub sale_number: String,
    pub created_at: i64,
    pub provider_id: Option<String>,
    #[serde(default = "default_stripe_method")]
    pub method: String,
    #[serde(default)]
    pub payer_email: Option<String>,
}
impl StripePaymentSnapshot {
    pub fn validate(&self) -> Result<(), BusinessError> {
        for id in [
            &self.payment_id,
            &self.sale_id,
            &self.company_id,
            &self.holding_id,
            &self.holding_slug,
            &self.branch_id,
        ] {
            if id.is_empty()
                || id.chars().count() > 200
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':'))
            {
                return Err(provider_mismatch());
            }
        }
        if !stripe_id(&self.account_id, "acct_")
            || self.currency.chars().count() != 3
            || !self.currency.bytes().all(|b| b.is_ascii_uppercase())
            || self.amount_minor <= 0
            || self.amount_minor > 99_999_999_999
            || self.created_at <= 0
            || self.created_at > 9_007_199_168_340_991
            || self.sale_number.is_empty()
            || self.sale_number.chars().count() > 200
        {
            return Err(provider_mismatch());
        }
        match self.method.as_str() {
            "stripe_card" => {}
            // TS PI creation requires a payer email (pos-stripe.ts:884-886).
            "stripe_promptpay"
                if self.currency == "THB"
                    && self
                        .payer_email
                        .as_deref()
                        .is_some_and(|e| !e.is_empty() && e.chars().count() <= 254) => {}
            _ => return Err(provider_mismatch()),
        }
        Ok(())
    }
}
/// Constructed only by the signature-verifying inbound adapter or the POS
/// repository reloading an event it previously authenticated and persisted.
#[derive(Clone, Debug)]
pub struct VerifiedStripeEvent {
    pub(crate) id: String,
    pub(crate) account_id: String,
    pub(crate) mode: StripeMode,
    pub(crate) created_at: i64,
    pub(crate) event_type: String,
    pub(crate) object: Value,
}
impl VerifiedStripeEvent {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn account_id(&self) -> &str {
        &self.account_id
    }
    pub fn mode(&self) -> StripeMode {
        self.mode
    }
    pub fn created_at(&self) -> i64 {
        self.created_at
    }
    pub fn event_type(&self) -> &str {
        &self.event_type
    }
    pub fn object(&self) -> &Value {
        &self.object
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StripePaymentEvidence {
    Open {
        session_id: String,
        url: String,
        expires_at: i64,
    },
    Paid {
        session_id: String,
        payment_intent_id: String,
        paid_at: i64,
    },
    Expired {
        session_id: String,
    },
    Pending {
        session_id: String,
    },
    // TS pos-stripe.ts:884-893: a created PromptPay PaymentIntent in
    // requires_action carries the QR payload; expiry is creation + 30m.
    PromptPayOpen {
        payment_intent_id: String,
        qr_code: String,
        expires_at: i64,
    },
    PromptPayCancelled {
        payment_intent_id: String,
    },
}
/// A browser redirect carries no payment authority. Only a retrieved Checkout
/// session and verified provider event timestamp can establish paid evidence.
fn verify_checkout_at(
    snapshot: &StripePaymentSnapshot,
    session: &Value,
    paid_at: Option<i64>,
) -> Result<StripePaymentEvidence, BusinessError> {
    snapshot.validate()?;
    let id = text(session, "id")?;
    if !stripe_id(id, "cs_")
        || snapshot
            .provider_id
            .as_deref()
            .is_some_and(|expected| expected != id)
        || text(session, "object")? != "checkout.session"
        || text(session, "mode")? != "payment"
        || boolean(session, "livemode")? != snapshot.mode.live()
        || text(session, "currency")? != snapshot.currency.to_ascii_lowercase()
        || integer(session, "amount_total")? != snapshot.amount_minor
    {
        return Err(provider_mismatch());
    }
    let metadata = session.get("metadata").ok_or_else(provider_mismatch)?;
    for (key, value) in [
        ("pos_payment_id", &snapshot.payment_id),
        ("erpx_company_id", &snapshot.company_id),
        ("erpx_holding_id", &snapshot.holding_id),
    ] {
        if text(metadata, key)? != value {
            return Err(provider_mismatch());
        }
    }
    let state = text(session, "status")?;
    let payment = text(session, "payment_status")?;
    match (state, payment) {
        ("complete", "paid") => {
            let paid_at = paid_at.ok_or_else(|| {
                stripe_invalid(
                    "POS_STRIPE_PAYMENT_TIME_REQUIRED",
                    "A verified provider payment time is required.",
                )
            })?;
            let intent = text(session, "payment_intent")?;
            if !stripe_id(intent, "pi_") {
                return Err(provider_mismatch());
            }
            Ok(StripePaymentEvidence::Paid {
                session_id: id.into(),
                payment_intent_id: intent.into(),
                paid_at,
            })
        }
        ("open", "unpaid") => {
            let url = text(session, "url")?;
            if !stripe_hosted_url(url, "checkout.stripe.com") {
                return Err(provider_mismatch());
            }
            Ok(StripePaymentEvidence::Open {
                session_id: id.into(),
                url: url.to_owned(),
                expires_at: integer(session, "expires_at")?
                    .checked_mul(1000)
                    .ok_or_else(provider_mismatch)?,
            })
        }
        ("expired", "unpaid") => Ok(StripePaymentEvidence::Expired {
            session_id: id.into(),
        }),
        ("complete", "unpaid") => Ok(StripePaymentEvidence::Pending {
            session_id: id.into(),
        }),
        _ => Err(provider_mismatch()),
    }
}
pub fn verify_checkout(
    snapshot: &StripePaymentSnapshot,
    session: &Value,
    event: Option<&VerifiedStripeEvent>,
) -> Result<StripePaymentEvidence, BusinessError> {
    let time = if let Some(event) = event {
        if event.account_id() != snapshot.account_id
            || event.mode() != snapshot.mode
            || !matches!(
                event.event_type(),
                "checkout.session.completed" | "checkout.session.async_payment_succeeded"
            )
            || event.object().get("id").and_then(Value::as_str)
                != session.get("id").and_then(Value::as_str)
            || event.created_at() < snapshot.created_at / 1000 * 1000
        {
            return Err(provider_mismatch());
        }
        Some(event.created_at())
    } else {
        None
    };
    verify_checkout_at(snapshot, session, time)
}
/// Poll recovery uses a retrieved automatic-capture PaymentIntent and its
/// actual paid charge; neither a browser timestamp nor a made-up event is used.
pub fn verify_checkout_charge(
    snapshot: &StripePaymentSnapshot,
    session: &Value,
    intent: &Value,
    charge: &Value,
) -> Result<StripePaymentEvidence, BusinessError> {
    let pi = text(session, "payment_intent")?;
    if text(intent, "id")? != pi
        || text(intent, "object")? != "payment_intent"
        || text(intent, "status")? != "succeeded"
        || text(intent, "capture_method")? != "automatic"
        || integer(intent, "amount_received")? != snapshot.amount_minor
        || text(intent, "currency")? != snapshot.currency.to_ascii_lowercase()
        || boolean(intent, "livemode")? != snapshot.mode.live()
    {
        return Err(provider_mismatch());
    }
    let charge_id = text(intent, "latest_charge")?;
    if !stripe_id(charge_id, "ch_")
        || text(charge, "id")? != charge_id
        || text(charge, "object")? != "charge"
        || text(charge, "payment_intent")? != pi
        || text(charge, "status")? != "succeeded"
        || !boolean(charge, "paid")?
        || !boolean(charge, "captured")?
        || boolean(charge, "livemode")? != snapshot.mode.live()
        || integer(charge, "amount")? != snapshot.amount_minor
        || integer(charge, "amount_captured")? != snapshot.amount_minor
        || text(charge, "currency")? != snapshot.currency.to_ascii_lowercase()
    {
        return Err(provider_mismatch());
    }
    for object in [intent, charge] {
        let metadata = object.get("metadata").ok_or_else(provider_mismatch)?;
        for (key, value) in [
            ("pos_payment_id", &snapshot.payment_id),
            ("erpx_company_id", &snapshot.company_id),
            ("erpx_holding_id", &snapshot.holding_id),
        ] {
            if text(metadata, key)? != value {
                return Err(provider_mismatch());
            }
        }
    }
    let paid_at = integer(charge, "created")?
        .checked_mul(1000)
        .filter(|t| *t >= snapshot.created_at / 1000 * 1000)
        .ok_or_else(provider_mismatch)?;
    verify_checkout_at(snapshot, session, Some(paid_at))
}
/// TS pos-stripe.ts:407-437 (create), :524-546 (check/cancel) and
/// :884-893 (requires_action + QR): only a retrieved PaymentIntent
/// establishes PromptPay evidence; `paid_at` comes from its charge.
pub fn verify_promptpay_intent(
    snapshot: &StripePaymentSnapshot,
    intent: &Value,
    paid_at: Option<i64>,
    now: i64,
) -> Result<StripePaymentEvidence, BusinessError> {
    snapshot.validate()?;
    let id = text(intent, "id")?;
    if snapshot.method != "stripe_promptpay"
        || !stripe_id(id, "pi_")
        || snapshot
            .provider_id
            .as_deref()
            .is_some_and(|expected| expected != id)
        || text(intent, "object")? != "payment_intent"
        || boolean(intent, "livemode")? != snapshot.mode.live()
        || text(intent, "currency")? != snapshot.currency.to_ascii_lowercase()
        || integer(intent, "amount")? != snapshot.amount_minor
    {
        return Err(provider_mismatch());
    }
    let metadata = intent.get("metadata").ok_or_else(provider_mismatch)?;
    if text(metadata, "pos_payment_id")? != snapshot.payment_id {
        return Err(provider_mismatch());
    }
    match text(intent, "status")? {
        "succeeded" => {
            if integer(intent, "amount_received")? != snapshot.amount_minor {
                return Err(provider_mismatch());
            }
            let paid_at = paid_at
                .filter(|t| *t >= snapshot.created_at / 1000 * 1000)
                .ok_or_else(|| {
                    stripe_invalid(
                        "POS_STRIPE_PAYMENT_TIME_REQUIRED",
                        "A verified provider payment time is required.",
                    )
                })?;
            // Provider id for a PromptPay payment is the intent itself (TS
            // pos_payments.provider_id = pi.id); Paid.session_id carries it.
            Ok(StripePaymentEvidence::Paid {
                session_id: id.into(),
                payment_intent_id: id.into(),
                paid_at,
            })
        }
        "requires_action" => {
            let qr = intent
                .get("next_action")
                .and_then(|action| action.get("promptpay_display_qr_code"))
                .and_then(|qr| qr.get("data"))
                .and_then(Value::as_str)
                .filter(|qr| !qr.is_empty() && qr.chars().count() <= 4096)
                .ok_or_else(|| {
                    stripe_invalid(
                        "POS_PROMPTPAY_QR_UNAVAILABLE",
                        "The PromptPay QR code is unavailable from the provider.",
                    )
                })?;
            Ok(StripePaymentEvidence::PromptPayOpen {
                payment_intent_id: id.into(),
                qr_code: qr.to_owned(),
                expires_at: now
                    .checked_add(30 * 60 * 1000)
                    .ok_or_else(provider_mismatch)?,
            })
        }
        "canceled" => Ok(StripePaymentEvidence::PromptPayCancelled {
            payment_intent_id: id.into(),
        }),
        _ => Err(provider_mismatch()),
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StripeRefundEvidence {
    Pending,
    Succeeded,
    Failed,
}
pub fn verify_refund(
    refund: &Value,
    payment: &StripePaymentSnapshot,
    refund_payment_id: &str,
    payment_intent_id: &str,
    amount_minor: i64,
    provider_id: Option<&str>,
) -> Result<StripeRefundEvidence, BusinessError> {
    payment.validate()?;
    let id = text(refund, "id")?;
    if !stripe_id(payment_intent_id, "pi_") || text(refund, "payment_intent")? != payment_intent_id
    {
        return Err(provider_mismatch());
    }
    if !stripe_id(id, "re_")
        || provider_id.is_some_and(|expected| expected != id)
        || text(refund, "object")? != "refund"
        || integer(refund, "amount")? != amount_minor
        || amount_minor <= 0
        || amount_minor > payment.amount_minor
        || text(refund, "currency")? != payment.currency.to_ascii_lowercase()
        || text(
            refund.get("metadata").ok_or_else(provider_mismatch)?,
            "pos_refund_payment_id",
        )? != refund_payment_id
    {
        return Err(provider_mismatch());
    }
    let metadata = refund.get("metadata").ok_or_else(provider_mismatch)?;
    for (key, value) in [
        ("pos_payment_id", &payment.payment_id),
        ("erpx_company_id", &payment.company_id),
        ("erpx_holding_id", &payment.holding_id),
    ] {
        if text(metadata, key)? != value {
            return Err(provider_mismatch());
        }
    }
    match text(refund, "status")? {
        "succeeded" => Ok(StripeRefundEvidence::Succeeded),
        "pending" | "requires_action" => Ok(StripeRefundEvidence::Pending),
        "failed" | "canceled" => Ok(StripeRefundEvidence::Failed),
        _ => Err(provider_mismatch()),
    }
}

/// Provider-hosted links are data, not arbitrary redirect authority.
pub fn stripe_hosted_url(value: &str, host: &str) -> bool {
    value.chars().count() <= 4096
        && value.starts_with(&format!("https://{host}/"))
        && !value.bytes().any(|b| b <= 0x20 || b >= 0x7f || b == b'\\')
}

/// Supplied by the configured registered Holding composition, never by an API
/// command or a return URL parameter. Company and Holding are exact matches.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StripeRealm {
    pub holding_id: String,
    pub holding_slug: String,
    pub company_id: String,
    pub company_slug: String,
    pub origin: String,
    pub account_country: String,
    pub settlement_currency: String,
}
impl StripeRealm {
    pub fn validate(&self) -> Result<(), BusinessError> {
        for id in [
            &self.holding_id,
            &self.company_id,
            &self.holding_slug,
            &self.company_slug,
        ] {
            if id.is_empty()
                || id.chars().count() > 128
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err(provider_mismatch());
            }
        }
        let host = self
            .origin
            .strip_prefix("https://")
            .ok_or_else(provider_mismatch)?;
        if host.is_empty()
            || host.chars().count() > 253
            || !host
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
            || self.account_country.chars().count() != 2
            || !self.account_country.bytes().all(|b| b.is_ascii_uppercase())
            || self.settlement_currency.chars().count() != 3
            || !self
                .settlement_currency
                .bytes()
                .all(|b| b.is_ascii_uppercase())
        {
            return Err(provider_mismatch());
        }
        Ok(())
    }
    pub fn sale_return(&self, sale_id: &str) -> Result<String, BusinessError> {
        self.validate()?;
        if sale_id.is_empty()
            || sale_id.chars().count() > 200
            || !sale_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(provider_mismatch());
        }
        Ok(format!(
            "{}/api/v1/holdings/{}/pos/checkout/return",
            self.origin, self.holding_slug
        ))
    }
    pub fn settings_return(&self) -> Result<String, BusinessError> {
        self.validate()?;
        Ok(format!(
            "{}/pos/settings?company={}",
            self.origin, self.company_slug
        ))
    }
}
/// Connect OAuth state lifetime (TS `writePosOauthStates1` expiry of
/// `now + 600000` for `connection.oauth`).
pub const OAUTH_STATE_TTL_MS: i64 = 600_000;
pub const OAUTH_AUTHORIZE_BASE: &str = "https://connect.stripe.com/oauth/authorize";
pub const MAX_OAUTH_CODE_LEN: usize = 4096;

fn oauth_input_invalid() -> BusinessError {
    BusinessError::invalid("POS_COMMAND_INVALID", "Review the POS command fields.")
}

/// TS `connection.oauth` input: strict `{ livemode?: boolean }`, default false.
pub fn parse_oauth_begin_input(value: &Value) -> Result<bool, BusinessError> {
    let object = value.as_object().ok_or_else(oauth_input_invalid)?;
    if object.keys().any(|key| key != "livemode") {
        return Err(oauth_input_invalid());
    }
    match object.get("livemode") {
        None => Ok(false),
        Some(value) => value.as_bool().ok_or_else(oauth_input_invalid),
    }
}

/// TS callback states are `z.string().uuid()` values minted by `id()`.
pub fn valid_oauth_state(value: &str) -> bool {
    crate::domain::commands::valid_uuid(value)
}

fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let hex = value.get(index + 1..index + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                index += 3;
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// TS `oauthUrl`: `connect.stripe.com/oauth/authorize` with the fixed
/// `code`/`read_write`/TH/thb parameters. Production gate, secret presence
/// and client-id source remain composition facts supplied by the caller.
pub fn oauth_authorize_url(
    client_id: &str,
    callback_url: &str,
    state: &str,
) -> Result<String, BusinessError> {
    if client_id.is_empty()
        || client_id.chars().count() > 200
        || !client_id.bytes().all(|byte| byte > 0x20 && byte < 0x7f)
    {
        return Err(stripe_invalid(
            "POS_STRIPE_OAUTH_NOT_CONFIGURED",
            "Platform has not configured Connect OAuth",
        ));
    }
    if !valid_oauth_state(state)
        || callback_url.is_empty()
        || callback_url.chars().count() > 2048
        || !callback_url.starts_with("https://")
        || callback_url
            .bytes()
            .any(|byte| byte <= 0x20 || byte >= 0x7f)
        || !callback_url.ends_with("/pos/connect/callback")
    {
        return Err(oauth_input_invalid());
    }
    Ok(format!(
        "{OAUTH_AUTHORIZE_BASE}?response_type=code&client_id={}&scope=read_write&state={}&redirect_uri={}&stripe_user%5Bcountry%5D=TH&stripe_user%5Bcurrency%5D=thb",
        percent_encode(client_id),
        percent_encode(state),
        percent_encode(callback_url),
    ))
}

/// Structural guard for a backend-built authorize URL: exact Stripe host and
/// path, `state` bound to the minted state, fixed scope/country/currency and
/// a `connect/callback` redirect. Anything else fails closed.
pub fn valid_oauth_authorize_url(url: &str, state: &str) -> bool {
    let Some(query) = url.strip_prefix(&format!("{OAUTH_AUTHORIZE_BASE}?")) else {
        return false;
    };
    if query.is_empty() || query.chars().count() > 4096 {
        return false;
    }
    let mut seen: Vec<&str> = Vec::new();
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            return false;
        };
        let (Some(key), Some(value)) = (percent_decode(key), percent_decode(value)) else {
            return false;
        };
        let expected: Option<&str> = match key.as_str() {
            "response_type" => Some("code"),
            "scope" => Some("read_write"),
            "state" => Some(state),
            "stripe_user[country]" => Some("TH"),
            "stripe_user[currency]" => Some("thb"),
            "client_id" | "redirect_uri" => None,
            _ => return false,
        };
        if seen.contains(&key.as_str()) {
            return false;
        }
        seen.push(match key.as_str() {
            "response_type" => "response_type",
            "client_id" => "client_id",
            "scope" => "scope",
            "state" => "state",
            "redirect_uri" => "redirect_uri",
            "stripe_user[country]" => "stripe_user[country]",
            _ => "stripe_user[currency]",
        });
        if let Some(want) = expected {
            if value != want {
                return false;
            }
        } else if key == "client_id"
            && (value.is_empty()
                || value.chars().count() > 200
                || !value.bytes().all(|byte| byte > 0x20 && byte < 0x7f))
        {
            return false;
        } else if key == "redirect_uri" {
            let path_ok = value.starts_with("https://")
                && value.ends_with("/pos/connect/callback")
                && value
                    .bytes()
                    .all(|byte| byte > 0x20 && byte < 0x7f);
            if !path_ok || value.chars().count() > 2048 {
                return false;
            }
        }
    }
    seen.len() == 7
}

/// Parsed TS `connect/callback` query: `state` (uuid) and `code` (non-empty).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConnectCallback {
    pub state: String,
    pub code: String,
}

/// Mirrors the TS GET fences in order: any `error` parameter cancels first,
/// then the uuid `state` and non-empty `code` are required exactly once.
pub fn parse_connect_callback(query: Option<&str>) -> Result<ConnectCallback, BusinessError> {
    let invalid = || BusinessError::invalid("VALIDATION_FAILED", "Invalid input.");
    let query = query.filter(|value| !value.is_empty()).ok_or_else(invalid)?;
    let mut state: Option<String> = None;
    let mut code: Option<String> = None;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = percent_decode(key).ok_or_else(invalid)?;
        if key == "error" {
            return Err(BusinessError::invalid(
                "STRIPE_CONNECT_CANCELLED",
                "Connection was cancelled. Start again from POS settings.",
            ));
        }
        let value = percent_decode(value).ok_or_else(invalid)?;
        match key.as_str() {
            "state" if state.is_none() => state = Some(value),
            "code" if code.is_none() => code = Some(value),
            _ => return Err(invalid()),
        }
    }
    let state = state.filter(|value| valid_oauth_state(value)).ok_or_else(invalid)?;
    let code = code
        .filter(|value| {
            !value.is_empty()
                && value.chars().count() <= MAX_OAUTH_CODE_LEN
                && value.bytes().all(|byte| byte > 0x20 && byte < 0x7f)
        })
        .ok_or_else(invalid)?;
    Ok(ConnectCallback { state, code })
}

/// TS `bindAccount` connection state: `ready` only when charges and
/// payouts are enabled, a usable THB bank account exists, and the payout
/// interval is daily; otherwise `onboarding`.
pub fn oauth_connection_state(
    charges_enabled: bool,
    payouts_enabled: bool,
    thb_bank_ready: bool,
    payout_interval: Option<&str>,
) -> &'static str {
    if charges_enabled && payouts_enabled && thb_bank_ready && payout_interval == Some("daily") {
        "ready"
    } else {
        "onboarding"
    }
}

#[derive(Clone, Debug)]
pub struct StripeConnectionSnapshot {
    pub profile: StripeAccountProfile,
    pub mode: StripeMode,
    pub version: i64,
}

#[derive(Clone, Debug)]
pub struct StripePaidPaymentFacts {
    pub id: String,
    pub sale_id: String,
    pub state: String,
    pub amount_minor: i64,
    pub version: i64,
    pub finance_payment_id: Option<String>,
}

/// POS source facts for a verified provider refund, read under the same unit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StripeRefundPaymentFacts {
    pub refund_id: String,
    pub state: String,
    pub amount_minor: i64,
    pub finance_payment_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::oauth_connection_state;

    #[test]
    fn oauth_connection_state_requires_all_ready_facts() {
        assert_eq!(
            oauth_connection_state(true, true, true, Some("daily")),
            "ready"
        );
        assert_eq!(
            oauth_connection_state(false, true, true, Some("daily")),
            "onboarding"
        );
        assert_eq!(
            oauth_connection_state(true, false, true, Some("daily")),
            "onboarding"
        );
        assert_eq!(
            oauth_connection_state(true, true, false, Some("daily")),
            "onboarding"
        );
        assert_eq!(
            oauth_connection_state(true, true, true, Some("weekly")),
            "onboarding"
        );
        assert_eq!(oauth_connection_state(true, true, true, None), "onboarding");
    }
}
