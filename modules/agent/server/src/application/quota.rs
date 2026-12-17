//! Per-Company AI quota reservation/finish. The port owns the Company advisory
//! lock and ledger; this layer only validates facts and maps decisions.
use crate::domain::quota::{
    QuotaFinish, QuotaReservation, quota_exhausted, reservation_unavailable,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use std::future::Future;

pub trait CompanyQuotaPorts {
    type Error: From<BusinessError> + Send;

    /// Acquire the retained `ai-request-budget:<company>` transaction lock and
    /// insert one reservation when the Company still has request capacity.
    fn reserve(
        &mut self,
        reservation: &QuotaReservation,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// Complete a reservation exactly once. This never changes the quota lock
    /// or creates a second ledger row.
    fn finish(
        &mut self,
        finish: &QuotaFinish,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}

pub async fn reserve_company_quota<P: CompanyQuotaPorts>(
    ports: &mut P,
    reservation: &QuotaReservation,
) -> Result<Value, P::Error> {
    reservation.validate()?;
    if !ports.reserve(reservation).await? {
        return Err(quota_exhausted().into());
    }
    Ok(json!({
        "id": reservation.request_id,
        "status": "reserved",
        "reservationSatang": reservation.effective_reservation_satang(),
    }))
}

pub async fn finish_company_quota<P: CompanyQuotaPorts>(
    ports: &mut P,
    finish: &QuotaFinish,
) -> Result<Value, P::Error> {
    finish.validate()?;
    if !ports.finish(finish).await? {
        return Err(reservation_unavailable().into());
    }
    Ok(json!({
        "id": finish.request_id,
        "status": finish.outcome.as_str(),
        "inputTokens": finish.input_tokens,
        "outputTokens": finish.output_tokens,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::quota::FundingSource;

    struct Fake {
        accepted: bool,
    }

    impl CompanyQuotaPorts for Fake {
        type Error = BusinessError;

        async fn reserve(&mut self, _reservation: &QuotaReservation) -> Result<bool, Self::Error> {
            Ok(self.accepted)
        }

        async fn finish(&mut self, _finish: &QuotaFinish) -> Result<bool, Self::Error> {
            Ok(self.accepted)
        }
    }

    fn reservation(funding_source: FundingSource) -> QuotaReservation {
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
        reservation.funding_source = funding_source;
        reservation.reservation_satang = 500;
        reservation
    }

    #[tokio::test]
    async fn reserve_response_uses_effective_chargeable_reservation() {
        let mut ports = Fake { accepted: true };
        for (funding, expected) in [
            (FundingSource::Erpx, 500),
            (FundingSource::Byok, 0),
            (FundingSource::Local, 0),
        ] {
            let value = reserve_company_quota(&mut ports, &reservation(funding))
                .await
                .unwrap();
            assert_eq!(value["reservationSatang"], expected);
            assert_eq!(value["status"], "reserved");
        }
    }

    #[tokio::test]
    async fn reserve_response_rejects_exhausted_quota_for_every_funding() {
        let mut ports = Fake { accepted: false };
        for funding in [
            FundingSource::Erpx,
            FundingSource::Byok,
            FundingSource::Local,
        ] {
            let err = reserve_company_quota(&mut ports, &reservation(funding))
                .await
                .unwrap_err();
            assert_eq!(err.code, "AI_QUOTA_EXHAUSTED");
        }
    }
}
