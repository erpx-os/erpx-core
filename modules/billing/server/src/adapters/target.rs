//! PostgreSQL adapter for the Billing target billing period read, the
//! `rate-target` command and the `approve-target` / `advanceBilling`
//! writes. The caller owns the Control connection and transaction; this
//! adapter never commits or calls a provider (the Stripe customer mint is
//! a composition port, never faked here).
use crate::application::approve_target::{InvoiceInsert, NewPeriod, ScheduledChange};
use crate::application::target::TargetBillingRepository;
use crate::domain::target::{
    ApprovedExtrasRow, ApprovedInvoiceRow, ApprovedRatingRow, AssignmentRow, CostRow,
    CurrentSeatsRow, EvidenceMeterRow, MeasuredSeatIntervalsRow, MeterRow, OperatingCostsRow,
    PaymentConsentRow, PriceRow, RatingSeatIntervalsRow, SnapshotRow, StatementRow,
    TargetBillingPeriodView,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, HoldingId, TimestampMillis, UserId,
};
use sqlx::{Connection, PgConnection, Row};
use std::future::Future;

fn source_invalid() -> BusinessError {
    crate::domain::target::source_invalid()
}

const SNAPSHOT_COLUMNS: &str = "snapshot_id,refreshed_at::text refreshed_at,\
 source_count::bigint source_count,ai_coverage,storage_coverage,\
 unreconciled_originals::bigint unreconciled_originals,seat_coverage,\
 seat_source_count::bigint seat_source_count";

const METER_COLUMNS: &str = "source_key,meter_kind,company_id,branch_id,funding_source,\
 quantity::text quantity,input_tokens::text input_tokens,output_tokens::text output_tokens,\
 request_status,gateway_status,provider,model,units_json,cost_status,\
 verified_cost_satang::text verified_cost_satang,cost_evidence_key,\
 cost_reconciled_at::text cost_reconciled_at,active_from::text active_from,\
 active_until::text active_until";

fn snapshot(row: &sqlx::postgres::PgRow) -> Result<SnapshotRow, PgTransactionError<BusinessError>> {
    Ok(SnapshotRow {
        snapshot_id: row.try_get("snapshot_id")?,
        refreshed_at: row.try_get("refreshed_at").map_err(|_| source_invalid())?,
        source_count: row.try_get("source_count").map_err(|_| source_invalid())?,
        ai_coverage: row.try_get("ai_coverage")?,
        storage_coverage: row.try_get("storage_coverage")?,
        unreconciled_originals: row
            .try_get("unreconciled_originals")
            .map_err(|_| source_invalid())?,
        seat_coverage: row.try_get("seat_coverage")?,
        seat_source_count: row
            .try_get("seat_source_count")
            .map_err(|_| source_invalid())?,
    })
}

fn meter(row: &sqlx::postgres::PgRow) -> Result<MeterRow, PgTransactionError<BusinessError>> {
    Ok(MeterRow {
        source_key: row.try_get("source_key")?,
        meter_kind: row.try_get("meter_kind")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        funding_source: row.try_get("funding_source")?,
        quantity: row.try_get("quantity").map_err(|_| source_invalid())?,
        input_tokens: row.try_get("input_tokens").map_err(|_| source_invalid())?,
        output_tokens: row.try_get("output_tokens").map_err(|_| source_invalid())?,
        request_status: row.try_get("request_status")?,
        provider: row.try_get("provider")?,
        model: row.try_get("model")?,
        gateway_status: row.try_get("gateway_status")?,
        units_json: row.try_get("units_json")?,
        cost_status: row.try_get("cost_status")?,
        verified_cost_satang: row
            .try_get("verified_cost_satang")
            .map_err(|_| source_invalid())?,
        cost_evidence_key: row.try_get("cost_evidence_key")?,
        cost_reconciled_at: row
            .try_get("cost_reconciled_at")
            .map_err(|_| source_invalid())?,
        active_from: row.try_get("active_from").map_err(|_| source_invalid())?,
        active_until: row.try_get("active_until").map_err(|_| source_invalid())?,
    })
}

fn price(row: &sqlx::postgres::PgRow) -> Result<PriceRow, PgTransactionError<BusinessError>> {
    Ok(PriceRow {
        id: row.try_get("id")?,
        effective_month: row.try_get("effective_month")?,
        base_monthly_satang: row
            .try_get("base_monthly_satang")
            .map_err(|_| source_invalid())?,
        included_original_bytes: row
            .try_get("included_original_bytes")
            .map_err(|_| source_invalid())?,
        storage_satang_per_gb_month: row
            .try_get("storage_satang_per_gb_month")
            .map_err(|_| source_invalid())?,
        ai_markup_percent: row
            .try_get("ai_markup_percent")
            .map_err(|_| source_invalid())?,
        seat_terms_status: row.try_get("seat_terms_status")?,
        included_seats: row
            .try_get("included_seats")
            .map_err(|_| source_invalid())?,
        seat_monthly_satang: row
            .try_get("seat_monthly_satang")
            .map_err(|_| source_invalid())?,
        storage_allowance_mode: row.try_get("storage_allowance_mode")?,
        rating_enabled: row.try_get("rating_enabled")?,
    })
}

fn statement(
    row: &sqlx::postgres::PgRow,
) -> Result<StatementRow, PgTransactionError<BusinessError>> {
    Ok(StatementRow {
        provider: row.try_get("provider")?,
        statement_id: row.try_get("statement_id")?,
        original_currency: row.try_get("original_currency")?,
        provider_total_minor: row
            .try_get("provider_total_minor")
            .map_err(|_| source_invalid())?,
        reconciled_total_minor: row
            .try_get("reconciled_total_minor")
            .map_err(|_| source_invalid())?,
        evidence_id: row.try_get("evidence_id")?,
        verified_at: row.try_get("verified_at").map_err(|_| source_invalid())?,
    })
}

pub struct LicenseProof {
    actor_user_id: UserId,
    assignment_id: AssignmentId,
    holding_id: HoldingId,
    entitled: bool,
}

pub struct PgTargetBillingRepository<'c> {
    connection: &'c mut PgConnection,
    license_proof: Option<LicenseProof>,
}

impl<'c> PgTargetBillingRepository<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self {
            connection,
            license_proof: None,
        }
    }

    pub fn license_proof(
        actor_user_id: UserId,
        assignment_id: AssignmentId,
        holding_id: HoldingId,
        entitled: bool,
    ) -> LicenseProof {
        LicenseProof {
            actor_user_id,
            assignment_id,
            holding_id,
            entitled,
        }
    }

    pub fn new_with_license_proof(connection: &'c mut PgConnection, proof: LicenseProof) -> Self {
        Self {
            connection,
            license_proof: Some(proof),
        }
    }

    fn license_allows(
        proof: Option<&LicenseProof>,
        actor: &crate::domain::actor::BillingActor,
        target: &HoldingId,
    ) -> bool {
        let Some(proof) = proof else {
            return false;
        };
        if !proof.entitled
            || proof.actor_user_id != actor.user_id
            || proof.assignment_id != actor.assignment_id
            || proof.holding_id != *target
            || !(actor.holding_id.is_none() || actor.holding_id.as_ref() == Some(target))
        {
            return false;
        }
        if actor.platform {
            actor.role == "platform_admin"
        } else {
            actor.role == "holding_owner" && actor.holding_id.as_ref() == Some(target)
        }
    }
}

const PLATFORM_LICENSE_SQL: &str = "WITH server_now AS \
 (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS now_ms) \
 SELECT EXISTS(SELECT 1 FROM platform_assignments a CROSS JOIN server_now n \
 WHERE a.id=$1 AND a.user_id=$2 AND a.role='platform_admin' AND a.revoked_at IS NULL \
 AND a.valid_from<=n.now_ms AND (a.valid_until IS NULL OR a.valid_until>n.now_ms) \
 AND iam_assignment_active(a.id,n.now_ms) \
 AND iam_principal_active(a.user_id,'platform',n.now_ms) \
 AND EXISTS(SELECT 1 FROM holding_bindings b WHERE b.holding_id=$3 AND b.status='active'))";

const HOLDING_LICENSE_SQL: &str = "WITH server_now AS \
 (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS now_ms) \
 SELECT EXISTS(SELECT 1 FROM holding_bindings b CROSS JOIN server_now n \
 WHERE b.holding_id=$1 AND b.status='active' \
 AND EXISTS(SELECT 1 FROM assignments a \
 WHERE a.id=$2 AND a.user_id=$3 AND a.role='holding_owner' AND a.scope_kind='holding' \
 AND a.revoked_at IS NULL AND a.valid_from<=n.now_ms \
 AND (a.valid_until IS NULL OR a.valid_until>n.now_ms) \
 AND iam_assignment_active(a.id,n.now_ms) \
 AND iam_principal_active(a.user_id,a.company_id,n.now_ms)))";

async fn license_active(
    connection: &mut PgConnection,
    actor: &crate::domain::actor::BillingActor,
    target: &HoldingId,
) -> Result<bool, PgTransactionError<BusinessError>> {
    let entitled = if actor.platform {
        sqlx::query_scalar::<_, bool>(PLATFORM_LICENSE_SQL)
            .bind(actor.assignment_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(target.as_str())
            .fetch_one(connection)
            .await?
    } else {
        sqlx::query_scalar::<_, bool>(HOLDING_LICENSE_SQL)
            .bind(target.as_str())
            .bind(actor.assignment_id.as_str())
            .bind(actor.user_id.as_str())
            .fetch_one(connection)
            .await?
    };
    Ok(entitled)
}

impl TargetBillingRepository for PgTargetBillingRepository<'_> {
    type Error = PgTransactionError<BusinessError>;

    async fn operating_costs(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> Result<Vec<OperatingCostsRow>, Self::Error> {
        let rows = sqlx::query(
            "SELECT o.category,o.amount_satang::text amount_satang,e.source_state \
             FROM billing_target_operating_costs o \
             JOIN billing_evidence e ON e.id=o.evidence_id \
             WHERE o.holding_id=$1 AND o.month=$2",
        )
        .bind(holding.as_str())
        .bind(month)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.into_iter()
            .map(|row| {
                Ok(OperatingCostsRow {
                    category: row.try_get("category")?,
                    amount_satang: row.try_get("amount_satang").map_err(|_| source_invalid())?,
                    source_state: row.try_get("source_state")?,
                })
            })
            .collect()
    }

    fn measured_snapshot(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> impl Future<Output = Result<Option<SnapshotRow>, Self::Error>> + Send {
        let sql = format!(
            "SELECT {SNAPSHOT_COLUMNS} FROM billing_usage_snapshots \
             WHERE holding_id=$1 AND month=$2"
        );
        async move {
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(holding.as_str())
                .bind(month)
                .fetch_optional(&mut *self.connection)
                .await?
                .as_ref()
                .map(snapshot)
                .transpose()
        }
    }

    async fn current_seats(
        &mut self,
        holding: &HoldingId,
        billing_month: &str,
    ) -> Result<Option<CurrentSeatsRow>, Self::Error> {
        let row = sqlx::query(
            "SELECT active_seat_count::bigint active_seat_count,\
             active_seat_observed_at::text active_seat_observed_at \
             FROM billing_usage_snapshots WHERE holding_id=$1 AND month=$2",
        )
        .bind(holding.as_str())
        .bind(billing_month)
        .fetch_optional(&mut *self.connection)
        .await?;
        row.map(|row| {
            Ok(CurrentSeatsRow {
                active_seat_count: row
                    .try_get("active_seat_count")
                    .map_err(|_| source_invalid())?,
                active_seat_observed_at: row
                    .try_get("active_seat_observed_at")
                    .map_err(|_| source_invalid())?,
            })
        })
        .transpose()
    }

    fn measured_meters(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> impl Future<Output = Result<Vec<EvidenceMeterRow>, Self::Error>> + Send {
        let sql = format!(
            "SELECT {METER_COLUMNS},active_at_period_end,snapshot_id,\
             byte_milliseconds::text byte_milliseconds FROM billing_usage_meters \
             WHERE holding_id=$1 AND month=$2 ORDER BY source_key"
        );
        async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(holding.as_str())
                .bind(month)
                .fetch_all(&mut *self.connection)
                .await?;
            rows.iter()
                .map(|row| {
                    Ok(EvidenceMeterRow {
                        meter: meter(row)?,
                        active_at_period_end: row.try_get("active_at_period_end")?,
                        byte_milliseconds: row
                            .try_get("byte_milliseconds")
                            .map_err(|_| source_invalid())?,
                        snapshot_id: row.try_get("snapshot_id")?,
                    })
                })
                .collect()
        }
    }

    async fn measured_seat_intervals(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> Result<Vec<MeasuredSeatIntervalsRow>, Self::Error> {
        let rows = sqlx::query(
            "SELECT intervals_json,snapshot_id FROM billing_seat_usage \
             WHERE holding_id=$1 AND month=$2",
        )
        .bind(holding.as_str())
        .bind(month)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(MeasuredSeatIntervalsRow {
                    intervals_json: row.try_get("intervals_json")?,
                    snapshot_id: row.try_get("snapshot_id")?,
                })
            })
            .collect()
    }

    async fn assignment(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> Result<Option<AssignmentRow>, Self::Error> {
        let row = sqlx::query(
            "SELECT holding_id,effective_month,price_id,mode,\
             service_started_at::text service_started_at \
             FROM billing_target_assignments WHERE holding_id=$1 \
             AND effective_month<=$2 ORDER BY effective_month DESC LIMIT 1",
        )
        .bind(holding.as_str())
        .bind(month)
        .fetch_optional(&mut *self.connection)
        .await?;
        row.map(|row| {
            Ok(AssignmentRow {
                holding_id: row.try_get("holding_id")?,
                effective_month: row.try_get("effective_month")?,
                price_id: row.try_get("price_id")?,
                mode: row.try_get("mode")?,
                service_started_at: row
                    .try_get("service_started_at")
                    .map_err(|_| source_invalid())?,
            })
        })
        .transpose()
    }

    async fn assigned_price(
        &mut self,
        price_id: &str,
        month: &str,
    ) -> Result<Option<PriceRow>, Self::Error> {
        let row = sqlx::query(
            "SELECT id,effective_month,base_monthly_satang::text base_monthly_satang,\
             included_original_bytes::text included_original_bytes,\
             storage_satang_per_gb_month::text storage_satang_per_gb_month,\
             ai_markup_percent::bigint ai_markup_percent,seat_terms_status,\
             included_seats::bigint included_seats,\
             seat_monthly_satang::text seat_monthly_satang,\
             storage_allowance_mode,rating_enabled FROM billing_target_prices \
             WHERE id=$1 AND effective_month<=$2",
        )
        .bind(price_id)
        .bind(month)
        .fetch_optional(&mut *self.connection)
        .await?;
        row.as_ref().map(price).transpose()
    }

    async fn approved_rating(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> Result<Option<ApprovedRatingRow>, Self::Error> {
        let row = sqlx::query(
            "SELECT state,missing_json,lines_json,total_satang::text total_satang,\
             meter_snapshot_id,invoice_id FROM billing_target_rated_periods \
             WHERE holding_id=$1 AND month=$2 AND state='approved'",
        )
        .bind(holding.as_str())
        .bind(month)
        .fetch_optional(&mut *self.connection)
        .await?;
        row.map(|row| {
            Ok(ApprovedRatingRow {
                state: row.try_get("state")?,
                missing_json: row.try_get("missing_json")?,
                lines_json: row.try_get("lines_json")?,
                total_satang: row.try_get("total_satang").map_err(|_| source_invalid())?,
                meter_snapshot_id: row.try_get("meter_snapshot_id")?,
                invoice_id: row.try_get("invoice_id")?,
            })
        })
        .transpose()
    }

    async fn approved_invoice(
        &mut self,
        invoice_id: &str,
    ) -> Result<Option<ApprovedInvoiceRow>, Self::Error> {
        let row = sqlx::query(
            "SELECT id,total_satang::text total_satang,status,stripe_id \
             FROM billing_invoices WHERE id=$1",
        )
        .bind(invoice_id)
        .fetch_optional(&mut *self.connection)
        .await?;
        row.map(|row| {
            Ok(ApprovedInvoiceRow {
                id: row.try_get("id")?,
                total_satang: row.try_get("total_satang").map_err(|_| source_invalid())?,
                status: row.try_get("status")?,
                stripe_id: row.try_get("stripe_id")?,
            })
        })
        .transpose()
    }

    async fn approved_statements(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> Result<Vec<StatementRow>, Self::Error> {
        let rows = sqlx::query(
            "SELECT provider,statement_id,original_currency,\
             provider_total_minor::text provider_total_minor,\
             reconciled_total_minor::text reconciled_total_minor,evidence_id,\
             verified_at::text verified_at FROM billing_target_statements \
             WHERE holding_id=$1 AND month=$2",
        )
        .bind(holding.as_str())
        .bind(month)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.iter().map(statement).collect()
    }

    async fn rollout_eligibility(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> Result<bool, Self::Error> {
        let row = sqlx::query(
            "SELECT 1 FROM billing_target_sandbox_holdings WHERE holding_id=$1 \
             UNION ALL SELECT 1 FROM billing_target_rollout_approvals \
             WHERE holding_id=$1 AND effective_month<=$2 LIMIT 1",
        )
        .bind(holding.as_str())
        .bind(month)
        .fetch_optional(&mut *self.connection)
        .await?;
        Ok(row.is_some())
    }

    async fn legacy_enrollment_overlap(
        &mut self,
        holding: &HoldingId,
        start: i64,
        end: i64,
    ) -> Result<bool, Self::Error> {
        let row = sqlx::query(
            "SELECT 1 FROM billing_enrollments WHERE holding_id=$1 \
             AND plan_id<>'platform_usage' AND started_at<$3 \
             AND COALESCE(ended_at,effective_at,9223372036854775807)>$2 LIMIT 1",
        )
        .bind(holding.as_str())
        .bind(start)
        .bind(end)
        .fetch_optional(&mut *self.connection)
        .await?;
        Ok(row.is_some())
    }

    async fn month_invoices(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> Result<bool, Self::Error> {
        let row = sqlx::query(
            "SELECT 1 FROM billing_invoices i JOIN billing_periods p ON p.id=i.period_id \
             WHERE i.holding_id=$1 AND p.month=$2 AND i.status<>'void' LIMIT 1",
        )
        .bind(holding.as_str())
        .bind(month)
        .fetch_optional(&mut *self.connection)
        .await?;
        Ok(row.is_some())
    }

    async fn payment_consent(
        &mut self,
        holding: &HoldingId,
    ) -> Result<Option<PaymentConsentRow>, Self::Error> {
        let row = sqlx::query(
            "SELECT payment_mode,consent_at::text consent_at,card_json \
             FROM billing_accounts WHERE holding_id=$1",
        )
        .bind(holding.as_str())
        .fetch_optional(&mut *self.connection)
        .await?;
        row.map(|row| {
            Ok(PaymentConsentRow {
                payment_mode: row.try_get("payment_mode")?,
                consent_at: row.try_get("consent_at").map_err(|_| source_invalid())?,
                card_json: row.try_get("card_json")?,
            })
        })
        .transpose()
    }

    fn rating_snapshot(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> impl Future<Output = Result<Option<SnapshotRow>, Self::Error>> + Send {
        let sql = format!(
            "SELECT {SNAPSHOT_COLUMNS} FROM billing_usage_snapshots \
             WHERE holding_id=$1 AND month=$2"
        );
        async move {
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(holding.as_str())
                .bind(month)
                .fetch_optional(&mut *self.connection)
                .await?
                .as_ref()
                .map(snapshot)
                .transpose()
        }
    }

    fn rating_meters(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> impl Future<Output = Result<Vec<MeterRow>, Self::Error>> + Send {
        let sql = format!(
            "SELECT {METER_COLUMNS} FROM billing_usage_meters \
             WHERE holding_id=$1 AND month=$2 ORDER BY source_key"
        );
        async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(holding.as_str())
                .bind(month)
                .fetch_all(&mut *self.connection)
                .await?;
            rows.iter().map(meter).collect()
        }
    }

    async fn provider_costs(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> Result<Vec<CostRow>, Self::Error> {
        let rows = sqlx::query(
            "SELECT source_key,provider,statement_id,original_currency,\
             original_minor::text original_minor,\
             provider_cost_satang::text provider_cost_satang,evidence_id \
             FROM billing_target_provider_costs WHERE holding_id=$1 AND month=$2",
        )
        .bind(holding.as_str())
        .bind(month)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(CostRow {
                    source_key: row.try_get("source_key")?,
                    provider: row.try_get("provider")?,
                    statement_id: row.try_get("statement_id")?,
                    original_currency: row.try_get("original_currency")?,
                    original_minor: row
                        .try_get("original_minor")
                        .map_err(|_| source_invalid())?,
                    provider_cost_satang: row
                        .try_get("provider_cost_satang")
                        .map_err(|_| source_invalid())?,
                    evidence_id: row.try_get("evidence_id")?,
                })
            })
            .collect()
    }

    async fn provider_statements(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> Result<Vec<StatementRow>, Self::Error> {
        let rows = sqlx::query(
            "SELECT provider,statement_id,original_currency,\
             provider_total_minor::text provider_total_minor,\
             reconciled_total_minor::text reconciled_total_minor,evidence_id,\
             verified_at::text verified_at FROM billing_target_statements \
             WHERE holding_id=$1 AND month=$2",
        )
        .bind(holding.as_str())
        .bind(month)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.iter().map(statement).collect()
    }

    async fn approved_extras(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> Result<Vec<ApprovedExtrasRow>, Self::Error> {
        let rows = sqlx::query(
            "SELECT id,kind,description,amount_satang::text amount_satang,evidence_id \
             FROM billing_target_extras WHERE holding_id=$1 AND month=$2 \
             ORDER BY approved_at,id",
        )
        .bind(holding.as_str())
        .bind(month)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(ApprovedExtrasRow {
                    id: row.try_get("id")?,
                    kind: row.try_get("kind")?,
                    description: row.try_get("description")?,
                    amount_satang: row.try_get("amount_satang").map_err(|_| source_invalid())?,
                    evidence_id: row.try_get("evidence_id")?,
                })
            })
            .collect()
    }

    async fn rating_seat_intervals(
        &mut self,
        holding: &HoldingId,
        month: &str,
    ) -> Result<Vec<RatingSeatIntervalsRow>, Self::Error> {
        let rows = sqlx::query(
            "SELECT user_key,intervals_json,snapshot_id FROM billing_seat_usage \
             WHERE holding_id=$1 AND month=$2 ORDER BY user_key",
        )
        .bind(holding.as_str())
        .bind(month)
        .fetch_all(&mut *self.connection)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(RatingSeatIntervalsRow {
                    user_key: row.try_get("user_key")?,
                    intervals_json: row.try_get("intervals_json")?,
                    snapshot_id: row.try_get("snapshot_id")?,
                })
            })
            .collect()
    }
}

pub async fn read_target_billing_period(
    connection: &mut PgConnection,
    holding: &HoldingId,
    month: &str,
    now: TimestampMillis,
) -> Result<TargetBillingPeriodView, PgTransactionError<BusinessError>> {
    crate::application::target::read_target_billing_period(
        &mut PgTargetBillingRepository::new(connection),
        holding,
        month,
        now,
    )
    .await
}

async fn serializable(
    connection: &mut PgConnection,
) -> Result<(), PgTransactionError<BusinessError>> {
    if !connection.is_in_transaction() {
        return Err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "BILLING_COMMAND_TRANSACTION_REQUIRED",
            )
            .into(),
        );
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "BILLING_COMMAND_SERIALIZABLE_REQUIRED",
            )
            .into(),
        );
    }
    Ok(())
}

impl crate::application::target_rate_command::RateTargetRepository
    for PgTargetBillingRepository<'_>
{
    fn license_entitled<'a>(
        &'a mut self,
        actor: &'a crate::domain::actor::BillingActor,
        target: &'a HoldingId,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            if !Self::license_allows(self.license_proof.as_ref(), actor, target) {
                return Ok(false);
            }
            license_active(&mut *self.connection, actor, target).await
        })
    }

    fn record_rating_run<'a>(
        &'a mut self,
        draft: &'a crate::application::target_rate_command::RateTargetDraft,
        actor: &'a crate::domain::actor::BillingActor,
        reason: &'a str,
        now: TimestampMillis,
    ) -> crate::application::BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query(
                "INSERT INTO billing_target_rating_runs\
                 (id,holding_id,month,price_id,meter_snapshot_id,state,missing_json,\
                  lines_json,total_satang,actor,reason,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
            )
            .bind(&draft.id)
            .bind(&draft.holding_id)
            .bind(&draft.month)
            .bind(&draft.price_id)
            .bind(&draft.snapshot_id)
            .bind(&draft.state)
            .bind(&draft.missing_json)
            .bind(&draft.lines_json)
            .bind(draft.total_satang)
            .bind(actor.user_id.as_str())
            .bind(reason)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn retain_rated_period<'a>(
        &'a mut self,
        draft: &'a crate::application::target_rate_command::RateTargetDraft,
        now: TimestampMillis,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(
                "INSERT INTO billing_target_rated_periods\
                 (holding_id,month,price_id,assignment_month,mode,meter_snapshot_id,\
                  service_start,service_end,state,missing_json,lines_json,total_satang,rated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) \
                 ON CONFLICT(holding_id,month) DO UPDATE SET \
                  price_id=excluded.price_id,assignment_month=excluded.assignment_month,\
                  mode=excluded.mode,meter_snapshot_id=excluded.meter_snapshot_id,\
                  service_start=excluded.service_start,service_end=excluded.service_end,\
                  state=excluded.state,missing_json=excluded.missing_json,\
                  lines_json=excluded.lines_json,total_satang=excluded.total_satang,\
                  rated_at=excluded.rated_at \
                 WHERE billing_target_rated_periods.state<>'approved' RETURNING holding_id",
            )
            .bind(&draft.holding_id)
            .bind(&draft.month)
            .bind(&draft.price_id)
            .bind(&draft.assignment_month)
            .bind(&draft.mode)
            .bind(&draft.snapshot_id)
            .bind(draft.service_start)
            .bind(draft.service_end)
            .bind(&draft.state)
            .bind(&draft.missing_json)
            .bind(&draft.lines_json)
            .bind(draft.total_satang)
            .bind(now.get())
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.is_some())
        })
    }

    fn digest<'a>(
        &'a mut self,
        value: &'a str,
    ) -> crate::application::BillingFuture<'a, String, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(
                sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
                    .bind(value)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn lock_holding<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> crate::application::BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("billing:{}", holding.as_str()))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn lock_command<'a>(
        &'a mut self,
        key: &'a str,
    ) -> crate::application::BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("billing-command:{key}"))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> crate::application::BillingFuture<
        'a,
        Option<crate::application::cost::ReceiptSnapshot>,
        Self::Error,
    > {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query("SELECT digest,result_json FROM billing_receipts WHERE id=$1")
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                Ok::<_, PgTransactionError<BusinessError>>(
                    crate::application::cost::ReceiptSnapshot {
                        digest: row.try_get("digest")?,
                        result_json: row.try_get("result_json")?,
                    },
                )
            })
            .transpose()
        })
    }

    fn holding_exists<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM holding_bindings WHERE holding_id=$1)",
            )
            .bind(holding.as_str())
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn account_for_update<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> crate::application::BillingFuture<
        'a,
        Option<crate::application::cost::AccountSnapshot>,
        Self::Error,
    > {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row =
                sqlx::query("SELECT version FROM billing_accounts WHERE holding_id=$1 FOR UPDATE")
                    .bind(holding.as_str())
                    .fetch_optional(&mut *self.connection)
                    .await?;
            row.map(|row| {
                Ok::<_, PgTransactionError<BusinessError>>(
                    crate::application::cost::AccountSnapshot {
                        version: i64::from(row.try_get::<i32, _>("version")?),
                    },
                )
            })
            .transpose()
        })
    }

    fn increment_account_version<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        expected_version: i64,
    ) -> crate::application::BillingFuture<'a, Option<i64>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(
                "UPDATE billing_accounts SET version=version+1 \
                 WHERE holding_id=$1 AND version=$2 RETURNING version",
            )
            .bind(holding.as_str())
            .bind(expected_version)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.map(|row| i64::from(row.get::<i32, _>("version"))))
        })
    }

    fn insert_audit<'a>(
        &'a mut self,
        entry: &'a crate::application::cost::AuditEntry<'a>,
        now: TimestampMillis,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(format!("billing-audit-{}", entry.key))
            .bind(entry.target.as_str())
            .bind(entry.actor.user_id.as_str())
            .bind(entry.action)
            .bind(entry.reason)
            .bind(entry.details_json)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn insert_receipt<'a>(
        &'a mut self,
        key: &'a str,
        digest: &'a str,
        result_json: &'a str,
        now: TimestampMillis,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_receipts(id,digest,result_json,created_at) \
                 VALUES($1,$2,$3,$4) ON CONFLICT(id) DO NOTHING",
            )
            .bind(key)
            .bind(digest)
            .bind(result_json)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn serialized_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> crate::application::BillingFuture<
        'a,
        Option<crate::application::cost::ReceiptSnapshot>,
        Self::Error,
    > {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query("SELECT digest,result_json FROM billing_receipts WHERE id=$1")
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                Ok::<_, PgTransactionError<BusinessError>>(
                    crate::application::cost::ReceiptSnapshot {
                        digest: row.try_get("digest")?,
                        result_json: row.try_get("result_json")?,
                    },
                )
            })
            .transpose()
        })
    }
}

pub async fn execute_rate_target(
    connection: &mut PgConnection,
    actor: &crate::domain::actor::BillingActor,
    target: &HoldingId,
    command: &crate::domain::target_rate_command::RateTarget,
    now: TimestampMillis,
) -> Result<crate::domain::command::CommandReceipt, PgTransactionError<BusinessError>> {
    crate::application::target_rate_command::execute_rate_target(
        actor,
        target,
        command,
        &mut PgTargetBillingRepository::new(connection),
        now,
    )
    .await
}

type ApproveError = PgTransactionError<BusinessError>;

impl crate::application::approve_target::ApproveTargetRepository for PgTargetBillingRepository<'_> {
    fn license_entitled<'a>(
        &'a mut self,
        actor: &'a crate::domain::actor::BillingActor,
        target: &'a HoldingId,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            if !Self::license_allows(self.license_proof.as_ref(), actor, target) {
                return Ok(false);
            }
            license_active(&mut *self.connection, actor, target).await
        })
    }

    fn digest<'a>(
        &'a mut self,
        value: &'a str,
    ) -> crate::application::BillingFuture<'a, String, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(
                sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
                    .bind(value)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn lock_holding<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> crate::application::BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("billing:{}", holding.as_str()))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn lock_command<'a>(
        &'a mut self,
        key: &'a str,
    ) -> crate::application::BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("billing-command:{key}"))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> crate::application::BillingFuture<
        'a,
        Option<crate::application::cost::ReceiptSnapshot>,
        Self::Error,
    > {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query("SELECT digest,result_json FROM billing_receipts WHERE id=$1")
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                Ok::<_, ApproveError>(crate::application::cost::ReceiptSnapshot {
                    digest: row.try_get("digest")?,
                    result_json: row.try_get("result_json")?,
                })
            })
            .transpose()
        })
    }

    fn holding_exists<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM holding_bindings WHERE holding_id=$1)",
            )
            .bind(holding.as_str())
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn account_for_update<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> crate::application::BillingFuture<
        'a,
        Option<crate::application::approve_target::ApproveAccountSnapshot>,
        Self::Error,
    > {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(
                "SELECT version,payment_mode,consent_at,card_json,customer_id \
                 FROM billing_accounts WHERE holding_id=$1 FOR UPDATE",
            )
            .bind(holding.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, ApproveError>(crate::application::approve_target::ApproveAccountSnapshot {
                    version: i64::from(row.try_get::<i32, _>("version")?),
                    payment_mode: row.try_get("payment_mode")?,
                    consent_at: row.try_get("consent_at")?,
                    card_json: row.try_get("card_json")?,
                    customer_id: row.try_get("customer_id")?,
                })
            })
            .transpose()
        })
    }

    fn record_rating_run<'a>(
        &'a mut self,
        draft: &'a crate::application::target_rate_command::RateTargetDraft,
        actor: &'a crate::domain::actor::BillingActor,
        reason: &'a str,
        now: TimestampMillis,
    ) -> crate::application::BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query(
                "INSERT INTO billing_target_rating_runs\
                 (id,holding_id,month,price_id,meter_snapshot_id,state,missing_json,\
                  lines_json,total_satang,actor,reason,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)",
            )
            .bind(&draft.id)
            .bind(&draft.holding_id)
            .bind(&draft.month)
            .bind(&draft.price_id)
            .bind(&draft.snapshot_id)
            .bind(&draft.state)
            .bind(&draft.missing_json)
            .bind(&draft.lines_json)
            .bind(draft.total_satang)
            .bind(actor.user_id.as_str())
            .bind(reason)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn retain_rated_period<'a>(
        &'a mut self,
        draft: &'a crate::application::target_rate_command::RateTargetDraft,
        now: TimestampMillis,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(
                "INSERT INTO billing_target_rated_periods\
                 (holding_id,month,price_id,assignment_month,mode,meter_snapshot_id,\
                  service_start,service_end,state,missing_json,lines_json,total_satang,rated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) \
                 ON CONFLICT(holding_id,month) DO UPDATE SET \
                  price_id=excluded.price_id,assignment_month=excluded.assignment_month,\
                  mode=excluded.mode,meter_snapshot_id=excluded.meter_snapshot_id,\
                  service_start=excluded.service_start,service_end=excluded.service_end,\
                  state=excluded.state,missing_json=excluded.missing_json,\
                  lines_json=excluded.lines_json,total_satang=excluded.total_satang,\
                  rated_at=excluded.rated_at \
                 WHERE billing_target_rated_periods.state<>'approved' RETURNING holding_id",
            )
            .bind(&draft.holding_id)
            .bind(&draft.month)
            .bind(&draft.price_id)
            .bind(&draft.assignment_month)
            .bind(&draft.mode)
            .bind(&draft.snapshot_id)
            .bind(draft.service_start)
            .bind(draft.service_end)
            .bind(&draft.state)
            .bind(&draft.missing_json)
            .bind(&draft.lines_json)
            .bind(draft.total_satang)
            .bind(now.get())
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.is_some())
        })
    }

    fn active_enrollment_for_advance<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> crate::application::BillingFuture<
        'a,
        Option<crate::domain::approve_target::AdvanceEnrollment>,
        Self::Error,
    > {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(
                "SELECT id,plan_id,started_at,pending_plan,pending_end,effective_at \
                 FROM billing_enrollments WHERE holding_id=$1 AND ended_at IS NULL \
                 FOR UPDATE",
            )
            .bind(holding.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, ApproveError>(crate::domain::approve_target::AdvanceEnrollment {
                    id: row.try_get("id")?,
                    plan_id: row.try_get("plan_id")?,
                    started_at: row.try_get("started_at")?,
                    pending_plan: row.try_get("pending_plan")?,
                    pending_end: row.try_get("pending_end")?,
                    effective_at: row.try_get("effective_at")?,
                })
            })
            .transpose()
        })
    }

    fn latest_enrollment_period_end<'a>(
        &'a mut self,
        enrollment_id: &'a str,
    ) -> crate::application::BillingFuture<'a, Option<i64>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query_scalar(
                "SELECT end_at FROM billing_periods WHERE enrollment_id=$1 \
                 ORDER BY month DESC LIMIT 1",
            )
            .bind(enrollment_id)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(Into::into)
        })
    }

    fn record_scheduled_change<'a>(
        &'a mut self,
        change: ScheduledChange<'a>,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        let ScheduledChange {
            id,
            holding,
            actor,
            kind,
            reason,
            details_json,
            now,
        } = change;
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(id)
            .bind(holding.as_str())
            .bind(actor)
            .bind(kind)
            .bind(reason)
            .bind(details_json)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn end_enrollment<'a>(
        &'a mut self,
        enrollment_id: &'a str,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "UPDATE billing_enrollments SET ended_at=effective_at,pending_end=FALSE,effective_at=NULL WHERE id=$1",
            )
            .bind(enrollment_id)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn activate_pending_plan<'a>(
        &'a mut self,
        enrollment_id: &'a str,
        plan_id: &'a str,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "UPDATE billing_enrollments SET plan_id=$2,pending_plan=NULL,effective_at=NULL WHERE id=$1",
            )
            .bind(enrollment_id)
            .bind(plan_id)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn effective_plan<'a>(
        &'a mut self,
        plan_id: &'a str,
        month: &'a str,
    ) -> crate::application::BillingFuture<
        'a,
        Option<crate::domain::approve_target::AdvancePlan>,
        Self::Error,
    > {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(
                "SELECT id,revision,support_satang FROM billing_plans \
                 WHERE id=$1 AND effective_month<=$2 ORDER BY revision DESC LIMIT 1",
            )
            .bind(plan_id)
            .bind(month)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, ApproveError>(crate::domain::approve_target::AdvancePlan {
                    id: row.try_get("id")?,
                    revision: i64::from(row.try_get::<i32, _>("revision")?),
                    support_satang: row.try_get("support_satang")?,
                })
            })
            .transpose()
        })
    }

    fn create_billing_period<'a>(
        &'a mut self,
        period: NewPeriod<'a>,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        let NewPeriod {
            id,
            holding,
            enrollment_id,
            month,
            start,
            end,
            plan_id,
            plan_revision,
            support_satang,
        } = period;
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_periods(id,holding_id,enrollment_id,month,start_at,end_at,plan_id,plan_revision,support_satang) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT DO NOTHING",
            )
            .bind(id)
            .bind(holding.as_str())
            .bind(enrollment_id)
            .bind(month)
            .bind(start)
            .bind(end)
            .bind(plan_id)
            .bind(i32::try_from(plan_revision).map_err(|_| source_invalid())?)
            .bind(support_satang)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn close_elapsed_periods<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        now: TimestampMillis,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "UPDATE billing_periods SET closed_at=$2 WHERE holding_id=$1 AND end_at<=$2 AND closed_at IS NULL",
            )
            .bind(holding.as_str())
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed >= 1)
        })
    }

    fn lock_target_snapshot<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
    ) -> crate::application::BillingFuture<'a, (), Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query(
                "SELECT snapshot_id FROM (SELECT \"holding_id\",\"month\",\"snapshot_id\",\"refreshed_at\",\"source_count\",\"ai_coverage\",\"storage_coverage\",\"unreconciled_originals\",\"seat_coverage\",\"seat_source_count\",\"active_seat_count\",\"active_seat_observed_at\" FROM billing_usage_snapshots) billing_usage_snapshots WHERE holding_id=$1 AND month=$2 FOR UPDATE",
            )
            .bind(holding.as_str())
            .bind(month)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn active_target_enrollment<'a>(
        &'a mut self,
        holding: &'a HoldingId,
    ) -> crate::application::BillingFuture<'a, Option<String>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            sqlx::query_scalar(
                "SELECT id FROM billing_enrollments WHERE holding_id=$1 AND plan_id='platform_usage' AND ended_at IS NULL",
            )
            .bind(holding.as_str())
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(Into::into)
        })
    }

    fn enroll_target<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
        started_at: i64,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_enrollments(id,holding_id,plan_id,started_at) VALUES($1,$2,'platform_usage',$3)",
            )
            .bind(id)
            .bind(holding.as_str())
            .bind(started_at)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn target_period<'a>(
        &'a mut self,
        enrollment_id: &'a str,
        month: &'a str,
    ) -> crate::application::BillingFuture<
        'a,
        Option<crate::application::approve_target::TargetPeriodRow>,
        Self::Error,
    > {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(
                "SELECT id,closed_at FROM billing_periods WHERE enrollment_id=$1 AND month=$2",
            )
            .bind(enrollment_id)
            .bind(month)
            .fetch_optional(&mut *self.connection)
            .await?;
            row.map(|row| {
                Ok::<_, ApproveError>(crate::application::approve_target::TargetPeriodRow {
                    id: row.try_get("id")?,
                    closed_at: row.try_get("closed_at")?,
                })
            })
            .transpose()
        })
    }

    fn retain_customer<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        customer_id: &'a str,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed =
                sqlx::query("UPDATE billing_accounts SET customer_id=$2 WHERE holding_id=$1")
                    .bind(holding.as_str())
                    .bind(customer_id)
                    .execute(&mut *self.connection)
                    .await?
                    .rows_affected();
            Ok(changed == 1)
        })
    }

    fn insert_target_invoice<'a>(
        &'a mut self,
        invoice: InvoiceInsert<'a>,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        let InvoiceInsert {
            id,
            holding,
            period_id,
            total_satang,
            lines_json,
            payment_mode,
            now,
            actor,
        } = invoice;
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_invoices \
                 (id,holding_id,period_id,kind,total_satang,lines_json,payment_mode,created_at, \
                  approved_by,original_invoice_id,updated_at,rating_model) \
                 VALUES($1,$2,$3,'main',$4,$5,$6,$7,$8,NULL,$7,'target')",
            )
            .bind(id)
            .bind(holding.as_str())
            .bind(period_id)
            .bind(total_satang)
            .bind(lines_json)
            .bind(payment_mode)
            .bind(now.get())
            .bind(actor)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn approve_target_rating<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        month: &'a str,
        actor: &'a str,
        now: TimestampMillis,
        reason: &'a str,
        invoice_id: &'a str,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "UPDATE billing_target_rated_periods SET state='approved', approved_by=$3, \
                 approved_at=$4,approval_reason=$5,invoice_id=$6 \
                 WHERE holding_id=$1 AND month=$2 AND state='ready'",
            )
            .bind(holding.as_str())
            .bind(month)
            .bind(actor)
            .bind(now.get())
            .bind(reason)
            .bind(invoice_id)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn queue_target_issue<'a>(
        &'a mut self,
        id: &'a str,
        holding: &'a HoldingId,
        invoice_id: &'a str,
        now: TimestampMillis,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_jobs(id,holding_id,invoice_id,kind,next_at,created_at) VALUES($1,$2,$3,'issue',$4,$4)",
            )
            .bind(id)
            .bind(holding.as_str())
            .bind(invoice_id)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn increment_account_version<'a>(
        &'a mut self,
        holding: &'a HoldingId,
        expected_version: i64,
    ) -> crate::application::BillingFuture<'a, Option<i64>, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query(
                "UPDATE billing_accounts SET version=version+1 \
                 WHERE holding_id=$1 AND version=$2 RETURNING version",
            )
            .bind(holding.as_str())
            .bind(expected_version)
            .fetch_optional(&mut *self.connection)
            .await?;
            Ok(row.map(|row| i64::from(row.get::<i32, _>("version"))))
        })
    }

    fn insert_audit<'a>(
        &'a mut self,
        entry: &'a crate::application::cost::AuditEntry<'a>,
        now: TimestampMillis,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(format!("billing-audit-{}", entry.key))
            .bind(entry.target.as_str())
            .bind(entry.actor.user_id.as_str())
            .bind(entry.action)
            .bind(entry.reason)
            .bind(entry.details_json)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn insert_receipt<'a>(
        &'a mut self,
        key: &'a str,
        digest: &'a str,
        result_json: &'a str,
        now: TimestampMillis,
    ) -> crate::application::BillingFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let changed = sqlx::query(
                "INSERT INTO billing_receipts(id,digest,result_json,created_at) \
                 VALUES($1,$2,$3,$4) ON CONFLICT(id) DO NOTHING",
            )
            .bind(key)
            .bind(digest)
            .bind(result_json)
            .bind(now.get())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            Ok(changed == 1)
        })
    }

    fn serialized_receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> crate::application::BillingFuture<
        'a,
        Option<crate::application::cost::ReceiptSnapshot>,
        Self::Error,
    > {
        Box::pin(async move {
            serializable(&mut *self.connection).await?;
            let row = sqlx::query("SELECT digest,result_json FROM billing_receipts WHERE id=$1")
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await?;
            row.map(|row| {
                Ok::<_, ApproveError>(crate::application::cost::ReceiptSnapshot {
                    digest: row.try_get("digest")?,
                    result_json: row.try_get("result_json")?,
                })
            })
            .transpose()
        })
    }
}

/// Approve a target period on the caller's serializable Control
/// transaction with the fail-closed Stripe customer port: an approval
/// for an account without a Stripe customer is rejected, never minted
/// or faked. Composition that can mint must call
/// [`execute_approve_target_with_customer_port`] with its real port.
pub async fn execute_approve_target(
    connection: &mut PgConnection,
    actor: &crate::domain::actor::BillingActor,
    target: &HoldingId,
    command: &crate::domain::approve_target::ApproveTarget,
    now: TimestampMillis,
) -> Result<crate::domain::command::CommandReceipt, PgTransactionError<BusinessError>> {
    let mut port = crate::application::approve_target::UnavailableStripeCustomer;
    crate::application::approve_target::execute_approve_target(
        actor,
        target,
        command,
        &mut PgTargetBillingRepository::new(connection),
        &mut port,
        now,
    )
    .await
}

/// Approve a target period with a composition-provided Stripe customer
/// port. The port error is carried through the transaction error type.
pub async fn execute_approve_target_with_customer_port<C>(
    connection: &mut PgConnection,
    actor: &crate::domain::actor::BillingActor,
    target: &HoldingId,
    command: &crate::domain::approve_target::ApproveTarget,
    customer_port: &mut C,
    now: TimestampMillis,
) -> Result<crate::domain::command::CommandReceipt, PgTransactionError<BusinessError>>
where
    C: crate::application::approve_target::StripeCustomerPort<Error = BusinessError>,
{
    crate::application::approve_target::execute_approve_target(
        actor,
        target,
        command,
        &mut PgTargetBillingRepository::new(connection),
        customer_port,
        now,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(
        holding_id: Option<&str>,
        platform: bool,
        role: &str,
    ) -> crate::domain::actor::BillingActor {
        crate::domain::actor::BillingActor {
            user_id: UserId::new("u001").unwrap(),
            assignment_id: AssignmentId::new("a001").unwrap(),
            holding_id: holding_id.map(|holding| HoldingId::new(holding).unwrap()),
            platform,
            role: role.to_owned(),
            expires_at: None,
        }
    }

    fn proof(user_id: &str, assignment_id: &str, holding_id: &str, entitled: bool) -> LicenseProof {
        PgTargetBillingRepository::license_proof(
            UserId::new(user_id).unwrap(),
            AssignmentId::new(assignment_id).unwrap(),
            HoldingId::new(holding_id).unwrap(),
            entitled,
        )
    }

    #[test]
    fn matching_proof_allows_platform_actor_without_holding() {
        let target = HoldingId::new("h001").unwrap();
        let actor = actor(None, true, "platform_admin");
        let proof = proof("u001", "a001", "h001", true);
        assert!(PgTargetBillingRepository::license_allows(
            Some(&proof),
            &actor,
            &target
        ));
    }

    #[test]
    fn matching_proof_allows_holding_owner_bound_to_target() {
        let target = HoldingId::new("h001").unwrap();
        let actor = actor(Some("h001"), false, "holding_owner");
        let proof = proof("u001", "a001", "h001", true);
        assert!(PgTargetBillingRepository::license_allows(
            Some(&proof),
            &actor,
            &target
        ));
    }

    #[test]
    fn missing_or_unentitled_proof_denies_platform_actor() {
        let target = HoldingId::new("h001").unwrap();
        let actor = actor(None, true, "platform_admin");
        assert!(!PgTargetBillingRepository::license_allows(
            None, &actor, &target
        ));
        let proof = proof("u001", "a001", "h001", false);
        assert!(!PgTargetBillingRepository::license_allows(
            Some(&proof),
            &actor,
            &target
        ));
    }

    #[test]
    fn mismatched_proof_binding_denies() {
        let target = HoldingId::new("h001").unwrap();
        let platform_actor = actor(None, true, "platform_admin");
        for proof in [
            proof("u002", "a001", "h001", true),
            proof("u001", "a002", "h001", true),
            proof("u001", "a001", "h002", true),
        ] {
            assert!(!PgTargetBillingRepository::license_allows(
                Some(&proof),
                &platform_actor,
                &target
            ));
        }
        let owner_actor = actor(Some("h002"), false, "holding_owner");
        let proof = proof("u001", "a001", "h001", true);
        assert!(!PgTargetBillingRepository::license_allows(
            Some(&proof),
            &owner_actor,
            &target
        ));
    }

    #[test]
    fn forged_entitled_claim_denies_unlicensed_actor_shapes() {
        let target = HoldingId::new("h001").unwrap();
        let proof = proof("u001", "a001", "h001", true);
        for actor in [
            actor(None, true, "platform_auditor"),
            actor(Some("h001"), true, "holding_owner"),
            actor(Some("h001"), false, "platform_admin"),
            actor(Some("h001"), false, "viewer"),
            actor(Some("h002"), true, "platform_admin"),
        ] {
            assert!(!PgTargetBillingRepository::license_allows(
                Some(&proof),
                &actor,
                &target
            ));
        }
    }

    #[test]
    fn license_sql_rechecks_server_active_facts() {
        assert!(PLATFORM_LICENSE_SQL.contains("FROM platform_assignments"));
        assert!(PLATFORM_LICENSE_SQL.contains("revoked_at IS NULL"));
        assert!(PLATFORM_LICENSE_SQL.contains("iam_assignment_active"));
        assert!(PLATFORM_LICENSE_SQL.contains("iam_principal_active"));
        assert!(PLATFORM_LICENSE_SQL.contains("clock_timestamp"));
        assert!(PLATFORM_LICENSE_SQL.contains("FROM holding_bindings b"));
        assert!(PLATFORM_LICENSE_SQL.contains("b.status='active'"));
        assert!(HOLDING_LICENSE_SQL.contains("FROM holding_bindings"));
        assert!(HOLDING_LICENSE_SQL.contains("status='active'"));
        assert!(HOLDING_LICENSE_SQL.contains("FROM assignments a"));
        assert!(HOLDING_LICENSE_SQL.contains("iam_assignment_active"));
        assert!(HOLDING_LICENSE_SQL.contains("iam_principal_active(a.user_id,a.company_id"));
    }

    #[test]
    fn license_sql_denies_cross_namespace_role_and_expired_actor() {
        assert!(PLATFORM_LICENSE_SQL.contains("a.role='platform_admin'"));
        assert!(!PLATFORM_LICENSE_SQL.contains("a.role=$3"));
        assert!(!PLATFORM_LICENSE_SQL.contains("::bigint>n.now_ms"));
        assert!(PLATFORM_LICENSE_SQL.contains("a.valid_until IS NULL"));
        assert!(!HOLDING_LICENSE_SQL.contains("::bigint>n.now_ms"));
        assert!(HOLDING_LICENSE_SQL.contains("a.role='holding_owner'"));
        assert!(HOLDING_LICENSE_SQL.contains("a.scope_kind='holding'"));
        assert!(HOLDING_LICENSE_SQL.contains("a.revoked_at IS NULL"));
        assert!(HOLDING_LICENSE_SQL.contains("a.valid_until IS NULL"));
    }
}
