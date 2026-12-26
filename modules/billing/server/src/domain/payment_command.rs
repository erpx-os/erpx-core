//! Native Billing Stripe link and payment-mode commands: `portal`,
//! `setup`, `resolve-legacy`, `payment-mode`.
//!
//! These are the last four actions the retained TypeScript `billingCommand`
//! still executed on the `/api/v1/platform/billing` catch-all (and its
//! Holding twin): non-admin actions, so a platform administrator may run
//! them for any customer Holding and a Holding owner only for their own.
//! None is in the retained `adminActions` set. `portal` and
//! `resolve-legacy` are the same retained branch (a Billing Portal
//! session); `setup` opens a Checkout setup session; `payment-mode`
//! switches manual/auto payment, retaining a consented card for auto or
//! pausing open automatic invoices and withdrawing consent for manual.
//!
//! All provider steps are composition ports in the application layer.
//! This module owns only the pure judgements: input validation, the
//! retained Stripe session-link allow-list, the test-card judgement and
//! the exact receipt result shape (`{ok:true}` or `{ok:true,url}`).
use super::actor::BillingActor;
use super::command::{js_trim, request_invalid, source_invalid, valid_reason};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, HoldingId};
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Portal {
    pub key: CommandKey,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct Setup {
    pub key: CommandKey,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct ResolveLegacy {
    pub key: CommandKey,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct PaymentMode {
    pub key: CommandKey,
    pub expected_version: i64,
    pub reason: String,
    pub payment_mode: Option<String>,
    pub consent: Option<bool>,
}

#[derive(Clone, Debug)]
pub enum PaymentCommand {
    Portal(Portal),
    Setup(Setup),
    ResolveLegacy(ResolveLegacy),
    PaymentMode(PaymentMode),
}

/// The branch a validated command takes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ValidatedPaymentCommand {
    /// `portal`, `setup` or `resolve-legacy`: mint one Stripe link.
    Link,
    /// `payment-mode` manual: pause open automatic invoices, withdraw.
    Manual,
    /// `payment-mode` auto: retain the consented card, set the default.
    Auto,
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn mode_required() -> BusinessError {
    conflict("MODE_REQUIRED", "Choose manual or auto payment.")
}

pub fn consent_required() -> BusinessError {
    conflict(
        "CONSENT_REQUIRED",
        "Explicit Auto-pay consent is required.",
    )
}

pub fn card_required() -> BusinessError {
    conflict("CARD_REQUIRED", "Save a test card with Stripe first.")
}

pub fn invalid_stripe_url() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVALID_STRIPE_URL",
        "The Stripe session link is invalid.",
    )
}

pub fn test_stripe_object_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "TEST_STRIPE_OBJECT_REQUIRED",
        "Only explicit Stripe test objects are accepted.",
    )
}

pub fn stripe_payment_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STRIPE_PAYMENT_PORT_UNAVAILABLE",
        "Stripe payment operations are not implemented in the native \
         Billing owner; configure a Stripe payment port before using \
         payment links.",
    )
}

/// The retained `stripeUrl` allow-list, byte-exact for both session
/// kinds: the value must be an `https:` URL whose hostname is one of
/// the two Stripe session hosts. A missing or non-string value is the
/// retained `null` case (the result simply carries no `url`); any other
/// shape fails closed. The authority is read the way `new URL` reads
/// a hostname: userinfo and port parts never become the host.
pub fn validate_stripe_url(raw: Option<String>) -> Result<Option<String>, BusinessError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(invalid_stripe_url());
    }
    let Some(rest) = raw.strip_prefix("https://") else {
        return Err(invalid_stripe_url());
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority
        .rsplit('@')
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default();
    if matches!(host, "checkout.stripe.com" | "billing.stripe.com") {
        Ok(Some(raw))
    } else {
        Err(invalid_stripe_url())
    }
}

/// One first-card candidate as projected by the composition Stripe
/// port: the object id, its `livemode` flag and the card detail fields
/// the retained zod parse required.
#[derive(Clone, Debug)]
pub struct StripeCardCandidate {
    pub id: String,
    pub livemode: Option<bool>,
    pub brand: Option<String>,
    pub last4: Option<String>,
    pub exp_month: Option<i64>,
    pub exp_year: Option<i64>,
}

/// The retained consented-card judgement: `testObject` requires
/// `livemode === false` strictly, then the card details must parse.
pub fn validate_consented_card(
    candidate: &StripeCardCandidate,
) -> Result<ConsentedCard, BusinessError> {
    if candidate.livemode != Some(false) {
        return Err(test_stripe_object_required());
    }
    let (Some(brand), Some(last4), Some(exp_month), Some(exp_year)) = (
        &candidate.brand,
        &candidate.last4,
        candidate.exp_month,
        candidate.exp_year,
    ) else {
        return Err(source_invalid());
    };
    if candidate.id.is_empty() {
        return Err(source_invalid());
    }
    Ok(ConsentedCard {
        id: candidate.id.clone(),
        brand: brand.clone(),
        last4: last4.clone(),
        exp_month,
        exp_year,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConsentedCard {
    pub id: String,
    pub brand: String,
    pub last4: String,
    pub exp_month: i64,
    pub exp_year: i64,
}

impl ConsentedCard {
    /// The retained `card_json` payload: `{id, ...details}` with the
    /// Stripe card's snake-case detail keys, in retained order. The
    /// jobs worker string-compares this payload, so key order is
    /// byte-exact (serde_json objects sort keys without the
    /// preserve-order feature).
    pub fn card_json(&self) -> String {
        let quoted = |value: &str| serde_json::Value::String(value.to_owned()).to_string();
        format!(
            "{{\"id\":{},\"brand\":{},\"last4\":{},\"exp_month\":{},\"exp_year\":{}}}",
            quoted(&self.id),
            quoted(&self.brand),
            quoted(&self.last4),
            self.exp_month,
            self.exp_year,
        )
    }
}

/// Exact receipt result for one payment command.
pub fn result_json(url: Option<&str>) -> String {
    match url {
        Some(url) => serde_json::json!({"ok": true, "url": url}).to_string(),
        None => serde_json::json!({"ok": true}).to_string(),
    }
}

/// Parse a stored receipt result back to its optional link. Only the
/// exact retained shapes survive: `{ok:true}` or `{ok:true,url}` with
/// an allow-listed Stripe URL.
pub fn parse_result(value: &str) -> Result<Option<String>, BusinessError> {
    if value.chars().count() > 2048 {
        return Err(source_invalid());
    }
    let parsed: Value = serde_json::from_str(value).map_err(|_| source_invalid())?;
    let object = parsed.as_object().ok_or_else(source_invalid)?;
    if object.get("ok").and_then(Value::as_bool) != Some(true)
        || !object.keys().all(|key| matches!(key.as_str(), "ok" | "url"))
    {
        return Err(source_invalid());
    }
    match object.get("url") {
        None => Ok(None),
        Some(Value::String(url)) => {
            validate_stripe_url(Some(url.clone())).map_err(|_| source_invalid())
        }
        Some(_) => Err(source_invalid()),
    }
}

#[derive(Serialize)]
struct Identity<'a> {
    actor: &'a str,
    holding: &'a str,
    action: &'a str,
    input: Value,
}

impl PaymentCommand {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Portal(_) => "portal",
            Self::Setup(_) => "setup",
            Self::ResolveLegacy(_) => "resolve-legacy",
            Self::PaymentMode(_) => "payment-mode",
        }
    }

    pub fn key(&self) -> &CommandKey {
        match self {
            Self::Portal(c) => &c.key,
            Self::Setup(c) => &c.key,
            Self::ResolveLegacy(c) => &c.key,
            Self::PaymentMode(c) => &c.key,
        }
    }

    pub fn expected_version(&self) -> i64 {
        match self {
            Self::Portal(c) => c.expected_version,
            Self::Setup(c) => c.expected_version,
            Self::ResolveLegacy(c) => c.expected_version,
            Self::PaymentMode(c) => c.expected_version,
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Self::Portal(c) => &c.reason,
            Self::Setup(c) => &c.reason,
            Self::ResolveLegacy(c) => &c.reason,
            Self::PaymentMode(c) => &c.reason,
        }
    }

    pub fn validate(&self) -> Result<ValidatedPaymentCommand, BusinessError> {
        if self.expected_version() < 0 || !valid_reason(self.reason()) {
            return Err(request_invalid());
        }
        match self {
            Self::PaymentMode(c) => {
                let mode = c.payment_mode.as_deref().unwrap_or_default();
                if mode.is_empty() {
                    // The retained case checks absence before the enum;
                    // an unknown non-empty mode was the zod enum's job.
                    return Err(mode_required());
                }
                match mode {
                    "manual" => Ok(ValidatedPaymentCommand::Manual),
                    "auto" => {
                        if c.consent != Some(true) {
                            return Err(consent_required());
                        }
                        Ok(ValidatedPaymentCommand::Auto)
                    }
                    _ => Err(request_invalid()),
                }
            }
            _ => Ok(ValidatedPaymentCommand::Link),
        }
    }

    pub fn identity(&self, actor: &BillingActor, target: &HoldingId) -> String {
        serde_json::to_string(&Identity {
            actor: actor.user_id.as_str(),
            holding: target.as_str(),
            action: self.action(),
            input: self.details_value(),
        })
        .expect("the Billing payment identity always serializes")
    }

    pub fn details(&self) -> String {
        self.details_value().to_string()
    }

    fn details_value(&self) -> Value {
        let base = |version: i64, reason: &str| {
            serde_json::json!({"version": version, "reason": js_trim(reason)})
        };
        match self {
            Self::Portal(c) => base(c.expected_version, &c.reason),
            Self::Setup(c) => base(c.expected_version, &c.reason),
            Self::ResolveLegacy(c) => base(c.expected_version, &c.reason),
            Self::PaymentMode(c) => serde_json::json!({
                "version": c.expected_version,
                "reason": js_trim(&c.reason),
                "paymentMode": c.payment_mode,
                "consent": c.consent,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, UserId};

    fn key() -> CommandKey {
        CommandKey::new("billing:pay:0001").unwrap()
    }

    fn portal() -> PaymentCommand {
        PaymentCommand::Portal(Portal {
            key: key(),
            expected_version: 2,
            reason: "Open the billing portal".into(),
        })
    }

    #[test]
    fn link_actions_validate_and_name_themselves() {
        for (command, action) in [
            (portal(), "portal"),
            (
                PaymentCommand::Setup(Setup {
                    key: key(),
                    expected_version: 0,
                    reason: "Save a test card".into(),
                }),
                "setup",
            ),
            (
                PaymentCommand::ResolveLegacy(ResolveLegacy {
                    key: key(),
                    expected_version: 1,
                    reason: "Review the legacy subscription".into(),
                }),
                "resolve-legacy",
            ),
        ] {
            assert_eq!(command.action(), action);
            assert_eq!(command.validate().unwrap(), ValidatedPaymentCommand::Link);
        }
    }

    #[test]
    fn payment_mode_requires_mode_then_consent() {
        let mode = |payment_mode: Option<&str>, consent: Option<bool>| {
            PaymentCommand::PaymentMode(PaymentMode {
                key: key(),
                expected_version: 1,
                reason: "Switch the payment mode".into(),
                payment_mode: payment_mode.map(str::to_owned),
                consent,
            })
        };
        assert_eq!(mode(None, None).validate().unwrap_err().code, "MODE_REQUIRED");
        assert_eq!(
            mode(Some("weekly"), None).validate().unwrap_err().code,
            "BILLING_REQUEST_INVALID"
        );
        assert_eq!(
            mode(Some("auto"), None).validate().unwrap_err().code,
            "CONSENT_REQUIRED"
        );
        assert_eq!(
            mode(Some("auto"), Some(false)).validate().unwrap_err().code,
            "CONSENT_REQUIRED"
        );
        assert_eq!(
            mode(Some("auto"), Some(true)).validate().unwrap(),
            ValidatedPaymentCommand::Auto
        );
        assert_eq!(
            mode(Some("manual"), None).validate().unwrap(),
            ValidatedPaymentCommand::Manual
        );
    }

    #[test]
    fn short_reason_and_negative_version_are_invalid() {
        let mut command = portal();
        if let PaymentCommand::Portal(c) = &mut command {
            c.reason = "no".into();
        }
        assert_eq!(
            command.validate().unwrap_err().code,
            "BILLING_REQUEST_INVALID"
        );
        let negative = PaymentCommand::Portal(Portal {
            key: key(),
            expected_version: -1,
            reason: "Open the billing portal".into(),
        });
        assert_eq!(
            negative.validate().unwrap_err().code,
            "BILLING_REQUEST_INVALID"
        );
    }

    #[test]
    fn stripe_url_allows_only_the_retained_hosts() {
        for good in [
            "https://billing.stripe.com/p/session/test_123",
            "https://checkout.stripe.com/c/pay/cs_test_456",
            "https://user@billing.stripe.com/p/session/x",
            "https://billing.stripe.com:8443/p/session/x",
        ] {
            assert_eq!(validate_stripe_url(Some(good.into())).unwrap(), Some(good.into()));
        }
        assert_eq!(validate_stripe_url(None).unwrap(), None);
        for bad in [
            "http://billing.stripe.com/p/session/x",
            "https://evil.example.test/p/session/x",
            "https://billing.stripe.com@evil.example.test/x",
            "https://billing.stripe.com.evil.example.test/x",
            "not-a-url",
            "https://billing.stripe.com/x y",
        ] {
            assert_eq!(
                validate_stripe_url(Some(bad.into())).unwrap_err().code,
                "INVALID_STRIPE_URL",
                "{bad}"
            );
        }
    }

    #[test]
    fn result_round_trips_only_the_retained_shapes() {
        assert_eq!(parse_result(&result_json(None)).unwrap(), None);
        let url = "https://billing.stripe.com/p/session/test_123";
        assert_eq!(result_json(Some(url)), format!(r#"{{"ok":true,"url":"{url}"}}"#));
        assert_eq!(parse_result(&result_json(Some(url))).unwrap(), Some(url.into()));
        for bad in [
            r#"{"ok":false}"#,
            r#"{"ok":true,"extra":1}"#,
            r#"{"ok":true,"url":7}"#,
            r#"{"ok":true,"url":"https://evil.example.test/x"}"#,
            "not json",
            "[true]",
        ] {
            assert_eq!(parse_result(bad).unwrap_err().code, "BILLING_SOURCE_INVALID", "{bad}");
        }
    }

    #[test]
    fn consented_card_requires_test_object_and_details() {
        let candidate = StripeCardCandidate {
            id: "pm_123".into(),
            livemode: Some(false),
            brand: Some("visa".into()),
            last4: Some("4242".into()),
            exp_month: Some(12),
            exp_year: Some(2030),
        };
        let card = validate_consented_card(&candidate).unwrap();
        assert_eq!(
            card.card_json(),
            r#"{"id":"pm_123","brand":"visa","last4":"4242","exp_month":12,"exp_year":2030}"#
        );
        let live = StripeCardCandidate { livemode: Some(true), ..candidate.clone() };
        assert_eq!(
            validate_consented_card(&live).unwrap_err().code,
            "TEST_STRIPE_OBJECT_REQUIRED"
        );
        let unflagged = StripeCardCandidate { livemode: None, ..candidate.clone() };
        assert_eq!(
            validate_consented_card(&unflagged).unwrap_err().code,
            "TEST_STRIPE_OBJECT_REQUIRED"
        );
        let incomplete = StripeCardCandidate { brand: None, ..candidate };
        assert_eq!(
            validate_consented_card(&incomplete).unwrap_err().code,
            "BILLING_SOURCE_INVALID"
        );
    }

    #[test]
    fn identity_names_the_action() {
        let actor = BillingActor {
            user_id: UserId::new("u001").unwrap(),
            assignment_id: AssignmentId::new("a001").unwrap(),
            holding_id: Some(HoldingId::new("h001").unwrap()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        };
        let target = HoldingId::new("h001").unwrap();
        let identity = portal().identity(&actor, &target);
        assert!(identity.contains(r#""action":"portal""#), "{identity}");
        assert!(identity.contains(r#""holding":"h001""#), "{identity}");
    }

    #[test]
    fn result_bound_counts_unicode_scalars() {
        let within = format!("{{\"ok\":\"{}\",\"ok\":true}}", "ก".repeat(1000));
        assert_eq!(parse_result(&within).unwrap(), None);
        let astral = format!("{{\"ok\":\"{}\",\"ok\":true}}", "😀".repeat(1000));
        assert_eq!(parse_result(&astral).unwrap(), None);
        let beyond = format!("{{\"ok\":\"{}\",\"ok\":true}}", "ก".repeat(3000));
        assert!(parse_result(&beyond).is_err());
    }
}
