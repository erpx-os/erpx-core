//! Provider requests are typed owner intentions. The adapter supplies the real
//! Stripe transport; worker state and captured owner effects are persisted by
//! the caller's serializable Holding unit.
use crate::domain::stripe::{StripeMode, StripePaymentSnapshot, provider_mismatch, stripe_id};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};
pub type StripeFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StripeHttpMethod {
    Get,
    Post,
}
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StripeProviderRequest {
    pub mode: StripeMode,
    pub method: StripeHttpMethod,
    pub path: String,
    pub account_id: Option<String>,
    pub idempotency_key: Option<String>,
    pub form: Vec<(String, String)>,
}
pub trait StripeProviderPort: Send + Sync {
    fn execute<'a>(&'a self, request: &'a StripeProviderRequest) -> StripeFuture<'a, Value>;
}
impl StripeProviderRequest {
    pub fn create_account(
        job_id: &str,
        company: &str,
        holding: &str,
        country: &str,
        settlement_currency: &str,
        mode: StripeMode,
    ) -> Result<Self, BusinessError> {
        if [job_id, company, holding].iter().any(|v| {
            v.is_empty()
                || v.len() > 200
                || !v
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':'))
        }) || country.len() != 2
            || !country.bytes().all(|b| b.is_ascii_uppercase())
            || settlement_currency.len() != 3
            || !settlement_currency.bytes().all(|b| b.is_ascii_uppercase())
        {
            return Err(provider_mismatch());
        }
        let mut form = vec![
            ("country".into(), country.into()),
            (
                "default_currency".into(),
                settlement_currency.to_ascii_lowercase(),
            ),
            ("controller[fees][payer]".into(), "account".into()),
            ("controller[losses][payments]".into(), "stripe".into()),
            ("controller[requirement_collection]".into(), "stripe".into()),
            ("controller[stripe_dashboard][type]".into(), "full".into()),
            (
                "capabilities[card_payments][requested]".into(),
                "true".into(),
            ),
            ("capabilities[transfers][requested]".into(), "true".into()),
            ("metadata[erpx_company_id]".into(), company.into()),
            ("metadata[erpx_holding_id]".into(), holding.into()),
            ("metadata[erpx_pos_connection_id]".into(), job_id.into()),
        ];
        if country == "TH" && settlement_currency == "THB" {
            form.push((
                "capabilities[promptpay_payments][requested]".into(),
                "true".into(),
            ));
        }
        Ok(Self {
            mode,
            method: StripeHttpMethod::Post,
            path: "accounts".into(),
            account_id: None,
            idempotency_key: Some(format!("pos-native-connect-{job_id}")),
            form,
        })
    }
    pub fn onboarding_link(
        account: &str,
        job_id: &str,
        return_url: &str,
        mode: StripeMode,
    ) -> Result<Self, BusinessError> {
        if !stripe_id(account, "acct_")
            || job_id.is_empty()
            || job_id.len() > 200
            || !job_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || !return_url.starts_with("https://")
            || return_url.len() > 2048
            || return_url
                .bytes()
                .any(|b| b <= 0x20 || b >= 0x7f || b == b'\\' || b == b'#')
        {
            return Err(provider_mismatch());
        }
        Ok(Self {
            mode,
            method: StripeHttpMethod::Post,
            path: "account_links".into(),
            account_id: None,
            idempotency_key: Some(format!("pos-native-link-{job_id}")),
            form: vec![
                ("account".into(), account.into()),
                ("type".into(), "account_onboarding".into()),
                ("return_url".into(), return_url.into()),
                ("refresh_url".into(), return_url.into()),
            ],
        })
    }

    pub fn account(account: &str, mode: StripeMode) -> Result<Self, BusinessError> {
        if !stripe_id(account, "acct_") {
            return Err(provider_mismatch());
        }
        Ok(Self {
            mode,
            method: StripeHttpMethod::Get,
            path: format!("accounts/{account}"),
            account_id: None,
            idempotency_key: None,
            form: vec![],
        })
    }
    pub fn country(country: &str, mode: StripeMode) -> Result<Self, BusinessError> {
        if country.len() != 2 || !country.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(provider_mismatch());
        }
        Ok(Self {
            mode,
            method: StripeHttpMethod::Get,
            path: format!("country_specs/{country}"),
            account_id: None,
            idempotency_key: None,
            form: vec![],
        })
    }
    /// TS `bindAccount` bank list (`accounts/{id}/external_accounts` with
    /// `object=bank_account&limit=20`; GET form rides the query string).
    pub fn external_accounts(account: &str, mode: StripeMode) -> Result<Self, BusinessError> {
        if !stripe_id(account, "acct_") {
            return Err(provider_mismatch());
        }
        Ok(Self {
            mode,
            method: StripeHttpMethod::Get,
            path: format!("accounts/{account}/external_accounts"),
            account_id: None,
            idempotency_key: None,
            form: vec![
                ("object".into(), "bank_account".into()),
                ("limit".into(), "20".into()),
            ],
        })
    }
    pub fn checkout(
        snapshot: &StripePaymentSnapshot,
        return_url: &str,
        now: i64,
    ) -> Result<Self, BusinessError> {
        snapshot.validate()?;
        if snapshot.provider_id.is_some()
            || now < snapshot.created_at
            || now - snapshot.created_at >= crate::domain::stripe::MAX_PROVIDER_AGE_MS
        {
            return Err(crate::domain::stripe::stripe_invalid(
                "POS_PROVIDER_LOOKUP_REQUIRED",
                "Review the existing provider attempt before creating another payment.",
            ));
        }
        // The exact registered Holding origin is checked by composition. A
        // path/query supplied by a browser is never accepted by this builder.
        if !return_url.starts_with("https://")
            || return_url.len() > 2048
            || return_url
                .bytes()
                .any(|b| b <= 0x20 || b >= 0x7f || b == b'\\' || b == b'#')
        {
            return Err(provider_mismatch());
        }
        let mut form = vec![
            ("mode".into(), "payment".into()),
            (
                "payment_method_types[0]".into(),
                if snapshot.method == "stripe_promptpay" {
                    "promptpay"
                } else {
                    "card"
                }
                .into(),
            ),
            (
                "line_items[0][price_data][currency]".into(),
                snapshot.currency.to_ascii_lowercase(),
            ),
            (
                "line_items[0][price_data][unit_amount]".into(),
                snapshot.amount_minor.to_string(),
            ),
            (
                "line_items[0][price_data][product_data][name]".into(),
                snapshot.sale_number.clone(),
            ),
            ("line_items[0][quantity]".into(), "1".into()),
            ("success_url".into(), return_url.into()),
            ("cancel_url".into(), return_url.into()),
            (
                "expires_at".into(),
                (snapshot.created_at / 1000 + 86_400).to_string(),
            ),
        ];
        for (key, value) in [
            ("pos_payment_id", &snapshot.payment_id),
            ("erpx_company_id", &snapshot.company_id),
            ("erpx_holding_id", &snapshot.holding_id),
        ] {
            form.push((format!("metadata[{key}]"), value.clone()));
            form.push((
                format!("payment_intent_data[metadata][{key}]"),
                value.clone(),
            ));
        }
        Ok(Self {
            mode: snapshot.mode,
            method: StripeHttpMethod::Post,
            path: "checkout/sessions".into(),
            account_id: Some(snapshot.account_id.clone()),
            idempotency_key: Some(format!("pos-checkout-{}", snapshot.payment_id)),
            form,
        })
    }
    pub fn lookup_checkout(snapshot: &StripePaymentSnapshot) -> Result<Self, BusinessError> {
        snapshot.validate()?;
        let id = snapshot
            .provider_id
            .as_deref()
            .filter(|id| stripe_id(id, "cs_"))
            .ok_or_else(provider_mismatch)?;
        Ok(Self {
            mode: snapshot.mode,
            method: StripeHttpMethod::Get,
            path: format!("checkout/sessions/{id}"),
            account_id: Some(snapshot.account_id.clone()),
            idempotency_key: None,
            form: vec![],
        })
    }
    pub fn expire_checkout(snapshot: &StripePaymentSnapshot) -> Result<Self, BusinessError> {
        let mut request = Self::lookup_checkout(snapshot)?;
        request.method = StripeHttpMethod::Post;
        request.path.push_str("/expire");
        request.idempotency_key = Some(format!("pos-cancel-{}", snapshot.payment_id));
        Ok(request)
    }
    /// TS pos-stripe.ts:407-410 promptPayIntent body (billing-email v2 key
    /// recovery at :414-437 needs provider error types this port lacks).
    pub fn promptpay_intent(
        snapshot: &StripePaymentSnapshot,
        now: i64,
    ) -> Result<Self, BusinessError> {
        snapshot.validate()?;
        if snapshot.method != "stripe_promptpay"
            || snapshot.provider_id.is_some()
            || now < snapshot.created_at
            || now - snapshot.created_at >= crate::domain::stripe::MAX_PROVIDER_AGE_MS
        {
            return Err(crate::domain::stripe::stripe_invalid(
                "POS_PROVIDER_LOOKUP_REQUIRED",
                "Review the existing provider attempt before creating another payment.",
            ));
        }
        let email = snapshot.payer_email.as_deref().ok_or_else(|| {
            crate::domain::stripe::stripe_invalid(
                "POS_PROMPTPAY_EMAIL_REQUIRED",
                "A payer email is required for PromptPay.",
            )
        })?;
        Ok(Self {
            mode: snapshot.mode,
            method: StripeHttpMethod::Post,
            path: "payment_intents".into(),
            account_id: Some(snapshot.account_id.clone()),
            idempotency_key: Some(format!("pos-promptpay-{}", snapshot.payment_id)),
            form: vec![
                ("amount".into(), snapshot.amount_minor.to_string()),
                (
                    "currency".into(),
                    snapshot.currency.to_ascii_lowercase(),
                ),
                ("payment_method_types[0]".into(), "promptpay".into()),
                ("payment_method_data[type]".into(), "promptpay".into()),
                ("confirm".into(), "true".into()),
                ("description".into(), snapshot.sale_number.clone()),
                (
                    "metadata[pos_payment_id]".into(),
                    snapshot.payment_id.clone(),
                ),
                (
                    "payment_method_data[billing_details][email]".into(),
                    email.into(),
                ),
                ("receipt_email".into(), email.into()),
            ],
        })
    }
    pub fn lookup_payment_intent(
        snapshot: &StripePaymentSnapshot,
    ) -> Result<Self, BusinessError> {
        snapshot.validate()?;
        let id = snapshot
            .provider_id
            .as_deref()
            .filter(|id| stripe_id(id, "pi_"))
            .ok_or_else(provider_mismatch)?;
        Ok(Self {
            mode: snapshot.mode,
            method: StripeHttpMethod::Get,
            path: format!("payment_intents/{id}"),
            account_id: Some(snapshot.account_id.clone()),
            idempotency_key: None,
            form: vec![],
        })
    }
    pub fn cancel_payment_intent(
        snapshot: &StripePaymentSnapshot,
    ) -> Result<Self, BusinessError> {
        let mut request = Self::lookup_payment_intent(snapshot)?;
        request.method = StripeHttpMethod::Post;
        request.path.push_str("/cancel");
        request.idempotency_key = Some(format!("pos-cancel-{}", snapshot.payment_id));
        Ok(request)
    }
    pub fn refund(
        snapshot: &StripePaymentSnapshot,
        refund_payment_id: &str,
        payment_intent: &str,
        amount: i64,
    ) -> Result<Self, BusinessError> {
        Self::refund_with_instructions(
            snapshot,
            refund_payment_id,
            payment_intent,
            amount,
            None,
            0,
        )
    }
    /// TS pos-stripe.ts:801-803 replay bodies: attempt 0 uses the recorded
    /// payer email; each later attempt substitutes the corrected
    /// instruction email under its own idempotency key.
    pub fn refund_with_instructions(
        snapshot: &StripePaymentSnapshot,
        refund_payment_id: &str,
        payment_intent: &str,
        amount: i64,
        instructions_email: Option<&str>,
        attempt: usize,
    ) -> Result<Self, BusinessError> {
        snapshot.validate()?;
        if refund_payment_id.is_empty()
            || refund_payment_id.len() > 200
            || !refund_payment_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || !stripe_id(payment_intent, "pi_")
            || amount <= 0
            || amount > snapshot.amount_minor
        {
            return Err(provider_mismatch());
        }
        let mut form = vec![
            ("payment_intent".into(), payment_intent.into()),
            ("amount".into(), amount.to_string()),
            (
                "metadata[pos_refund_payment_id]".into(),
                refund_payment_id.into(),
            ),
            (
                "metadata[pos_payment_id]".into(),
                snapshot.payment_id.clone(),
            ),
            (
                "metadata[erpx_company_id]".into(),
                snapshot.company_id.clone(),
            ),
            (
                "metadata[erpx_holding_id]".into(),
                snapshot.holding_id.clone(),
            ),
        ];
        // TS refund parity (pos-stripe.ts:939): PromptPay refunds carry the
        // payer's instructions email when one was recorded. A corrected
        // attempt substitutes its reviewed replacement email.
        if snapshot.method == "stripe_promptpay" {
            let email = instructions_email.or(snapshot.payer_email.as_deref());
            if let Some(email) = email {
                form.push(("instructions_email".into(), email.to_owned()));
            }
        }
        let idempotency_key = if attempt == 0 {
            format!("pos-refund-{refund_payment_id}")
        } else {
            format!("pos-refund-{refund_payment_id}-instructions-{attempt}")
        };
        Ok(Self {
            mode: snapshot.mode,
            method: StripeHttpMethod::Post,
            path: "refunds".into(),
            account_id: Some(snapshot.account_id.clone()),
            idempotency_key: Some(idempotency_key),
            form,
        })
    }
    /// TS pos-stripe.ts:727 settlement() re-reads payouts/<id> or
    /// disputes/<id> under the connected account; :667 charge.succeeded
    /// re-reads charges/<id> the same way. The signed event object is
    /// never trusted for money fields.
    pub fn settlement_resource(
        mode: StripeMode,
        account_id: &str,
        resource: &str,
        id: &str,
    ) -> Result<Self, BusinessError> {
        let prefix = match resource {
            "payouts" => "po_",
            "disputes" => "dp_",
            "charges" => "ch_",
            _ => return Err(provider_mismatch()),
        };
        if !stripe_id(account_id, "acct_") || !stripe_id(id, prefix) {
            return Err(provider_mismatch());
        }
        Ok(Self {
            mode,
            method: StripeHttpMethod::Get,
            path: format!("{resource}/{id}"),
            account_id: Some(account_id.into()),
            idempotency_key: None,
            form: vec![],
        })
    }
    /// TS balanceTransaction() (:681) re-reads balance_transactions/<id>.
    pub fn balance_transaction(
        mode: StripeMode,
        account_id: &str,
        id: &str,
    ) -> Result<Self, BusinessError> {
        if !stripe_id(account_id, "acct_") || !stripe_id(id, "txn_") {
            return Err(provider_mismatch());
        }
        Ok(Self {
            mode,
            method: StripeHttpMethod::Get,
            path: format!("balance_transactions/{id}"),
            account_id: Some(account_id.into()),
            idempotency_key: None,
            form: vec![],
        })
    }
    /// TS settlement() (:752) paginates balance_transactions?payout=<id>
    /// at limit=100 with starting_after, at most 100 pages.
    pub fn payout_balance_transactions(
        mode: StripeMode,
        account_id: &str,
        payout_id: &str,
        starting_after: Option<&str>,
    ) -> Result<Self, BusinessError> {
        if !stripe_id(account_id, "acct_") || !stripe_id(payout_id, "po_") {
            return Err(provider_mismatch());
        }
        let mut form = vec![
            ("payout".into(), payout_id.into()),
            ("limit".into(), "100".into()),
        ];
        if let Some(after) = starting_after {
            if !stripe_id(after, "txn_") {
                return Err(provider_mismatch());
            }
            form.push(("starting_after".into(), after.into()));
        }
        Ok(Self {
            mode,
            method: StripeHttpMethod::Get,
            path: "balance_transactions".into(),
            account_id: Some(account_id.into()),
            idempotency_key: None,
            form,
        })
    }
    /// TS pos-stripe.ts:693 balance_sync walk: balance_transactions at
    /// limit=100 with starting_after pagination.
    pub fn balance_transactions(
        mode: StripeMode,
        account_id: &str,
        starting_after: Option<&str>,
    ) -> Result<Self, BusinessError> {
        if !stripe_id(account_id, "acct_") {
            return Err(provider_mismatch());
        }
        let mut form = vec![("limit".into(), "100".into())];
        if let Some(after) = starting_after {
            if !stripe_id(after, "txn_") {
                return Err(provider_mismatch());
            }
            form.push(("starting_after".into(), after.into()));
        }
        Ok(Self {
            mode,
            method: StripeHttpMethod::Get,
            path: "balance_transactions".into(),
            account_id: Some(account_id.into()),
            idempotency_key: None,
            form,
        })
    }
}

/// An authority reference, not a stored grant. The worker re-reads current IAM
/// before initiating provider side effects. Verified money is settled even if
/// the original cashier's role subsequently changes.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StripeJobActor {
    pub binding_json: String,
    pub user_id: String,
    pub assignment_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StripeWork {
    Connect {
        country: String,
        settlement_currency: String,
        holding_slug: String,
        return_url: String,
        #[serde(default)]
        mode: StripeMode,
    },
    Refresh {
        account_id: String,
        holding_slug: String,
        return_url: String,
        #[serde(default)]
        mode: StripeMode,
    },
    Checkout {
        payment: StripePaymentSnapshot,
        return_url: String,
    },
    PromptPay {
        payment: StripePaymentSnapshot,
    },
    CheckPayment {
        payment: StripePaymentSnapshot,
    },
    CancelPayment {
        payment: StripePaymentSnapshot,
    },
    Refund {
        payment: StripePaymentSnapshot,
        refund_payment_id: String,
        payment_intent_id: String,
        amount_minor: i64,
        // TS payload.refundInstructionsAttempts (pos-core.ts:1566): each
        // entry replaces the PromptPay instruction email only after the
        // provider rejects the previous body as restricted.
        #[serde(default)]
        refund_instructions_attempts: Vec<String>,
    },
    CheckRefund {
        payment: StripePaymentSnapshot,
        refund_payment_id: String,
        payment_intent_id: String,
        amount_minor: i64,
        provider_id: String,
    },
    /// TS pos-stripe.ts:659-673 settlement successor: payout.* and
    /// charge.dispute.* events, plus charge.succeeded balance movement.
    /// Carries only the verified event identity; money fields are
    /// re-read from the provider by perform_stripe_work.
    Settlement {
        account_id: String,
        #[serde(default)]
        mode: StripeMode,
        event_type: String,
        object_id: String,
    },
    /// TS pos-core.ts:1470 `balance_sync` enqueue: a user-requested
    /// bounded balance-transaction walk for the ready connection. The
    /// worker revalidates finance.approve before any provider read.
    BalanceSync {
        account_id: String,
        #[serde(default)]
        mode: StripeMode,
        accounting_date: String,
        reason: String,
    },
}
impl StripeWork {
    pub fn job_kind(&self) -> &'static str {
        match self {
            Self::Connect { .. } => "stripe_native_connect",
            Self::Refresh { .. } => "stripe_native_refresh",
            Self::Checkout { .. } => "stripe_native_checkout",
            Self::PromptPay { .. } => "stripe_native_promptpay",
            Self::CheckPayment { .. } => "stripe_native_check_payment",
            Self::CancelPayment { .. } => "stripe_native_cancel",
            Self::Refund { .. } => "stripe_native_refund",
            Self::CheckRefund { .. } => "stripe_native_check_refund",
            Self::Settlement { .. } => "stripe_native_settlement",
            Self::BalanceSync { .. } => "stripe_native_balance_sync",
        }
    }
    pub fn mode(&self) -> StripeMode {
        match self {
            Self::Connect { mode, .. }
            | Self::Refresh { mode, .. }
            | Self::Settlement { mode, .. }
            | Self::BalanceSync { mode, .. } => *mode,
            other => other.payment().map_or(StripeMode::Test, |p| p.mode),
        }
    }
    pub fn payment(&self) -> Option<&StripePaymentSnapshot> {
        match self {
            Self::Checkout { payment, .. }
            | Self::PromptPay { payment }
            | Self::CheckPayment { payment }
            | Self::CancelPayment { payment }
            | Self::Refund { payment, .. }
            | Self::CheckRefund { payment, .. } => Some(payment),
            _ => None,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StripeWorkPayload {
    pub version: u8,
    pub actor: StripeJobActor,
    pub work: StripeWork,
}
impl StripeWorkPayload {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.version != 1 {
            return Err(provider_mismatch());
        }
        for id in [
            &self.actor.user_id,
            &self.actor.assignment_id,
            &self.actor.holding_id,
            &self.actor.company_id,
        ] {
            if id.is_empty()
                || id.len() > 200
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':'))
            {
                return Err(provider_mismatch());
            }
        }
        if self.actor.binding_json.len() > 16_384 {
            return Err(provider_mismatch());
        }
        let binding: Value =
            serde_json::from_str(&self.actor.binding_json).map_err(|_| provider_mismatch())?;
        for (key, expected) in [
            ("userId", &self.actor.user_id),
            ("assignmentId", &self.actor.assignment_id),
            ("holdingId", &self.actor.holding_id),
            ("companyId", &self.actor.company_id),
        ] {
            if binding.get(key).and_then(Value::as_str) != Some(expected.as_str()) {
                return Err(provider_mismatch());
            }
        }
        if binding.get("branchId").and_then(Value::as_str) != self.actor.branch_id.as_deref() {
            return Err(provider_mismatch());
        }
        match &self.work {
            StripeWork::Connect {
                country,
                settlement_currency,
                holding_slug,
                return_url,
                mode: _,
            } => {
                if self.actor.branch_id.is_some()
                    || country.len() != 2
                    || !country.bytes().all(|b| b.is_ascii_uppercase())
                    || settlement_currency.len() != 3
                    || !settlement_currency.bytes().all(|b| b.is_ascii_uppercase())
                    || holding_slug.is_empty()
                    || holding_slug.len() > 128
                    || !holding_slug.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'
                    })
                    || !return_url.starts_with("https://")
                {
                    return Err(provider_mismatch());
                }
            }
            StripeWork::Refresh {
                account_id,
                holding_slug,
                return_url,
                mode: _,
            } => {
                if self.actor.branch_id.is_some()
                    || !stripe_id(account_id, "acct_")
                    || holding_slug.is_empty()
                    || !return_url.starts_with("https://")
                {
                    return Err(provider_mismatch());
                }
            }
            StripeWork::Settlement {
                account_id,
                mode: _,
                event_type,
                object_id,
            } => {
                let shape_ok = (event_type.starts_with("payout.")
                    && stripe_id(object_id, "po_"))
                    || (event_type.starts_with("charge.dispute.")
                        && stripe_id(object_id, "dp_"))
                    || (event_type.as_str() == "charge.succeeded"
                        && stripe_id(object_id, "ch_"));
                if self.actor.branch_id.is_some()
                    || !stripe_id(account_id, "acct_")
                    || !shape_ok
                {
                    return Err(provider_mismatch());
                }
            }
            StripeWork::BalanceSync {
                account_id,
                mode: _,
                accounting_date,
                reason,
            } => {
                let reason_len = crate::domain::commands::js_trim(reason).chars().count();
                if self.actor.branch_id.is_some()
                    || !stripe_id(account_id, "acct_")
                    || !crate::domain::commands::valid_stripe_accounting_date(accounting_date)
                    || !(3..=1000).contains(&reason_len)
                {
                    return Err(provider_mismatch());
                }
            }
            StripeWork::Refund {
                payment,
                refund_instructions_attempts,
                ..
            } => {
                // TS pos-core.ts:1561-1563 bounds corrections at ten, and
                // pos-stripe.ts:795 locks them to PromptPay refunds.
                if refund_instructions_attempts.len() > 10
                    || refund_instructions_attempts
                        .iter()
                        .any(|email| !crate::domain::commands::valid_email(email))
                    || (!refund_instructions_attempts.is_empty()
                        && payment.method != "stripe_promptpay")
                {
                    return Err(provider_mismatch());
                }
            }
            _ => {}
        }
        if let Some(p) = self.work.payment() {
            p.validate()?;
            if p.company_id != self.actor.company_id
                || p.holding_id != self.actor.holding_id
                || self
                    .actor
                    .branch_id
                    .as_ref()
                    .is_some_and(|b| b != &p.branch_id)
            {
                return Err(provider_mismatch());
            }
        }
        Ok(())
    }
}
#[derive(Clone, Debug)]
pub struct LeasedStripeWork {
    pub id: String,
    pub record_id: String,
    pub payload: StripeWorkPayload,
    pub token: String,
    pub lease_until: i64,
    pub attempts: i64,
    pub created_at: i64,
}
pub trait StripeWorkAuthority: Send + Sync {
    /// Revalidate the actual assignment, module and permission in its owner.
    fn require_current<'a>(&'a self, payload: &'a StripeWorkPayload) -> StripeFuture<'a, ()>;
    fn require_owned<'a>(&'a self, payload: &'a StripeWorkPayload) -> StripeFuture<'a, ()>;
    fn retain_request<'a>(
        &'a self,
        payload: &'a StripeWorkPayload,
        request: &'a StripeProviderRequest,
    ) -> StripeFuture<'a, StripeProviderRequest>;
    fn renew<'a>(&'a self, payload: &'a StripeWorkPayload) -> StripeFuture<'a, ()>;
}

#[derive(Clone, Debug)]
pub enum StripeWorkOutcome {
    Connection {
        profile: crate::domain::stripe::StripeAccountProfile,
        onboarding_url: String,
        expires_at: i64,
    },
    Checkout(crate::domain::stripe::StripePaymentEvidence),
    Refund {
        provider_id: String,
        state: crate::domain::stripe::StripeRefundEvidence,
    },
    /// Verified provider evidence for TS settlement() (:726-799) and the
    /// charge.succeeded balanceTransaction() call (:665-673). The caller
    /// persists pos_settlements rows and Finance journals from these
    /// re-read values; status/amount are set for payout/dispute only.
    Settlement {
        account_id: String,
        mode: StripeMode,
        event_type: String,
        object_id: String,
        status: Option<String>,
        amount_minor: Option<i64>,
        balance_transactions: Vec<Value>,
        payout_items: Vec<Value>,
        manual_balance_transaction: Option<Value>,
    },
    /// TS pos-stripe.ts:683-700 balance_sync completion: the bounded
    /// page walk finished without exceeding 100 pages.
    BalanceSync {
        account_id: String,
        mode: StripeMode,
        pages: u32,
    },
}
async fn call<P: StripeProviderPort, A: StripeWorkAuthority>(
    provider: &P,
    authority: &A,
    payload: &StripeWorkPayload,
    request: StripeProviderRequest,
) -> Result<Value, BusinessError> {
    let request = if request.method == StripeHttpMethod::Post {
        authority.retain_request(payload, &request).await?
    } else {
        request
    };
    authority.renew(payload).await?;
    let value = provider.execute(&request).await?;
    authority.renew(payload).await?;
    Ok(value)
}
fn provider_text<'a>(value: &'a Value, key: &str) -> Result<&'a str, BusinessError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty() && v.len() <= 4096)
        .ok_or_else(provider_mismatch)
}
fn connected_get(
    payment: &StripePaymentSnapshot,
    resource: &str,
    id: &str,
) -> Result<StripeProviderRequest, BusinessError> {
    let prefix = match resource {
        "payment_intents" => "pi_",
        "charges" => "ch_",
        "refunds" => "re_",
        _ => return Err(provider_mismatch()),
    };
    if !stripe_id(id, prefix) {
        return Err(provider_mismatch());
    }
    Ok(StripeProviderRequest {
        mode: payment.mode,
        method: StripeHttpMethod::Get,
        path: format!("{resource}/{id}"),
        account_id: Some(payment.account_id.clone()),
        idempotency_key: None,
        form: vec![],
    })
}
async fn checkout_evidence<P: StripeProviderPort, A: StripeWorkAuthority>(
    provider: &P,
    authority: &A,
    payload: &StripeWorkPayload,
    payment: &StripePaymentSnapshot,
    session: Value,
) -> Result<crate::domain::stripe::StripePaymentEvidence, BusinessError> {
    // Polling recovery requires actual automatic-capture provider evidence.
    if session.get("status").and_then(Value::as_str) == Some("complete")
        && session.get("payment_status").and_then(Value::as_str) == Some("paid")
    {
        let pi = provider_text(&session, "payment_intent")?;
        let intent = call(
            provider,
            authority,
            payload,
            connected_get(payment, "payment_intents", pi)?,
        )
        .await?;
        let charge_id = provider_text(&intent, "latest_charge")?;
        let charge = call(
            provider,
            authority,
            payload,
            connected_get(payment, "charges", charge_id)?,
        )
        .await?;
        crate::domain::stripe::verify_checkout_charge(payment, &session, &intent, &charge)
    } else {
        crate::domain::stripe::verify_checkout(payment, &session, None)
    }
}
fn promptpay_pi(payment: &StripePaymentSnapshot) -> bool {
    payment.method == "stripe_promptpay"
        && payment
            .provider_id
            .as_deref()
            .is_some_and(|id| stripe_id(id, "pi_"))
}
/// TS pos-stripe.ts:524-546 check and :915-919 cancel: expired or
/// requires_payment_method intents are cancelled, then rechecked; a
/// succeeded intent's charge supplies the paid time (never a browser time).
async fn promptpay_evidence<P: StripeProviderPort, A: StripeWorkAuthority>(
    provider: &P,
    authority: &A,
    payload: &StripeWorkPayload,
    payment: &StripePaymentSnapshot,
    now: i64,
) -> Result<crate::domain::stripe::StripePaymentEvidence, BusinessError> {
    let mut intent = call(
        provider,
        authority,
        payload,
        StripeProviderRequest::lookup_payment_intent(payment)?,
    )
    .await?;
    let status = provider_text(&intent, "status")?.to_owned();
    let expired = now >= payment.created_at.saturating_add(30 * 60 * 1000);
    if status == "requires_payment_method"
        || (expired && !matches!(status.as_str(), "succeeded" | "canceled"))
    {
        call(
            provider,
            authority,
            payload,
            StripeProviderRequest::cancel_payment_intent(payment)?,
        )
        .await?;
        intent = call(
            provider,
            authority,
            payload,
            StripeProviderRequest::lookup_payment_intent(payment)?,
        )
        .await?;
    }
    let paid_at = if provider_text(&intent, "status")? == "succeeded" {
        let charge_id = provider_text(&intent, "latest_charge")?;
        let charge = call(
            provider,
            authority,
            payload,
            connected_get(payment, "charges", charge_id)?,
        )
        .await?;
        Some(
            charge
                .get("created")
                .and_then(Value::as_i64)
                .and_then(|t| t.checked_mul(1000))
                .ok_or_else(provider_mismatch)?,
        )
    } else {
        None
    };
    crate::domain::stripe::verify_promptpay_intent(payment, &intent, paid_at, now)
}
/// Perform only typed provider work. The caller persists the outcome and real
/// Finance effects with the same POS lease in a fresh serializable unit.
pub async fn perform_stripe_work<P: StripeProviderPort, A: StripeWorkAuthority>(
    provider: &P,
    authority: &A,
    job: &LeasedStripeWork,
    now: i64,
) -> Result<StripeWorkOutcome, BusinessError> {
    job.payload.validate()?;
    match &job.payload.work {
        StripeWork::CheckPayment { .. }
        | StripeWork::CheckRefund { .. }
        | StripeWork::Settlement { .. } => {
            // Read-only settlement recovery, bound to the job and lease
            // (TS stripeEvent runs as the system event worker, :659-673).
            authority.require_owned(&job.payload).await?
        }
        _ => authority.require_current(&job.payload).await?,
    }
    use crate::domain::stripe::{
        StripeAccountProfile, StripePaymentEvidence, stripe_hosted_url, verify_refund,
    };
    match &job.payload.work {
        StripeWork::Connect {
            country,
            settlement_currency,
            return_url,
            mode,
            ..
        } => {
            let spec = call(
                provider,
                authority,
                &job.payload,
                StripeProviderRequest::country(country, *mode)?,
            )
            .await?;
            if provider_text(&spec, "id")? != country
                || provider_text(&spec, "object")? != "country_spec"
                || spec
                    .get("supported_bank_account_currencies")
                    .and_then(Value::as_object)
                    .is_none_or(|currencies| {
                        !currencies.contains_key(&settlement_currency.to_ascii_lowercase())
                    })
            {
                return Err(crate::domain::stripe::stripe_invalid(
                    "POS_STRIPE_SETTLEMENT_CURRENCY_UNAVAILABLE",
                    "The provider country does not support the requested settlement currency.",
                ));
            }
            let account = call(
                provider,
                authority,
                &job.payload,
                StripeProviderRequest::create_account(
                    &job.id,
                    &job.payload.actor.company_id,
                    &job.payload.actor.holding_id,
                    country,
                    settlement_currency,
                    *mode,
                )?,
            )
            .await?;
            let id = provider_text(&account, "id")?;
            verify_account_metadata(&account, &job.payload)?;
            let profile = StripeAccountProfile::from_provider(&account, &spec, id)?;
            if &profile.country != country || &profile.settlement_currency != settlement_currency {
                return Err(provider_mismatch());
            }
            let link = call(
                provider,
                authority,
                &job.payload,
                StripeProviderRequest::onboarding_link(id, &job.id, return_url, *mode)?,
            )
            .await?;
            let url = provider_text(&link, "url")?;
            let expires = link
                .get("expires_at")
                .and_then(Value::as_i64)
                .and_then(|t| t.checked_mul(1000))
                .filter(|t| *t > now)
                .ok_or_else(provider_mismatch)?;
            if !stripe_hosted_url(url, "connect.stripe.com") {
                return Err(provider_mismatch());
            }
            Ok(StripeWorkOutcome::Connection {
                profile,
                onboarding_url: url.into(),
                expires_at: expires,
            })
        }
        StripeWork::Refresh {
            account_id,
            return_url,
            mode,
            ..
        } => {
            let account = call(
                provider,
                authority,
                &job.payload,
                StripeProviderRequest::account(account_id, *mode)?,
            )
            .await?;
            verify_account_metadata(&account, &job.payload)?;
            let spec = call(
                provider,
                authority,
                &job.payload,
                StripeProviderRequest::country(
                    provider_text(&account, "country")?,
                    *mode,
                )?,
            )
            .await?;
            let profile = StripeAccountProfile::from_provider(&account, &spec, account_id)?;
            let link = call(
                provider,
                authority,
                &job.payload,
                StripeProviderRequest::onboarding_link(account_id, &job.id, return_url, *mode)?,
            )
            .await?;
            let url = provider_text(&link, "url")?;
            let expires = link
                .get("expires_at")
                .and_then(Value::as_i64)
                .and_then(|t| t.checked_mul(1000))
                .filter(|t| *t > now)
                .ok_or_else(provider_mismatch)?;
            if !stripe_hosted_url(url, "connect.stripe.com") {
                return Err(provider_mismatch());
            }
            Ok(StripeWorkOutcome::Connection {
                profile,
                onboarding_url: url.into(),
                expires_at: expires,
            })
        }
        StripeWork::Checkout {
            payment,
            return_url,
        } => {
            let created = call(
                provider,
                authority,
                &job.payload,
                StripeProviderRequest::checkout(payment, return_url, now)?,
            )
            .await?;
            let id = provider_text(&created, "id")?;
            let mut captured = payment.clone();
            captured.provider_id = Some(id.into());
            // Retrieve after an idempotent create: its cached response might
            // precede a customer payment completed while a worker restarted.
            let session = call(
                provider,
                authority,
                &job.payload,
                StripeProviderRequest::lookup_checkout(&captured)?,
            )
            .await?;
            Ok(StripeWorkOutcome::Checkout(
                checkout_evidence(provider, authority, &job.payload, &captured, session).await?,
            ))
        }
        StripeWork::PromptPay { payment } => {
            let created = call(
                provider,
                authority,
                &job.payload,
                StripeProviderRequest::promptpay_intent(payment, now)?,
            )
            .await?;
            let id = provider_text(&created, "id")?.to_owned();
            if !stripe_id(&id, "pi_") {
                return Err(provider_mismatch());
            }
            let mut captured = payment.clone();
            captured.provider_id = Some(id);
            Ok(StripeWorkOutcome::Checkout(
                promptpay_evidence(provider, authority, &job.payload, &captured, now).await?,
            ))
        }
        StripeWork::CheckPayment { payment } => {
            // TS pos-stripe.ts:522-523: no provider attempt yet is retryable
            // POS_CHECKOUT_NOT_CREATED, not evidence mismatch (TS :992);
            // present-but-wrong-prefix ids still mismatch below.
            if payment.provider_id.as_deref().is_none_or(|id| id.is_empty()) {
                return Err(crate::domain::stripe::stripe_invalid(
                    "POS_CHECKOUT_NOT_CREATED",
                    "The provider checkout has not been created yet.",
                ));
            }
            if promptpay_pi(payment) {
                return Ok(StripeWorkOutcome::Checkout(
                    promptpay_evidence(provider, authority, &job.payload, payment, now).await?,
                ));
            }
            let session = call(
                provider,
                authority,
                &job.payload,
                StripeProviderRequest::lookup_checkout(payment)?,
            )
            .await?;
            Ok(StripeWorkOutcome::Checkout(
                checkout_evidence(provider, authority, &job.payload, payment, session).await?,
            ))
        }
        StripeWork::CancelPayment { payment } => {
            if promptpay_pi(payment) {
                // TS :915-919: cancel unless already succeeded/canceled,
                // then check the intent again for the recorded outcome.
                let intent = call(
                    provider,
                    authority,
                    &job.payload,
                    StripeProviderRequest::lookup_payment_intent(payment)?,
                )
                .await?;
                if !matches!(
                    provider_text(&intent, "status")?,
                    "succeeded" | "canceled"
                ) {
                    call(
                        provider,
                        authority,
                        &job.payload,
                        StripeProviderRequest::cancel_payment_intent(payment)?,
                    )
                    .await?;
                }
                return Ok(StripeWorkOutcome::Checkout(
                    promptpay_evidence(provider, authority, &job.payload, payment, now).await?,
                ));
            }
            let session = call(
                provider,
                authority,
                &job.payload,
                StripeProviderRequest::lookup_checkout(payment)?,
            )
            .await?;
            let evidence =
                checkout_evidence(provider, authority, &job.payload, payment, session).await?;
            match evidence {
                StripePaymentEvidence::Open { .. } => {
                    let expired = call(
                        provider,
                        authority,
                        &job.payload,
                        StripeProviderRequest::expire_checkout(payment)?,
                    )
                    .await?;
                    Ok(StripeWorkOutcome::Checkout(
                        checkout_evidence(provider, authority, &job.payload, payment, expired)
                            .await?,
                    ))
                }
                other => Ok(StripeWorkOutcome::Checkout(other)),
            }
        }
        StripeWork::Refund {
            payment,
            refund_payment_id,
            payment_intent_id,
            amount_minor,
            refund_instructions_attempts,
        } => {
            // TS pos-stripe.ts:801-812: replay the original body first;
            // only Stripe's explicit instruction-email rejection permits
            // the next corrected body under its own idempotency key.
            let mut refund: Option<Value> = None;
            for attempt in 0..=refund_instructions_attempts.len() {
                let corrected = if attempt == 0 {
                    None
                } else {
                    Some(refund_instructions_attempts[attempt - 1].as_str())
                };
                match call(
                    provider,
                    authority,
                    &job.payload,
                    StripeProviderRequest::refund_with_instructions(
                        payment,
                        refund_payment_id,
                        payment_intent_id,
                        *amount_minor,
                        corrected,
                        attempt,
                    )?,
                )
                .await
                {
                    Ok(value) => {
                        refund = Some(value);
                        break;
                    }
                    Err(error)
                        if attempt < refund_instructions_attempts.len()
                            && error.code == "POS_PROVIDER_REFUND_EMAIL_RESTRICTED" => {}
                    Err(error) => return Err(error),
                }
            }
            let refund = refund.ok_or_else(|| {
                crate::domain::stripe::stripe_invalid(
                    "POS_PROVIDER_LOOKUP_REQUIRED",
                    "Review the refund with Stripe before another attempt.",
                )
            })?;
            let id = provider_text(&refund, "id")?.to_owned();
            let state = verify_refund(
                &refund,
                payment,
                refund_payment_id,
                payment_intent_id,
                *amount_minor,
                None,
            )?;
            Ok(StripeWorkOutcome::Refund {
                provider_id: id,
                state,
            })
        }
        StripeWork::CheckRefund {
            payment,
            refund_payment_id,
            payment_intent_id,
            amount_minor,
            provider_id,
        } => {
            let refund = call(
                provider,
                authority,
                &job.payload,
                connected_get(payment, "refunds", provider_id)?,
            )
            .await?;
            let state = verify_refund(
                &refund,
                payment,
                refund_payment_id,
                payment_intent_id,
                *amount_minor,
                Some(provider_id),
            )?;
            Ok(StripeWorkOutcome::Refund {
                provider_id: provider_id.clone(),
                state,
            })
        }
        StripeWork::Settlement {
            account_id,
            mode,
            event_type,
            object_id,
        } => {
            // TS settlement() (:727) and charge.succeeded (:667) re-read
            // the resource under the connected account; the signed event
            // object is never trusted for money fields.
            let resource_name = if event_type.starts_with("payout.") {
                "payouts"
            } else if event_type.starts_with("charge.dispute.") {
                "disputes"
            } else {
                "charges"
            };
            let resource = call(
                provider,
                authority,
                &job.payload,
                StripeProviderRequest::settlement_resource(
                    *mode,
                    account_id,
                    resource_name,
                    object_id,
                )?,
            )
            .await?;
            if provider_text(&resource, "id")? != object_id.as_str() {
                return Err(provider_mismatch());
            }
            let signed = |v: &Value, key: &str| -> Result<i64, BusinessError> {
                v.get(key)
                    .and_then(Value::as_i64)
                    .filter(|n| n.unsigned_abs() <= 9_007_199_254_740_991)
                    .ok_or_else(provider_mismatch)
            };
            let fetch_bt = |bt_id: &str| {
                StripeProviderRequest::balance_transaction(
                    *mode,
                    account_id,
                    bt_id,
                )
            };
            let mut balance_transactions = Vec::new();
            if event_type.as_str() == "charge.succeeded" {
                // TS :667-672: no balance_transaction yet, nothing to settle.
                if let Some(bt_id) = resource
                    .get("balance_transaction")
                    .and_then(Value::as_str)
                    .filter(|id| stripe_id(id, "txn_"))
                {
                    let bt = call(provider, authority, &job.payload, fetch_bt(bt_id)?).await?;
                    if provider_text(&bt, "id")? != bt_id
                        || provider_text(&bt, "currency")? != "thb"
                    {
                        return Err(crate::domain::stripe::stripe_invalid(
                            "POS_SETTLEMENT_CURRENCY",
                            "The provider settlement currency is not THB.",
                        ));
                    }
                    signed(&bt, "amount")?;
                    signed(&bt, "fee")?;
                    balance_transactions.push(bt);
                }
                return Ok(StripeWorkOutcome::Settlement {
                    account_id: account_id.clone(),
                    mode: *mode,
                    event_type: event_type.clone(),
                    object_id: object_id.clone(),
                    status: None,
                    amount_minor: None,
                    balance_transactions,
                    payout_items: vec![],
                    manual_balance_transaction: None,
                });
            }
            if provider_text(&resource, "currency")? != "thb" {
                return Err(crate::domain::stripe::stripe_invalid(
                    "POS_SETTLEMENT_CURRENCY",
                    "The provider settlement currency is not THB.",
                ));
            }
            let amount = resource
                .get("amount")
                .and_then(Value::as_i64)
                .filter(|n| *n > 0 && *n <= 9_007_199_254_740_991)
                .ok_or_else(provider_mismatch)?;
            let status = provider_text(&resource, "status")?.to_owned();
            let payout = event_type.starts_with("payout.");
            // TS :733-737: settle every pending balance transaction first.
            let mut pending_ids = Vec::new();
            if let Some(items) = resource
                .get("balance_transactions")
                .and_then(Value::as_array)
            {
                for item in items {
                    let id = item
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|id| stripe_id(id, "txn_"))
                        .ok_or_else(provider_mismatch)?;
                    pending_ids.push(id.to_owned());
                }
            }
            for bt_id in &pending_ids {
                let bt = call(provider, authority, &job.payload, fetch_bt(bt_id)?).await?;
                if provider_text(&bt, "id")? != bt_id
                    || provider_text(&bt, "currency")? != "thb"
                {
                    return Err(crate::domain::stripe::stripe_invalid(
                        "POS_SETTLEMENT_CURRENCY",
                        "The provider settlement currency is not THB.",
                    ));
                }
                signed(&bt, "amount")?;
                signed(&bt, "fee")?;
                balance_transactions.push(bt);
            }
            if payout
                && status == "paid"
                && resource.get("automatic").and_then(Value::as_bool) == Some(false)
            {
                // TS :739-746 manual payout: verified balance movement
                // only, retained for Finance to match; no journal here.
                let bt_id = provider_text(&resource, "balance_transaction")?.to_owned();
                let bt = call(provider, authority, &job.payload, fetch_bt(&bt_id)?).await?;
                if provider_text(&bt, "type")? != "payout"
                    || bt.get("source").and_then(Value::as_str) != Some(object_id.as_str())
                    || provider_text(&bt, "currency")? != "thb"
                    || signed(&bt, "amount")? != -amount
                    || signed(&bt, "net")? != -amount
                    || signed(&bt, "fee")? != 0
                {
                    return Err(crate::domain::stripe::stripe_invalid(
                        "POS_MANUAL_PAYOUT_BALANCE_MISMATCH",
                        "The manual payout balance movement does not match.",
                    ));
                }
                return Ok(StripeWorkOutcome::Settlement {
                    account_id: account_id.clone(),
                    mode: *mode,
                    event_type: event_type.clone(),
                    object_id: object_id.clone(),
                    status: Some(status),
                    amount_minor: Some(amount),
                    balance_transactions,
                    payout_items: vec![],
                    manual_balance_transaction: Some(bt),
                });
            }
            let mut payout_items = Vec::new();
            if payout && status == "paid" {
                // TS :748-777: paginate the payout's balance transactions
                // (100 pages), settle each, and require net sum == amount.
                let mut after: Option<String> = None;
                let mut net_total: i64 = 0;
                for page in 0..100 {
                    let list = call(
                        provider,
                        authority,
                        &job.payload,
                        StripeProviderRequest::payout_balance_transactions(
                            *mode,
                            account_id,
                            object_id,
                            after.as_deref(),
                        )?,
                    )
                    .await?;
                    let data = list
                        .get("data")
                        .and_then(Value::as_array)
                        .ok_or_else(provider_mismatch)?;
                    let has_more = list
                        .get("has_more")
                        .and_then(Value::as_bool)
                        .ok_or_else(provider_mismatch)?;
                    for item in data {
                        let item_id = provider_text(item, "id")?.to_owned();
                        if !stripe_id(&item_id, "txn_") {
                            return Err(provider_mismatch());
                        }
                        let bt =
                            call(provider, authority, &job.payload, fetch_bt(&item_id)?).await?;
                        if provider_text(&bt, "id")? != item_id
                            || provider_text(&bt, "currency")? != "thb"
                        {
                            return Err(crate::domain::stripe::stripe_invalid(
                                "POS_SETTLEMENT_CURRENCY",
                                "The provider settlement currency is not THB.",
                            ));
                        }
                        signed(&bt, "amount")?;
                        signed(&bt, "fee")?;
                        let net = signed(item, "net")?;
                        net_total = net_total.checked_add(net).ok_or_else(provider_mismatch)?;
                        payout_items.push(bt);
                    }
                    if !has_more {
                        break;
                    }
                    if data.is_empty() || page == 99 {
                        return Err(crate::domain::stripe::stripe_invalid(
                            "POS_PAYOUT_TOO_LARGE",
                            "The payout balance transactions exceed the bounded page limit.",
                        ));
                    }
                    after = data
                        .last()
                        .and_then(|item| item.get("id").and_then(Value::as_str))
                        .map(Into::into);
                }
                if net_total != amount {
                    return Err(crate::domain::stripe::stripe_invalid(
                        "POS_PAYOUT_NET_MISMATCH",
                        "The payout balance transaction net does not match the payout amount.",
                    ));
                }
            }
            Ok(StripeWorkOutcome::Settlement {
                account_id: account_id.clone(),
                mode: *mode,
                event_type: event_type.clone(),
                object_id: object_id.clone(),
                status: Some(status),
                amount_minor: Some(amount),
                balance_transactions,
                payout_items,
                manual_balance_transaction: None,
            })
        }
        StripeWork::BalanceSync {
            account_id, mode, ..
        } => {
            // TS pos-stripe.ts:692-699: walk every page at limit=100;
            // more than the bounded 100 pages fail closed. The walk
            // itself settles nothing; returns carry no money fields.
            let mut after: Option<String> = None;
            let mut pages: u32 = 0;
            for page in 0..100u32 {
                let list = call(
                    provider,
                    authority,
                    &job.payload,
                    StripeProviderRequest::balance_transactions(
                        *mode,
                        account_id,
                        after.as_deref(),
                    )?,
                )
                .await?;
                let data = list
                    .get("data")
                    .and_then(Value::as_array)
                    .ok_or_else(provider_mismatch)?;
                let has_more = list
                    .get("has_more")
                    .and_then(Value::as_bool)
                    .ok_or_else(provider_mismatch)?;
                pages += 1;
                if !has_more {
                    return Ok(StripeWorkOutcome::BalanceSync {
                        account_id: account_id.clone(),
                        mode: *mode,
                        pages,
                    });
                }
                if data.is_empty() || page == 99 {
                    return Err(crate::domain::stripe::stripe_invalid(
                        "POS_PAYOUT_TOO_LARGE",
                        "The balance transactions exceed the bounded page limit.",
                    ));
                }
                after = Some(provider_text(data.last().ok_or_else(provider_mismatch)?, "id")?.to_owned());
            }
            Err(crate::domain::stripe::stripe_invalid(
                "POS_PAYOUT_TOO_LARGE",
                "The balance transactions exceed the bounded page limit.",
            ))
        }
    }
}
fn verify_account_metadata(
    account: &Value,
    payload: &StripeWorkPayload,
) -> Result<(), BusinessError> {
    let metadata = account.get("metadata").ok_or_else(provider_mismatch)?;
    if provider_text(metadata, "erpx_company_id")? != payload.actor.company_id
        || provider_text(metadata, "erpx_holding_id")? != payload.actor.holding_id
    {
        return Err(provider_mismatch());
    }
    Ok(())
}
