//! Per-Company AI request quota facts. The owner never stores prompts,
//! completions or credentials in the quota ledger.
use erpx_platform_shared_server::public::BusinessError;
use std::collections::BTreeMap;

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("AI_QUOTA_INPUT_INVALID", message)
}

const MAX_SAFE_SATANG: i64 = 9_007_199_254_740_991;

fn bounded_id(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn cost_plus_conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Conflict,
        code,
        message,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FundingSource {
    Erpx,
    Byok,
    Local,
}

impl FundingSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Erpx => "erpx",
            Self::Byok => "byok",
            Self::Local => "local",
        }
    }

    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        match value {
            "erpx" => Ok(Self::Erpx),
            "byok" => Ok(Self::Byok),
            "local" => Ok(Self::Local),
            _ => Err(validation("Provide a known AI funding source.")),
        }
    }

    pub fn is_erpx_funded(self) -> bool {
        matches!(self, Self::Erpx)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rate_cost_plus(
        self,
        outcome: QuotaOutcome,
        reconciled: bool,
        request_id: &str,
        provider_statement_id: &str,
        verified_provider_cost_satang: i64,
        markup_percent: Option<i64>,
        price_revision_id: Option<&str>,
    ) -> Result<AiRatedCostPlusCharge, BusinessError> {
        if !self.is_erpx_funded() {
            return Err(cost_plus_conflict(
                "AI_COST_PLUS_FUNDING_NOT_CHARGEABLE",
                "Only ERPX-funded AI provider cost can be rated as an ERPX AI charge.",
            ));
        }
        if outcome != QuotaOutcome::Succeeded {
            return Err(cost_plus_conflict(
                "AI_COST_PLUS_REQUEST_NOT_SUCCEEDED",
                "Only a succeeded ERPX AI request can be rated.",
            ));
        }
        if !reconciled {
            return Err(cost_plus_conflict(
                "AI_COST_PLUS_COST_NOT_RECONCILED",
                "ERPX AI cost can be rated only after complete statement reconciliation.",
            ));
        }
        if !bounded_id(request_id, 180) || !bounded_id(provider_statement_id, 180) {
            return Err(validation(
                "Provide bounded AI cost-plus request and statement facts.",
            ));
        }
        let price_revision_id = price_revision_id
            .filter(|value| bounded_id(value, 180))
            .ok_or_else(|| {
                BusinessError::invalid(
                    "AI_COST_PLUS_PRICE_REVISION_REQUIRED",
                    "An approved price revision is required to rate ERPX AI cost.",
                )
            })?;
        let markup_percent = markup_percent.ok_or_else(|| {
            BusinessError::invalid(
                "AI_COST_PLUS_PRICE_UNAVAILABLE",
                "The ERPX AI cost-plus markup is not defined by an approved price revision.",
            )
        })?;
        if !(0..=100).contains(&markup_percent) {
            return Err(BusinessError::invalid(
                "AI_COST_PLUS_MARKUP_INVALID",
                "The ERPX AI cost-plus markup must be between 0 and 100 percent.",
            ));
        }
        if !(0..=MAX_SAFE_SATANG).contains(&verified_provider_cost_satang) {
            return Err(BusinessError::invalid(
                "AI_COST_PLUS_VERIFIED_COST_INVALID",
                "Verified ERPX AI provider cost must be a nonnegative safe integer.",
            ));
        }
        let rated = (i128::from(verified_provider_cost_satang)
            * i128::from(100 + markup_percent)
            + 50)
            / 100;
        if rated > i128::from(MAX_SAFE_SATANG) {
            return Err(BusinessError::invalid(
                "AI_COST_PLUS_CHARGE_OUT_OF_RANGE",
                "The rated ERPX AI charge exceeds the safe integer range.",
            ));
        }
        Ok(AiRatedCostPlusCharge {
            request_id: request_id.to_owned(),
            provider_statement_id: provider_statement_id.to_owned(),
            funding_source: self,
            verified_provider_cost_satang,
            markup_percent,
            price_revision_id: price_revision_id.to_owned(),
            rated_charge_satang: rated as i64,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiRatedCostPlusCharge {
    pub request_id: String,
    pub provider_statement_id: String,
    pub funding_source: FundingSource,
    pub verified_provider_cost_satang: i64,
    pub markup_percent: i64,
    pub price_revision_id: String,
    pub rated_charge_satang: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaReservation {
    pub request_id: String,
    pub usage_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub connection_id: Option<String>,
    pub funding_source: FundingSource,
    pub provider: String,
    pub model: String,
    pub feature: String,
    pub reservation_satang: i64,
    pub monthly_request_limit: i64,
    pub window_start: i64,
    pub window_end: i64,
    pub now: i64,
}

impl QuotaReservation {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        request_id: impl Into<String>,
        usage_id: impl Into<String>,
        holding_id: impl Into<String>,
        company_id: impl Into<String>,
        provider: impl Into<String>,
        model: impl Into<String>,
        feature: impl Into<String>,
        monthly_request_limit: i64,
        window_start: i64,
        window_end: i64,
        now: i64,
    ) -> Result<Self, BusinessError> {
        let reservation = Self {
            request_id: request_id.into(),
            usage_id: usage_id.into(),
            holding_id: holding_id.into(),
            company_id: company_id.into(),
            branch_id: None,
            connection_id: None,
            funding_source: FundingSource::Erpx,
            provider: provider.into(),
            model: model.into(),
            feature: feature.into(),
            reservation_satang: 0,
            monthly_request_limit,
            window_start,
            window_end,
            now,
        };
        reservation.validate()?;
        Ok(reservation)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        let bounded = |value: &str, max: usize| {
            !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
        };
        if !bounded(&self.request_id, 180)
            || !bounded(&self.usage_id, 180)
            || !bounded(&self.holding_id, 180)
            || !bounded(&self.company_id, 180)
            || !bounded(&self.provider, 120)
            || !bounded(&self.model, 200)
            || !bounded(&self.feature, 120)
            || self
                .branch_id
                .as_deref()
                .is_some_and(|value| !bounded(value, 180))
            || self
                .connection_id
                .as_deref()
                .is_some_and(|value| !bounded(value, 180))
        {
            return Err(validation("Provide bounded AI quota scope facts."));
        }
        if self.monthly_request_limit < 1
            || self.reservation_satang < 0
            || self.window_start < 0
            || self.window_end <= self.window_start
        {
            return Err(validation("Provide a valid AI quota window and limit."));
        }
        Ok(())
    }

    pub fn effective_reservation_satang(&self) -> i64 {
        if self.funding_source.is_erpx_funded() {
            self.reservation_satang
        } else {
            0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaOutcome {
    Succeeded,
    Failed,
}

impl QuotaOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }

    pub fn is_succeeded(self) -> bool {
        matches!(self, Self::Succeeded)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaFinish {
    pub request_id: String,
    pub company_id: String,
    pub outcome: QuotaOutcome,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub units: BTreeMap<String, i64>,
    pub now: i64,
}

impl QuotaFinish {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.request_id.trim().is_empty()
            || self.request_id.chars().count() > 180
            || self.company_id.trim().is_empty()
            || self.company_id.chars().count() > 180
            || self.input_tokens < 0
            || self.output_tokens < 0
            || self.now < 0
            || self
                .units
                .iter()
                .any(|(key, value)| key.is_empty() || key.chars().count() > 80 || *value < 0)
        {
            return Err(validation("Provide valid AI quota completion facts."));
        }
        Ok(())
    }
}

pub fn quota_exhausted() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Conflict,
        "AI_QUOTA_EXHAUSTED",
        "This Company's AI request allowance is exhausted for the current month.",
    )
}

pub fn reservation_unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Conflict,
        "AI_QUOTA_RESERVATION_UNAVAILABLE",
        "This AI request reservation is no longer active.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn funding_source_labels_are_distinct() {
        assert_eq!(FundingSource::Erpx.as_str(), "erpx");
        assert_eq!(FundingSource::Byok.as_str(), "byok");
        assert_eq!(FundingSource::Local.as_str(), "local");
        assert_ne!(FundingSource::Local, FundingSource::Byok);
        assert_ne!(FundingSource::Local, FundingSource::Erpx);
    }

    #[test]
    fn funding_source_parse_is_strict_and_only_erpx_is_funded_by_erpx() {
        assert_eq!(FundingSource::parse("erpx").unwrap(), FundingSource::Erpx);
        assert_eq!(FundingSource::parse("byok").unwrap(), FundingSource::Byok);
        assert_eq!(FundingSource::parse("local").unwrap(), FundingSource::Local);
        for unknown in ["", "ERPX", "simulation", "unknown"] {
            assert_eq!(
                FundingSource::parse(unknown).unwrap_err().code,
                "AI_QUOTA_INPUT_INVALID"
            );
        }
        assert!(FundingSource::Erpx.is_erpx_funded());
        assert!(!FundingSource::Byok.is_erpx_funded());
        assert!(!FundingSource::Local.is_erpx_funded());
        assert!(QuotaOutcome::Succeeded.is_succeeded());
        assert!(!QuotaOutcome::Failed.is_succeeded());
    }

    #[test]
    fn byok_and_local_are_never_rated_as_an_erpx_charge() {
        for funding in [FundingSource::Byok, FundingSource::Local] {
            assert_eq!(
                funding
                    .rate_cost_plus(
                        QuotaOutcome::Succeeded,
                        true,
                        "request-1",
                        "statement-1",
                        1_000,
                        Some(10),
                        Some("price-revision-1"),
                    )
                    .unwrap_err()
                    .code,
                "AI_COST_PLUS_FUNDING_NOT_CHARGEABLE"
            );
        }
    }

    #[test]
    fn failed_or_unreconciled_erpx_cost_is_never_rated() {
        assert_eq!(
            FundingSource::Erpx
                .rate_cost_plus(
                    QuotaOutcome::Failed,
                    true,
                    "request-1",
                    "statement-1",
                    1_000,
                    Some(10),
                    Some("price-revision-1"),
                )
                .unwrap_err()
                .code,
            "AI_COST_PLUS_REQUEST_NOT_SUCCEEDED"
        );
        assert_eq!(
            FundingSource::Erpx
                .rate_cost_plus(
                    QuotaOutcome::Succeeded,
                    false,
                    "request-1",
                    "statement-1",
                    1_000,
                    Some(10),
                    Some("price-revision-1"),
                )
                .unwrap_err()
                .code,
            "AI_COST_PLUS_COST_NOT_RECONCILED"
        );
    }

    #[test]
    fn erpx_cost_without_contractual_price_inputs_is_never_rated() {
        assert_eq!(
            FundingSource::Erpx
                .rate_cost_plus(
                    QuotaOutcome::Succeeded,
                    true,
                    "request-1",
                    "statement-1",
                    1_000,
                    None,
                    Some("price-revision-1"),
                )
                .unwrap_err()
                .code,
            "AI_COST_PLUS_PRICE_UNAVAILABLE"
        );
        assert_eq!(
            FundingSource::Erpx
                .rate_cost_plus(
                    QuotaOutcome::Succeeded,
                    true,
                    "request-1",
                    "statement-1",
                    1_000,
                    Some(10),
                    None,
                )
                .unwrap_err()
                .code,
            "AI_COST_PLUS_PRICE_REVISION_REQUIRED"
        );
        for markup in [101, -1] {
            assert_eq!(
                FundingSource::Erpx
                    .rate_cost_plus(
                        QuotaOutcome::Succeeded,
                        true,
                        "request-1",
                        "statement-1",
                        1_000,
                        Some(markup),
                        Some("price-revision-1"),
                    )
                    .unwrap_err()
                    .code,
                "AI_COST_PLUS_MARKUP_INVALID"
            );
        }
    }

    #[test]
    fn erpx_cost_plus_rounds_half_up_and_carries_audit_facts() {
        let charge = FundingSource::Erpx
            .rate_cost_plus(
                QuotaOutcome::Succeeded,
                true,
                "request-1",
                "statement-1",
                1_000,
                Some(10),
                Some("price-revision-1"),
            )
            .unwrap();
        assert_eq!(charge.request_id, "request-1");
        assert_eq!(charge.provider_statement_id, "statement-1");
        assert_eq!(charge.funding_source, FundingSource::Erpx);
        assert_eq!(charge.verified_provider_cost_satang, 1_000);
        assert_eq!(charge.markup_percent, 10);
        assert_eq!(charge.price_revision_id, "price-revision-1");
        assert_eq!(charge.rated_charge_satang, 1_100);
        let rounded = FundingSource::Erpx
            .rate_cost_plus(
                QuotaOutcome::Succeeded,
                true,
                "request-2",
                "statement-1",
                5,
                Some(10),
                Some("price-revision-1"),
            )
            .unwrap();
        assert_eq!(rounded.rated_charge_satang, 6);
        let zero_markup = FundingSource::Erpx
            .rate_cost_plus(
                QuotaOutcome::Succeeded,
                true,
                "request-3",
                "statement-1",
                1_000,
                Some(0),
                Some("price-revision-1"),
            )
            .unwrap();
        assert_eq!(zero_markup.rated_charge_satang, 1_000);
        let capped_markup = FundingSource::Erpx
            .rate_cost_plus(
                QuotaOutcome::Succeeded,
                true,
                "request-4",
                "statement-1",
                1_000,
                Some(100),
                Some("price-revision-1"),
            )
            .unwrap();
        assert_eq!(capped_markup.rated_charge_satang, 2_000);
        for invalid in [-1, MAX_SAFE_SATANG + 1] {
            assert_eq!(
                FundingSource::Erpx
                    .rate_cost_plus(
                        QuotaOutcome::Succeeded,
                        true,
                        "request-5",
                        "statement-1",
                        invalid,
                        Some(10),
                        Some("price-revision-1"),
                    )
                    .unwrap_err()
                    .code,
                "AI_COST_PLUS_VERIFIED_COST_INVALID"
            );
        }
    }

    #[test]
    fn effective_reservation_is_zero_for_byok_and_local() {
        let mut reservation = QuotaReservation::new(
            "request-1",
            "usage-1",
            "holding-1",
            "company-1",
            "openai",
            "model-1",
            "feature-1",
            10,
            0,
            1_000,
            500,
        )
        .unwrap();
        reservation.reservation_satang = 500;
        assert_eq!(reservation.effective_reservation_satang(), 500);
        reservation.funding_source = FundingSource::Byok;
        assert!(reservation.validate().is_ok());
        assert_eq!(reservation.effective_reservation_satang(), 0);
        reservation.funding_source = FundingSource::Local;
        assert!(reservation.validate().is_ok());
        assert_eq!(reservation.effective_reservation_satang(), 0);
    }
}
