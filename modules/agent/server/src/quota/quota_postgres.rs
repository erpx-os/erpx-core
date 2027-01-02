//! PostgreSQL per-Company AI quota ledger. The retained owner used one
//! transaction advisory lock to serialize every AI reservation for a Company;
//! this adapter keeps the same lock key and the bounded request facts.
use crate::quota::application_quota::CompanyQuotaPorts;
use crate::quota::domain_quota::{
    QuotaFinish, QuotaOutcome, QuotaReservation, reservation_unavailable,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection, Row};

pub type QuotaError = PgTransactionError<BusinessError>;

const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

const FINISH_SQL: &str = "UPDATE ai_gateway_requests SET status=$1,input_tokens=$2,output_tokens=$3,units_json=$4::jsonb,completed_at=$5 WHERE id=$6 AND company_id=$7 AND status='reserved'";

pub struct PgCompanyQuota<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgCompanyQuota<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    fn settled(finish: &QuotaFinish) -> Result<(i64, i64, String), QuotaError> {
        if finish.outcome == QuotaOutcome::Failed {
            return Ok((0, 0, "{}".to_owned()));
        }
        if !(0..=MAX_SAFE_INTEGER).contains(&finish.input_tokens)
            || !(0..=MAX_SAFE_INTEGER).contains(&finish.output_tokens)
            || finish
                .units
                .values()
                .any(|value| !(0..=MAX_SAFE_INTEGER).contains(value))
        {
            return Err(
                BusinessError::invalid("AI_QUOTA_INPUT_INVALID", "Provide valid AI quota units.")
                    .into(),
            );
        }
        let units = serde_json::to_string(&finish.units).map_err(|_| {
            BusinessError::invalid("AI_QUOTA_INPUT_INVALID", "Provide valid AI quota units.")
        })?;
        Ok((finish.input_tokens, finish.output_tokens, units))
    }

    async fn require_transaction(connection: &mut PgConnection) -> Result<(), QuotaError> {
        if !connection.is_in_transaction() {
            return Err(PersistenceError::new("AI_QUOTA_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    async fn replay_decision(
        connection: &mut PgConnection,
        reservation: &QuotaReservation,
        reservation_satang: i64,
    ) -> Result<Option<bool>, QuotaError> {
        let row = sqlx::query(
            "SELECT company_id,usage_id,holding_id,branch_id,connection_id,funding_source,provider,model,feature,reservation_satang,status FROM ai_gateway_requests WHERE id=$1",
        )
        .bind(&reservation.request_id)
        .fetch_optional(&mut *connection)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let matches = row.try_get::<String, _>("company_id")? == reservation.company_id
            && row.try_get::<String, _>("usage_id")? == reservation.usage_id
            && row.try_get::<String, _>("holding_id")? == reservation.holding_id
            && row.try_get::<Option<String>, _>("branch_id")?.as_deref()
                == reservation.branch_id.as_deref()
            && row
                .try_get::<Option<String>, _>("connection_id")?
                .as_deref()
                == reservation.connection_id.as_deref()
            && row.try_get::<String, _>("funding_source")? == reservation.funding_source.as_str()
            && row.try_get::<String, _>("provider")? == reservation.provider
            && row.try_get::<String, _>("model")? == reservation.model
            && row.try_get::<String, _>("feature")? == reservation.feature
            && row.try_get::<i64, _>("reservation_satang")? == reservation_satang;
        if !matches {
            return Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Conflict,
                "AI_QUOTA_REQUEST_CONFLICT",
                "This AI request id already exists with different quota facts.",
            )
            .into());
        }
        if row.try_get::<String, _>("status")? != "reserved" {
            return Err(reservation_unavailable().into());
        }
        Ok(Some(true))
    }
}

impl CompanyQuotaPorts for PgCompanyQuota<'_> {
    type Error = QuotaError;

    async fn reserve(&mut self, reservation: &QuotaReservation) -> Result<bool, Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        let request_key = format!("ai-request-id:{}", reservation.request_id);
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(request_key)
            .execute(&mut *self.connection)
            .await?;
        let key = format!("ai-request-budget:{}", reservation.company_id);
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *self.connection)
            .await?;
        let scope_valid: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM organization_nodes WHERE id=$1 AND kind='company' AND status='active')",
        )
        .bind(&reservation.company_id)
        .fetch_one(&mut *self.connection)
        .await?;
        if !scope_valid {
            return Err(BusinessError::new(
                erpx_platform_shared_server::public::FailureKind::Forbidden,
                "AI_QUOTA_SCOPE",
                "An active Company scope is required for AI quota.",
            )
            .into());
        }
        let reservation_satang = reservation.effective_reservation_satang();
        if let Some(true) =
            Self::replay_decision(&mut *self.connection, reservation, reservation_satang).await?
        {
            return Ok(true);
        }
        let inserted = sqlx::query(
            "INSERT INTO ai_gateway_requests(id,usage_id,holding_id,company_id,branch_id,connection_id,funding_source,provider,model,feature,status,reservation_satang,created_at) \
             SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'reserved',$11,$12 \
             WHERE NOT $16 OR (SELECT count(*) FROM ai_gateway_requests r WHERE r.company_id=$4 AND r.funding_source=$7 AND r.created_at>=$13 AND r.created_at<$14)<$15 \
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(&reservation.request_id)
        .bind(&reservation.usage_id)
        .bind(&reservation.holding_id)
        .bind(&reservation.company_id)
        .bind(reservation.branch_id.as_deref())
        .bind(reservation.connection_id.as_deref())
        .bind(reservation.funding_source.as_str())
        .bind(&reservation.provider)
        .bind(&reservation.model)
        .bind(&reservation.feature)
        .bind(reservation_satang)
        .bind(reservation.now)
        .bind(reservation.window_start)
        .bind(reservation.window_end)
        .bind(reservation.monthly_request_limit)
        .bind(reservation.funding_source.is_erpx_funded())
        .execute(&mut *self.connection)
        .await
        .map_err(|error| PgTransactionError::Persistence(PersistenceError::from(error)))?;
        if inserted.rows_affected() == 1 {
            return Ok(true);
        }
        if let Some(true) =
            Self::replay_decision(&mut *self.connection, reservation, reservation_satang).await?
        {
            return Ok(true);
        }
        Ok(false)
    }

    async fn finish(&mut self, finish: &QuotaFinish) -> Result<bool, Self::Error> {
        Self::require_transaction(&mut *self.connection).await?;
        let request_key = format!("ai-request-id:{}", finish.request_id);
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(request_key)
            .execute(&mut *self.connection)
            .await?;
        let settled = Self::settled(finish)?;
        let changed = sqlx::query(FINISH_SQL)
            .bind(finish.outcome.as_str())
            .bind(settled.0)
            .bind(settled.1)
            .bind(&settled.2)
            .bind(finish.now)
            .bind(&finish.request_id)
            .bind(&finish.company_id)
            .execute(&mut *self.connection)
            .await
            .map_err(|error| PgTransactionError::Persistence(PersistenceError::from(error)))?;
        Ok(changed.rows_affected() == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn finish(outcome: QuotaOutcome) -> QuotaFinish {
        QuotaFinish {
            request_id: "request-1".to_owned(),
            company_id: "company-1".to_owned(),
            outcome,
            input_tokens: 100,
            output_tokens: 50,
            units: BTreeMap::from([("image".to_owned(), 1)]),
            now: 600,
        }
    }

    #[test]
    fn denied_settlement_records_no_consumption() {
        let (input, output, units) =
            PgCompanyQuota::settled(&finish(QuotaOutcome::Failed)).unwrap();
        assert_eq!((input, output), (0, 0));
        assert_eq!(units, "{}");
        let (input, output, units) =
            PgCompanyQuota::settled(&finish(QuotaOutcome::Succeeded)).unwrap();
        assert_eq!((input, output), (100, 50));
        assert_eq!(units, "{\"image\":1}");
    }

    #[test]
    fn finish_updates_only_an_active_reservation() {
        assert!(FINISH_SQL.contains("status='reserved'"));
        assert!(FINISH_SQL.contains("company_id=$7"));
    }

    #[test]
    fn finish_retry_cannot_replay_settled_reservation() {
        assert!(FINISH_SQL.contains("AND status='reserved'"));
        assert!(!FINISH_SQL.contains("status='succeeded'"));
        assert!(!FINISH_SQL.contains("status='failed'"));
    }

    fn assert_invalid(value_finish: &QuotaFinish) {
        let PgTransactionError::Business(error) =
            PgCompanyQuota::settled(value_finish).unwrap_err()
        else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "AI_QUOTA_INPUT_INVALID");
    }

    #[test]
    fn settled_rejects_negative_or_unsafe_consumption() {
        let mut invalid = finish(QuotaOutcome::Succeeded);
        invalid.input_tokens = -1;
        assert_invalid(&invalid);
        let mut invalid = finish(QuotaOutcome::Succeeded);
        invalid.output_tokens = MAX_SAFE_INTEGER + 1;
        assert_invalid(&invalid);
        let mut invalid = finish(QuotaOutcome::Succeeded);
        invalid.units.insert("image".to_owned(), -1);
        assert_invalid(&invalid);
        let mut invalid = finish(QuotaOutcome::Succeeded);
        invalid.units.insert("image".to_owned(), MAX_SAFE_INTEGER + 1);
        assert_invalid(&invalid);

        let mut exact = finish(QuotaOutcome::Succeeded);
        exact.input_tokens = MAX_SAFE_INTEGER;
        exact.output_tokens = MAX_SAFE_INTEGER;
        exact.units.insert("image".to_owned(), MAX_SAFE_INTEGER);
        let (input, output, units) = PgCompanyQuota::settled(&exact).unwrap();
        assert_eq!((input, output), (MAX_SAFE_INTEGER, MAX_SAFE_INTEGER));
        assert_eq!(units, "{\"image\":9007199254740991}");
    }
}
