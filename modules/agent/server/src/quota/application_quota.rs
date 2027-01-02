//! Per-Company AI quota reservation/finish. The port owns the Company advisory
//! lock and ledger; this layer only validates facts and maps decisions.
use crate::quota::domain_quota::{
    FundingSource, QuotaFinish, QuotaOutcome, QuotaReservation, quota_exhausted,
    reservation_unavailable,
};
use crate::transport::domain_transport::loopback_literal_of;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::future::Future;

const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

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

fn provider_admitted(reservation: &QuotaReservation) -> bool {
    matches!(reservation.funding_source, FundingSource::Local)
        == loopback_literal_of(&reservation.provider.to_ascii_lowercase()).is_some()
}

fn gateway_blocked() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "AI_GATEWAY_BLOCKED",
        "This AI request provider does not match its funding source.",
    )
}

pub async fn reserve_company_quota<P: CompanyQuotaPorts>(
    ports: &mut P,
    reservation: &QuotaReservation,
) -> Result<Value, P::Error> {
    reservation.validate()?;
    if !provider_admitted(reservation) {
        return Err(gateway_blocked().into());
    }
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
    let rejected = QuotaFinish {
        input_tokens: 0,
        output_tokens: 0,
        units: BTreeMap::new(),
        ..finish.clone()
    };
    let finish = if finish.outcome == QuotaOutcome::Failed {
        &rejected
    } else {
        finish
    };
    if finish.input_tokens > MAX_SAFE_INTEGER
        || finish.output_tokens > MAX_SAFE_INTEGER
        || finish
            .units
            .values()
            .any(|value| *value > MAX_SAFE_INTEGER)
    {
        return Err(BusinessError::invalid(
            "AI_QUOTA_INPUT_INVALID",
            "Provide valid AI quota completion facts.",
        )
        .into());
    }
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
    use crate::quota::domain_quota::FundingSource;

    struct Fake {
        accepted: bool,
        reserves: Vec<QuotaReservation>,
        finishes: Vec<QuotaFinish>,
    }

    impl CompanyQuotaPorts for Fake {
        type Error = BusinessError;

        async fn reserve(&mut self, reservation: &QuotaReservation) -> Result<bool, Self::Error> {
            self.reserves.push(reservation.clone());
            Ok(self.accepted)
        }

        async fn finish(&mut self, finish: &QuotaFinish) -> Result<bool, Self::Error> {
            self.finishes.push(finish.clone());
            Ok(self.accepted)
        }
    }

    struct Row {
        reservation: QuotaReservation,
        status: &'static str,
        input_tokens: i64,
        output_tokens: i64,
        units: BTreeMap<String, i64>,
    }

    struct Ledger {
        rows: Vec<Row>,
    }

    impl CompanyQuotaPorts for Ledger {
        type Error = BusinessError;

        async fn reserve(&mut self, reservation: &QuotaReservation) -> Result<bool, Self::Error> {
            if let Some(existing) = self
                .rows
                .iter()
                .find(|row| row.reservation.request_id == reservation.request_id)
            {
                let stored = &existing.reservation;
                let matches = stored.company_id == reservation.company_id
                    && stored.usage_id == reservation.usage_id
                    && stored.holding_id == reservation.holding_id
                    && stored.branch_id == reservation.branch_id
                    && stored.connection_id == reservation.connection_id
                    && stored.funding_source == reservation.funding_source
                    && stored.provider == reservation.provider
                    && stored.model == reservation.model
                    && stored.feature == reservation.feature
                    && stored.effective_reservation_satang()
                        == reservation.effective_reservation_satang();
                if !matches {
                    return Err(BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::Conflict,
                        "AI_QUOTA_REQUEST_CONFLICT",
                        "This AI request id already exists with different quota facts.",
                    ));
                }
                if existing.status != "reserved" {
                    return Err(reservation_unavailable());
                }
                return Ok(true);
            }
            self.rows.push(Row {
                reservation: reservation.clone(),
                status: "reserved",
                input_tokens: 0,
                output_tokens: 0,
                units: BTreeMap::new(),
            });
            Ok(true)
        }

        async fn finish(&mut self, finish: &QuotaFinish) -> Result<bool, Self::Error> {
            let Some(row) = self.rows.iter_mut().find(|row| {
                row.reservation.request_id == finish.request_id
                    && row.reservation.company_id == finish.company_id
            }) else {
                return Ok(false);
            };
            if row.status != "reserved" {
                return Ok(false);
            }
            row.status = finish.outcome.as_str();
            row.input_tokens = finish.input_tokens;
            row.output_tokens = finish.output_tokens;
            row.units = finish.units.clone();
            Ok(true)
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
        if funding_source == FundingSource::Local {
            reservation.provider = "127.0.0.1:11434".into();
        }
        reservation
    }

    #[tokio::test]
    async fn reserve_response_uses_effective_chargeable_reservation() {
        let mut ports = Fake {
            accepted: true,
            reserves: Vec::new(),
            finishes: Vec::new(),
        };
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
        let mut ports = Fake {
            accepted: false,
            reserves: Vec::new(),
            finishes: Vec::new(),
        };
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

    #[tokio::test]
    async fn reserve_blocks_provider_funding_mismatch_before_port_call() {
        let mut ports = Fake {
            accepted: true,
            reserves: Vec::new(),
            finishes: Vec::new(),
        };
        for (funding, provider) in [
            (FundingSource::Erpx, "127.0.0.1:11434"),
            (FundingSource::Byok, "localhost:11434"),
            (FundingSource::Local, "api.provider.example"),
            (FundingSource::Local, "localhost.evil.example:11434"),
        ] {
            let mut blocked = reservation(funding);
            blocked.provider = provider.into();
            let err = reserve_company_quota(&mut ports, &blocked)
                .await
                .unwrap_err();
            assert_eq!(err.code, "AI_GATEWAY_BLOCKED");
        }
        assert!(ports.reserves.is_empty());

        for (funding, provider, expected) in [
            (FundingSource::Erpx, "api.provider.example", 500),
            (FundingSource::Byok, "api.provider.example", 0),
            (FundingSource::Local, "127.0.0.1:11434", 0),
            (FundingSource::Local, "LOCALHOST:11434", 0),
        ] {
            let mut admitted = reservation(funding);
            admitted.provider = provider.into();
            let value = reserve_company_quota(&mut ports, &admitted)
                .await
                .unwrap();
            assert_eq!(value["reservationSatang"], expected);
        }
        assert_eq!(ports.reserves.len(), 4);
    }

    fn finish(outcome: QuotaOutcome, input_tokens: i64, output_tokens: i64) -> QuotaFinish {
        QuotaFinish {
            request_id: "request-1".into(),
            company_id: "company-1".into(),
            outcome,
            input_tokens,
            output_tokens,
            units: BTreeMap::from([("image".into(), 1)]),
            now: 600,
        }
    }

    #[tokio::test]
    async fn failed_finish_records_no_provider_consumption() {
        let mut ports = Fake {
            accepted: true,
            reserves: Vec::new(),
            finishes: Vec::new(),
        };
        let value = finish_company_quota(
            &mut ports,
            &finish(QuotaOutcome::Failed, 100, 50),
        )
        .await
        .unwrap();
        assert_eq!(value["status"], "failed");
        assert_eq!(value["inputTokens"], 0);
        assert_eq!(value["outputTokens"], 0);
        assert_eq!(ports.finishes.len(), 1);
        assert_eq!(ports.finishes[0].input_tokens, 0);
        assert_eq!(ports.finishes[0].output_tokens, 0);
        assert!(ports.finishes[0].units.is_empty());

        let value = finish_company_quota(
            &mut ports,
            &finish(QuotaOutcome::Succeeded, 100, 50),
        )
        .await
        .unwrap();
        assert_eq!(value["inputTokens"], 100);
        assert_eq!(ports.finishes[1].input_tokens, 100);
        assert_eq!(ports.finishes[1].units["image"], 1);
    }

    #[tokio::test]
    async fn finish_rejects_consumption_above_safe_integer() {
        let mut ports = Fake {
            accepted: true,
            reserves: Vec::new(),
            finishes: Vec::new(),
        };
        for mut value_finish in [
            finish(QuotaOutcome::Succeeded, MAX_SAFE_INTEGER + 1, 0),
            finish(QuotaOutcome::Succeeded, 0, MAX_SAFE_INTEGER + 1),
        ] {
            let err = finish_company_quota(&mut ports, &value_finish)
                .await
                .unwrap_err();
            assert_eq!(err.code, "AI_QUOTA_INPUT_INVALID");
            value_finish = finish(QuotaOutcome::Succeeded, 0, 0);
            value_finish.units.insert("units".into(), MAX_SAFE_INTEGER + 1);
            let err = finish_company_quota(&mut ports, &value_finish)
                .await
                .unwrap_err();
            assert_eq!(err.code, "AI_QUOTA_INPUT_INVALID");
        }
        assert!(ports.finishes.is_empty());

        let value = finish_company_quota(
            &mut ports,
            &finish(QuotaOutcome::Succeeded, MAX_SAFE_INTEGER, MAX_SAFE_INTEGER),
        )
        .await
        .unwrap();
        assert_eq!(value["inputTokens"].as_i64(), Some(MAX_SAFE_INTEGER));
        assert_eq!(ports.finishes.len(), 1);
    }

    #[tokio::test]
    async fn duplicate_reserve_replays_without_second_debit() {
        let mut ports = Ledger { rows: Vec::new() };
        let mut first = reservation(FundingSource::Erpx);
        first.reservation_satang = MAX_SAFE_INTEGER;
        let value = reserve_company_quota(&mut ports, &first).await.unwrap();
        assert_eq!(value["status"], "reserved");
        assert_eq!(
            value["reservationSatang"].as_i64(),
            Some(MAX_SAFE_INTEGER)
        );

        let replay = reserve_company_quota(&mut ports, &first).await.unwrap();
        assert_eq!(replay, value);
        assert_eq!(ports.rows.len(), 1);

        let mut conflicting = reservation(FundingSource::Byok);
        conflicting.reservation_satang = MAX_SAFE_INTEGER;
        let err = reserve_company_quota(&mut ports, &conflicting)
            .await
            .unwrap_err();
        assert_eq!(err.code, "AI_QUOTA_REQUEST_CONFLICT");
        assert_eq!(ports.rows.len(), 1);

        let mut conflicting = first.clone();
        conflicting.reservation_satang = 999;
        let err = reserve_company_quota(&mut ports, &conflicting)
            .await
            .unwrap_err();
        assert_eq!(err.code, "AI_QUOTA_REQUEST_CONFLICT");
        assert_eq!(ports.rows.len(), 1);

        let mut conflicting = first.clone();
        conflicting.provider = "anthropic".into();
        let err = reserve_company_quota(&mut ports, &conflicting)
            .await
            .unwrap_err();
        assert_eq!(err.code, "AI_QUOTA_REQUEST_CONFLICT");
        assert_eq!(ports.rows.len(), 1);

        let finished = finish_company_quota(&mut ports, &finish(QuotaOutcome::Succeeded, 100, 50))
            .await
            .unwrap();
        assert_eq!(finished["status"], "succeeded");

        let err = reserve_company_quota(&mut ports, &first).await.unwrap_err();
        assert_eq!(err.code, "AI_QUOTA_RESERVATION_UNAVAILABLE");
        assert_eq!(ports.rows.len(), 1);

        let mut conflicting = first.clone();
        conflicting.model = "model-2".into();
        let err = reserve_company_quota(&mut ports, &conflicting)
            .await
            .unwrap_err();
        assert_eq!(err.code, "AI_QUOTA_REQUEST_CONFLICT");
        assert_eq!(ports.rows.len(), 1);
    }

    #[tokio::test]
    async fn duplicate_finish_and_cross_tenant_attempts_never_settle_twice() {
        let mut ports = Ledger { rows: Vec::new() };
        let mut first = reservation(FundingSource::Erpx);
        first.reservation_satang = MAX_SAFE_INTEGER;
        let value = reserve_company_quota(&mut ports, &first).await.unwrap();
        assert_eq!(
            value["reservationSatang"].as_i64(),
            Some(MAX_SAFE_INTEGER)
        );

        let mut foreign = first.clone();
        foreign.company_id = "company-2".into();
        let err = reserve_company_quota(&mut ports, &foreign)
            .await
            .unwrap_err();
        assert_eq!(err.code, "AI_QUOTA_REQUEST_CONFLICT");
        assert_eq!(ports.rows.len(), 1);
        assert_eq!(ports.rows[0].reservation.company_id, "company-1");

        let mut foreign_finish = finish(QuotaOutcome::Succeeded, 100, 50);
        foreign_finish.company_id = "company-2".into();
        let err = finish_company_quota(&mut ports, &foreign_finish)
            .await
            .unwrap_err();
        assert_eq!(err.code, "AI_QUOTA_RESERVATION_UNAVAILABLE");
        assert_eq!(ports.rows[0].status, "reserved");

        let settled = finish_company_quota(
            &mut ports,
            &finish(QuotaOutcome::Succeeded, 100, 50),
        )
        .await
        .unwrap();
        assert_eq!(settled["status"], "succeeded");
        assert_eq!(ports.rows[0].input_tokens, 100);
        assert_eq!(ports.rows[0].output_tokens, 50);

        let err = finish_company_quota(
            &mut ports,
            &finish(QuotaOutcome::Succeeded, 100, 50),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "AI_QUOTA_RESERVATION_UNAVAILABLE");
        assert_eq!(ports.rows[0].status, "succeeded");
        assert_eq!(ports.rows[0].input_tokens, 100);
        assert_eq!(ports.rows[0].output_tokens, 50);
        assert_eq!(ports.rows[0].units, BTreeMap::from([("image".into(), 1)]));

        let mut differing_units = finish(QuotaOutcome::Succeeded, 100, 50);
        differing_units.units.insert("image".into(), 2);
        for retry in [
            finish(QuotaOutcome::Succeeded, 999, 999),
            finish(QuotaOutcome::Failed, 100, 50),
            differing_units,
        ] {
            let err = finish_company_quota(&mut ports, &retry).await.unwrap_err();
            assert_eq!(err.code, "AI_QUOTA_RESERVATION_UNAVAILABLE");
            assert_eq!(ports.rows[0].status, "succeeded");
            assert_eq!(ports.rows[0].input_tokens, 100);
            assert_eq!(ports.rows[0].output_tokens, 50);
            assert_eq!(ports.rows[0].units, BTreeMap::from([("image".into(), 1)]));
        }
        assert_eq!(ports.rows.len(), 1);

        let mut ports = Ledger { rows: Vec::new() };
        reserve_company_quota(&mut ports, &first).await.unwrap();
        let failed = finish_company_quota(
            &mut ports,
            &finish(QuotaOutcome::Failed, 100, 50),
        )
        .await
        .unwrap();
        assert_eq!(failed["status"], "failed");
        let err = finish_company_quota(
            &mut ports,
            &finish(QuotaOutcome::Failed, 100, 50),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "AI_QUOTA_RESERVATION_UNAVAILABLE");
        assert_eq!(ports.rows[0].status, "failed");
        assert_eq!(ports.rows[0].input_tokens, 0);
        assert_eq!(ports.rows[0].output_tokens, 0);
        assert!(ports.rows[0].units.is_empty());
    }
}
