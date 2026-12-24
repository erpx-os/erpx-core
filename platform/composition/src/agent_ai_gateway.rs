//! Native Platform AI-gateway composition.
//!
//! The current Platform Commercial authority is verified in the Control unit:
//! a Holding Account Control session, a current `platform` assignment and
//! `platform.commercial.read`. The retained route's role gate is preserved
//! exactly (`platform_admin`/`platform_auditor` read, `platform_admin` write)
//! and a write additionally requires the existing
//! `platform.commercial.manage` predicate. The target Holding database is
//! exact configuration and the Agent owner owns policy/statement/cost
//! decisions. The ERPX internal Holding is never a customer target.
//!
//! Mutations verify with `Apply` (`platform.commercial.manage` plus fresh
//! MFA), except typed `SetEnabled(false)` incident disable, which reuses
//! the read operation plus `can_manage`; all re-verify via `require_current`.
use erpx_agent_server::public::gateway::{
    AiGatewayCostInput, AiGatewayHttpBackend, AiGatewayHttpCommand, AiGatewayHttpCommandRequest,
    AiGatewayHttpFuture, AiGatewayHttpReadRequest, AiGatewayHttpTarget, AiGatewayRow,
    AiGatewayStatementInput, AiGatewayPorts, AiPolicyChange, AiProviderStatement,
    AiSetEnabledInput, AiVerifiedCost, PgAiGateway, read_ai_gateway_policy,
    reconcile_ai_provider_statement, record_ai_provider_statement, record_verified_ai_cost,
    safe_ai_gateway_rows, set_ai_platform_key_enabled, update_ai_gateway_policy,
};
use erpx_agent_server::public::quota::{FundingSource, QuotaOutcome};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    platform_commercial_authority::{
        CurrentPlatformCommercialAuthority, PlatformCommercialOperation,
        verify_current_platform_commercial_authority,
    },
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgRequestLease, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, HoldingId};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

fn platform_read_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FORBIDDEN",
        "Platform billing permission required.",
    )
}

fn platform_write_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FORBIDDEN",
        "Only a Platform Admin can change the AI gateway policy.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AI_GATEWAY_UNAVAILABLE",
        "The native AI-gateway service is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Exact registered Platform Host, target Holding pools and Control authority.
/// A request body selects a target Holding only; it never selects the Platform
/// assignment, role or permissions.
const MAX_SAFE_SATANG: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug)]
struct AiCostPlusPrice {
    price_revision_id: String,
    markup_percent: i64,
}

#[derive(Clone)]
pub struct AiGatewayConfiguration {
    platform_host: String,
    platform_holding: HoldingId,
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    holdings: BTreeMap<HoldingId, DatabasePool>,
    clock: Arc<dyn Clock + Send + Sync>,
    ai_cost_plus_price: Option<AiCostPlusPrice>,
}

impl AiGatewayConfiguration {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        platform_host: String,
        platform_holding: HoldingId,
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        registry: Arc<ConfiguredHoldingRegistry>,
        holdings: BTreeMap<HoldingId, DatabasePool>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            platform_host,
            platform_holding,
            control,
            policy,
            registry,
            holdings,
            clock,
            ai_cost_plus_price: None,
        }
    }

    pub fn with_ai_cost_plus_price_revision(
        mut self,
        price_revision_id: impl Into<String>,
        markup_percent: i64,
    ) -> Result<Self, BusinessError> {
        self.ai_cost_plus_price =
            Some(validated_cost_plus_price(price_revision_id, markup_percent)?);
        Ok(self)
    }
}

fn validated_cost_plus_price(
    price_revision_id: impl Into<String>,
    markup_percent: i64,
) -> Result<AiCostPlusPrice, BusinessError> {
    let price_revision_id = price_revision_id.into();
    let bounded = !price_revision_id.trim().is_empty()
        && price_revision_id.len() <= 180
        && !price_revision_id.chars().any(char::is_control);
    if !bounded || !(0..=100).contains(&markup_percent) {
        return Err(BusinessError::invalid(
            "AI_COST_PLUS_PRICE_INVALID",
            "Provide an approved AI cost-plus price revision and markup.",
        ));
    }
    Ok(AiCostPlusPrice {
        price_revision_id,
        markup_percent,
    })
}

enum OwnerCommand {
    SetEnabled(AiSetEnabledInput),
    UpdateLimits(AiPolicyChange),
    Statement(AiGatewayStatementInput),
    Cost(AiGatewayCostInput),
    Reconcile(String),
}


#[derive(PartialEq, Eq)]
struct UsageFacts {
    holding_id: String,
    company_id: String,
    branch_id: Option<String>,
    connection_id: Option<String>,
    funding_source: String,
    provider: String,
    model: String,
    feature: String,
    status: String,
    input_tokens: i64,
    output_tokens: i64,
    units_json: String,
    provider_statement_id: Option<String>,
    currency: Option<String>,
    amount_minor: Option<i64>,
    thb_satang: Option<i64>,
}

fn usage_facts(row: &AiGatewayRow) -> UsageFacts {
    UsageFacts {
        holding_id: row.holding_id.clone(),
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        connection_id: row.connection_id.clone(),
        funding_source: row.funding_source.clone(),
        provider: row.provider.clone(),
        model: row.model.clone(),
        feature: row.feature.clone(),
        status: row.status.clone(),
        input_tokens: row.input_tokens,
        output_tokens: row.output_tokens,
        units_json: row.units_json.clone(),
        provider_statement_id: row.provider_statement_id.clone(),
        currency: row.currency.clone(),
        amount_minor: row.amount_minor,
        thb_satang: row.thb_satang,
    }
}

fn duplicate_charge() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "AI_COST_PLUS_DUPLICATE_REQUEST",
        "The provider statement repeats an AI request.",
    )
}

fn rate_statement_rows(
    rows: &[AiGatewayRow],
    statement_id: &str,
    price: Option<&AiCostPlusPrice>,
) -> Result<(usize, i64, Option<i64>), BusinessError> {
    let mut count = 0usize;
    let mut verified_total = 0i128;
    let mut rated_total = 0i128;
    let mut seen = BTreeSet::new();
    let mut seen_usage: BTreeMap<String, UsageFacts> = BTreeMap::new();
    let mut statements_by_usage: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for row in rows {
        if let Some(owner) = &row.provider_statement_id {
            if !row.usage_id.trim().is_empty() {
                statements_by_usage
                    .entry(row.usage_id.clone())
                    .or_default()
                    .insert(owner.clone());
            }
        }
    }
    for row in rows
        .iter()
        .filter(|row| row.provider_statement_id.as_deref() == Some(statement_id))
    {
        if row.usage_id.trim().is_empty() || row.input_tokens < 0 || row.output_tokens < 0 {
            return Err(BusinessError::invalid(
                "AI_COST_PLUS_USAGE_INVALID",
                "Provider AI usage facts are malformed.",
            ));
        }
        if statements_by_usage
            .get(&row.usage_id)
            .is_some_and(|owners| owners.len() > 1)
        {
            return Err(duplicate_charge());
        }
        if !seen.insert(row.id.clone()) {
            return Err(duplicate_charge());
        }
        let facts = usage_facts(row);
        if let Some(previous) = seen_usage.get(&row.usage_id) {
            if *previous == facts {
                continue;
            }
            return Err(duplicate_charge());
        }
        seen_usage.insert(row.usage_id.clone(), facts);
        let Some(verified) = row.thb_satang else {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "AI_COST_PLUS_STATEMENT_EVIDENCE_MISSING",
                "Reconciled AI cost evidence is incomplete.",
            ));
        };
        if !(0..=MAX_SAFE_SATANG).contains(&verified) {
            return Err(BusinessError::invalid(
                "AI_COST_PLUS_VERIFIED_COST_INVALID",
                "Verified ERPX AI provider cost must be a nonnegative safe integer.",
            ));
        }
        if row.currency.is_none() || row.amount_minor.is_none() || row.verified_at.is_none() {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "AI_COST_PLUS_STATEMENT_EVIDENCE_MISSING",
                "Reconciled AI cost evidence is incomplete.",
            ));
        }
        let funding = FundingSource::parse(&row.funding_source)?;
        let outcome = if row.status == QuotaOutcome::Succeeded.as_str() {
            QuotaOutcome::Succeeded
        } else {
            QuotaOutcome::Failed
        };
        let rated = funding.rate_cost_plus(
            outcome,
            row.reconciled_at.is_some(),
            &row.id,
            statement_id,
            verified,
            price.map(|price| price.markup_percent),
            price.map(|price| price.price_revision_id.as_str()),
        );
        match rated {
            Ok(charge) => rated_total += i128::from(charge.rated_charge_satang),
            Err(error)
                if price.is_none()
                    && matches!(
                        error.code,
                        "AI_COST_PLUS_PRICE_UNAVAILABLE" | "AI_COST_PLUS_PRICE_REVISION_REQUIRED"
                    ) => {}
            Err(error) => return Err(error),
        }
        count += 1;
        verified_total += i128::from(verified);
    }
    if verified_total > i128::from(MAX_SAFE_SATANG)
        || rated_total > i128::from(MAX_SAFE_SATANG)
    {
        return Err(BusinessError::invalid(
            "AI_COST_PLUS_CHARGE_OUT_OF_RANGE",
            "The rated ERPX AI charge exceeds the safe integer range.",
        ));
    }
    Ok((
        count,
        verified_total as i64,
        price.map(|_| rated_total as i64),
    ))
}

fn normalized_fx(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

async fn owner_command(
    connection: &mut PgConnection,
    now: i64,
    user_id: &str,
    holding: &HoldingId,
    command: OwnerCommand,
    ai_cost_plus_price: Option<&AiCostPlusPrice>,
) -> Result<Value, Error> {
    let mut ports = PgAiGateway::new(connection);
    match command {
        OwnerCommand::SetEnabled(input) => {
            let audit_id = uuid::Uuid::new_v4().to_string();
            let view =
                set_ai_platform_key_enabled(&mut ports, now, &audit_id, &input, user_id).await?;
            Ok(serde_json::to_value(view)
                .map_err(|_| PgTransactionError::Business(unavailable()))?)
        }
        OwnerCommand::UpdateLimits(input) => {
            let audit_id = uuid::Uuid::new_v4().to_string();
            let view =
                update_ai_gateway_policy(&mut ports, now, &audit_id, &input, user_id).await?;
            Ok(serde_json::to_value(view)
                .map_err(|_| PgTransactionError::Business(unavailable()))?)
        }
        OwnerCommand::Statement(input) => {
            let statement = AiProviderStatement {
                id: input.id,
                holding_id: holding.as_str().to_owned(),
                provider: input.provider,
                month: input.month,
                currency: input.currency,
                amount_minor: input.amount_minor,
                statement_digest: input.statement_digest,
                verified_by: user_id.to_owned(),
            };
            record_ai_provider_statement(&mut ports, now, &statement).await
        }
        OwnerCommand::Cost(input) => {
            let cost = AiVerifiedCost {
                request_id: input.request_id,
                provider_statement_id: input.provider_statement_id,
                currency: input.currency,
                amount_minor: input.amount_minor,
                thb_satang: input.thb_satang,
                fx_evidence_ref: normalized_fx(input.fx_evidence_ref),
                verified_by: user_id.to_owned(),
            };
            record_verified_ai_cost(&mut ports, now, &cost).await?;
            let reconciled = ports
                .existing_reconciliation(&cost.provider_statement_id)
                .await?
                .and_then(|fact| fact.reconciled_at)
                .is_some();
            let (rated_charge, rating_status) = if !reconciled {
                (None, "awaiting_reconciliation")
            } else {
                match FundingSource::Erpx.rate_cost_plus(
                    QuotaOutcome::Succeeded,
                    true,
                    &cost.request_id,
                    &cost.provider_statement_id,
                    cost.thb_satang,
                    ai_cost_plus_price.map(|price| price.markup_percent),
                    ai_cost_plus_price.map(|price| price.price_revision_id.as_str()),
                ) {
                    Ok(charge) => (Some(charge.rated_charge_satang), "rated"),
                    Err(error)
                        if ai_cost_plus_price.is_none()
                            && matches!(
                                error.code,
                                "AI_COST_PLUS_PRICE_UNAVAILABLE"
                                    | "AI_COST_PLUS_PRICE_REVISION_REQUIRED"
                            ) =>
                    {
                        (None, "price_unavailable")
                    }
                    Err(error) => return Err(PgTransactionError::Business(error)),
                }
            };
            Ok(serde_json::json!({
                "ok": true,
                "requestId": cost.request_id,
                "providerStatementId": cost.provider_statement_id,
                "currency": cost.currency,
                "amountMinor": cost.amount_minor,
                "verifiedProviderCostSatang": cost.thb_satang,
                "fundingSource": FundingSource::Erpx.as_str(),
                "requestStatus": QuotaOutcome::Succeeded.as_str(),
                "reconciliationStatus": if reconciled { "reconciled" } else { "pending" },
                "ratedChargeSatang": rated_charge,
                "priceRevisionId": ai_cost_plus_price.map(|price| price.price_revision_id.as_str()),
                "markupPercent": ai_cost_plus_price.map(|price| price.markup_percent),
                "ratingStatus": rating_status,
            }))
        }
        OwnerCommand::Reconcile(statement_id) => {
            reconcile_ai_provider_statement(&mut ports, now, &statement_id).await?;
            let evidence = ports
                .statement_evidence(&statement_id)
                .await?
                .ok_or_else(|| {
                    PgTransactionError::Business(BusinessError::new(
                        FailureKind::Conflict,
                        "AI_COST_PLUS_STATEMENT_EVIDENCE_MISSING",
                        "Reconciled AI provider statement evidence is unavailable.",
                    ))
                })?;
            let rows = safe_ai_gateway_rows(&mut ports, &evidence.month).await?;
            let (count, verified_total, rated_total) =
                rate_statement_rows(&rows, &statement_id, ai_cost_plus_price)
                    .map_err(PgTransactionError::Business)?;
            Ok(serde_json::json!({
                "ok": true,
                "statementId": statement_id,
                "reconciled": true,
                "reconciledRequestCount": count,
                "verifiedProviderCostSatang": verified_total,
                "fundingSource": FundingSource::Erpx.as_str(),
                "ratedChargeSatang": rated_total,
                "priceRevisionId": ai_cost_plus_price.map(|price| price.price_revision_id.as_str()),
                "markupPercent": ai_cost_plus_price.map(|price| price.markup_percent),
                "ratingStatus": if rated_total.is_some() { "rated" } else { "price_unavailable" },
            }))
        }
    }
}

impl AiGatewayConfiguration {
    fn context(&self, headers: &HeaderMap) -> Result<(DeviceProof, Option<String>), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let proof = inbound.into_proof();
        if proof.active.is_none() {
            return Err(unauthenticated());
        }
        let hint = unique_request_header(headers, "x-erpx-platform-assignment")?.map(str::to_owned);
        Ok((proof, hint))
    }

    fn target(&self, holding: &HoldingId) -> Result<DatabasePool, BusinessError> {
        if holding == &self.platform_holding {
            return Err(not_found());
        }
        self.holdings.get(holding).cloned().ok_or_else(not_found)
    }

    async fn verify(
        &self,
        control: &mut PgConnection,
        proof: DeviceProof,
        hint: Option<&str>,
        operation: PlatformCommercialOperation,
        now: i64,
    ) -> Result<CurrentPlatformCommercialAuthority, Error> {
        verify_current_platform_commercial_authority(
            control,
            &self.platform_host,
            proof,
            (*self.policy).clone(),
            self.registry.clone(),
            &self.platform_holding,
            hint,
            operation,
            now,
        )
        .await
    }
}

pub struct AiGatewayBackend {
    configuration: AiGatewayConfiguration,
}

impl AiGatewayBackend {
    pub fn new(configuration: AiGatewayConfiguration) -> Self {
        Self { configuration }
    }
}

impl AiGatewayHttpBackend for AiGatewayBackend {
    fn read<'a>(&'a self, request: AiGatewayHttpReadRequest<'a>) -> AiGatewayHttpFuture<'a, Value> {
        Box::pin(async move {
            let (proof, hint) = self.configuration.context(request.headers)?;
            let configuration = self.configuration.clone();
            let control = self.configuration.control.clone();
            let clock = self.configuration.clock.clone();
            let holding = request.holding_id.clone();
            PgRequestLease::new(control)
                .run(move |control_connection| {
                    Box::pin(async move {
                        let now = clock.now().get();
                        let authority = configuration
                            .verify(
                                control_connection,
                                proof,
                                hint.as_deref(),
                                PlatformCommercialOperation::Read,
                                now,
                            )
                            .await?;
                        if !matches!(
                            authority.selected().role.as_str(),
                            "platform_admin" | "platform_auditor"
                        ) {
                            return Err(platform_read_forbidden().into());
                        }
                        let target = configuration
                            .target(&holding)
                            .map_err(PgTransactionError::Business)?;
                        let mut unit = target.raw().begin().await?;
                        let outcome = async {
                            let mut ports = PgAiGateway::new(&mut unit);
                            let view = read_ai_gateway_policy(&mut ports, now).await?;
                            authority.require_current(control_connection, now).await?;
                            Ok(view)
                        }
                        .await;
                        match outcome {
                            Ok(view) => {
                                unit.commit().await?;
                                serde_json::to_value(view)
                                    .map_err(|_| PgTransactionError::Business(unavailable()))
                            }
                            Err(error) => {
                                unit.rollback().await?;
                                Err(error)
                            }
                        }
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn command<'a>(
        &'a self,
        request: AiGatewayHttpCommandRequest<'a>,
    ) -> AiGatewayHttpFuture<'a, Value> {
        Box::pin(async move {
            let (proof, hint) = self.configuration.context(request.headers)?;
            let holding = request.holding_id.clone();
            let command = match request.command {
                AiGatewayHttpCommand::SetEnabled(input) => OwnerCommand::SetEnabled(input),
                AiGatewayHttpCommand::UpdateLimits(input) => OwnerCommand::UpdateLimits(input),
                AiGatewayHttpCommand::RecordStatement(input) => OwnerCommand::Statement(input),
                AiGatewayHttpCommand::RecordCost(input) => OwnerCommand::Cost(input),
                AiGatewayHttpCommand::Reconcile(statement_id) => {
                    OwnerCommand::Reconcile(statement_id)
                }
            };
            let configuration = self.configuration.clone();
            let control = self.configuration.control.clone();
            let clock = self.configuration.clock.clone();
            PgRequestLease::new(control)
                .run(move |control_connection| {
                    Box::pin(async move {
                        let now = clock.now().get();
                        let authority = configuration
                            .verify(
                                control_connection,
                                proof,
                                hint.as_deref(),
        CurrentPlatformCommercialAuthority, PlatformCommercialOperation,
                                now,
                            )
                            .await?;
                        if authority.selected().role != "platform_admin" || !authority.can_manage()
                        {
                            return Err(platform_write_forbidden().into());
                        }
                        let target = configuration
                            .target(&holding)
                            .map_err(PgTransactionError::Business)?;
                        let user_id = authority.selected().user_id.clone();
                        let mut unit = target.raw().begin().await?;
                        let outcome = async {
                            authority.require_current(control_connection, now).await?;
                            owner_command(
                                &mut unit,
                                now,
                                &user_id,
                                &holding,
                                command,
                                configuration.ai_cost_plus_price.as_ref(),
                            )
                            .await
                        }
                        .await;
                        match outcome {
                            Ok(value) => {
                                unit.commit().await?;
                                Ok(value)
                            }
                            Err(error) => {
                                unit.rollback().await?;
                                Err(error)
                            }
                        }
                    })
                })
                .await
                .map_err(business)
        })
    }
}

pub fn ai_gateway_target(
    host: String,
    origin: String,
    backend: Arc<dyn AiGatewayHttpBackend>,
) -> AiGatewayHttpTarget {
    AiGatewayHttpTarget {
        host,
        origin,
        backend,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        id: &str,
        funding_source: &str,
        status: &str,
        thb_satang: Option<i64>,
        reconciled_at: Option<i64>,
        provider_statement_id: Option<&str>,
    ) -> AiGatewayRow {
        AiGatewayRow {
            id: id.to_owned(),
            usage_id: format!("usage-{id}"),
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: None,
            connection_id: None,
            funding_source: funding_source.to_owned(),
            provider: "provider-1".to_owned(),
            model: "model-1".to_owned(),
            feature: "feature-1".to_owned(),
            status: status.to_owned(),
            input_tokens: 10,
            output_tokens: 5,
            units_json: "{}".to_owned(),
            created_at: 1_000,
            completed_at: Some(2_000),
            provider_statement_id: provider_statement_id.map(str::to_owned),
            currency: Some("THB".to_owned()),
            amount_minor: thb_satang,
            thb_satang,
            verified_at: Some(3_000),
            reconciled_at,
        }
    }

    fn price() -> AiCostPlusPrice {
        AiCostPlusPrice {
            price_revision_id: "price-revision-1".to_owned(),
            markup_percent: 10,
        }
    }

    #[test]
    fn statement_rows_rate_only_with_configured_contractual_price() {
        let rows = vec![
            row("request-1", "erpx", "succeeded", Some(1_000), Some(4_000), Some("statement-1")),
            row("request-2", "erpx", "succeeded", Some(5), Some(4_000), Some("statement-1")),
            row("request-3", "byok", "succeeded", Some(9_999), Some(4_000), Some("statement-2")),
        ];
        assert_eq!(
            rate_statement_rows(&rows, "statement-1", Some(&price())).unwrap(),
            (2, 1_005, Some(1_106))
        );
        assert_eq!(
            rate_statement_rows(&rows, "statement-1", None).unwrap(),
            (2, 1_005, None)
        );
        assert_eq!(
            rate_statement_rows(&rows, "statement-unknown", Some(&price())).unwrap(),
            (0, 0, Some(0))
        );
    }

    #[test]
    fn statement_rows_never_rate_byok_local_failed_or_unreconciled() {
        let price = price();
        for (funding, status, reconciled, code) in [
            ("byok", "succeeded", Some(4_000), "AI_COST_PLUS_FUNDING_NOT_CHARGEABLE"),
            ("local", "succeeded", Some(4_000), "AI_COST_PLUS_FUNDING_NOT_CHARGEABLE"),
            ("erpx", "failed", Some(4_000), "AI_COST_PLUS_REQUEST_NOT_SUCCEEDED"),
            ("erpx", "succeeded", None, "AI_COST_PLUS_COST_NOT_RECONCILED"),
        ] {
            let rows = vec![row(
                "request-1",
                funding,
                status,
                Some(1_000),
                reconciled,
                Some("statement-1"),
            )];
            assert_eq!(
                rate_statement_rows(&rows, "statement-1", Some(&price))
                    .unwrap_err()
                    .code,
                code
            );
            assert_eq!(
                rate_statement_rows(&rows, "statement-1", None)
                    .unwrap_err()
                    .code,
                code
            );
        }
    }

    #[test]
    fn statement_rows_with_missing_verified_cost_fail_closed() {
        let rows = vec![row(
            "request-1",
            "erpx",
            "succeeded",
            None,
            Some(4_000),
            Some("statement-1"),
        )];
        assert_eq!(
            rate_statement_rows(&rows, "statement-1", None)
                .unwrap_err()
                .code,
            "AI_COST_PLUS_STATEMENT_EVIDENCE_MISSING"
        );
    }

    #[test]
    fn statement_rows_with_duplicate_request_fail_closed() {
        let rows = vec![
            row("request-1", "erpx", "succeeded", Some(1_000), Some(4_000), Some("statement-1")),
            row("request-1", "erpx", "succeeded", Some(1_000), Some(4_000), Some("statement-1")),
        ];
        assert_eq!(
            rate_statement_rows(&rows, "statement-1", Some(&price()))
                .unwrap_err()
                .code,
            "AI_COST_PLUS_DUPLICATE_REQUEST"
        );
        assert_eq!(
            rate_statement_rows(&rows, "statement-1", None)
                .unwrap_err()
                .code,
            "AI_COST_PLUS_DUPLICATE_REQUEST"
        );
    }

    #[test]
    fn statement_rows_replay_identical_usage_from_timed_out_attempt_once() {
        let mut timed_out = row(
            "request-1",
            "erpx",
            "succeeded",
            Some(1_000),
            Some(4_000),
            Some("statement-1"),
        );
        timed_out.usage_id = "usage-1".to_owned();
        let mut repeated = row(
            "request-2",
            "erpx",
            "succeeded",
            Some(1_000),
            Some(4_000),
            Some("statement-1"),
        );
        repeated.usage_id = "usage-1".to_owned();
        repeated.created_at = 1_500;
        repeated.completed_at = Some(2_500);
        repeated.verified_at = Some(3_500);
        repeated.reconciled_at = Some(4_500);
        let rows = vec![timed_out, repeated];
        assert_eq!(
            rate_statement_rows(&rows, "statement-1", Some(&price())).unwrap(),
            (1, 1_000, Some(1_100))
        );
        assert_eq!(
            rate_statement_rows(&rows, "statement-1", None).unwrap(),
            (1, 1_000, None)
        );
    }

    #[test]
    fn statement_rows_with_conflicting_repeated_usage_fail_closed() {
        let mut first = row(
            "request-1",
            "erpx",
            "succeeded",
            Some(1_000),
            Some(4_000),
            Some("statement-1"),
        );
        first.usage_id = "usage-1".to_owned();
        let mut conflicting = row(
            "request-2",
            "erpx",
            "succeeded",
            Some(999),
            Some(4_000),
            Some("statement-1"),
        );
        conflicting.usage_id = "usage-1".to_owned();
        conflicting.amount_minor = Some(999);
        let rows = vec![first, conflicting];
        assert_eq!(
            rate_statement_rows(&rows, "statement-1", Some(&price()))
                .unwrap_err()
                .code,
            "AI_COST_PLUS_DUPLICATE_REQUEST"
        );
        assert_eq!(
            rate_statement_rows(&rows, "statement-1", None)
                .unwrap_err()
                .code,
            "AI_COST_PLUS_DUPLICATE_REQUEST"
        );
    }

    #[test]
    fn statement_rows_with_usage_under_two_statements_fail_closed() {
        let mut first = row(
            "request-1",
            "erpx",
            "succeeded",
            Some(1_000),
            Some(4_000),
            Some("statement-1"),
        );
        first.usage_id = "usage-1".to_owned();
        let mut second = row(
            "request-2",
            "erpx",
            "succeeded",
            Some(1_000),
            Some(4_000),
            Some("statement-2"),
        );
        second.usage_id = "usage-1".to_owned();
        let rows = vec![first, second];
        for statement_id in ["statement-1", "statement-2"] {
            assert_eq!(
                rate_statement_rows(&rows, statement_id, Some(&price()))
                    .unwrap_err()
                    .code,
                "AI_COST_PLUS_DUPLICATE_REQUEST"
            );
        }
    }

    #[test]
    fn statement_rows_with_malformed_usage_fail_closed() {
        let mut negative_input = row(
            "request-1",
            "erpx",
            "succeeded",
            Some(1_000),
            Some(4_000),
            Some("statement-1"),
        );
        negative_input.input_tokens = -1;
        let mut negative_output = row(
            "request-1",
            "erpx",
            "succeeded",
            Some(1_000),
            Some(4_000),
            Some("statement-1"),
        );
        negative_output.output_tokens = -1;
        let mut blank_usage = row(
            "request-1",
            "erpx",
            "succeeded",
            Some(1_000),
            Some(4_000),
            Some("statement-1"),
        );
        blank_usage.usage_id = "  ".to_owned();
        for rows in [
            vec![negative_input],
            vec![negative_output],
            vec![blank_usage],
        ] {
            assert_eq!(
                rate_statement_rows(&rows, "statement-1", Some(&price()))
                    .unwrap_err()
                    .code,
                "AI_COST_PLUS_USAGE_INVALID"
            );
            assert_eq!(
                rate_statement_rows(&rows, "statement-1", None)
                    .unwrap_err()
                    .code,
                "AI_COST_PLUS_USAGE_INVALID"
            );
        }
    }

    #[test]
    fn statement_rows_with_incomplete_cost_evidence_fail_closed() {
        let mut no_currency = row(
            "request-1",
            "erpx",
            "succeeded",
            Some(1_000),
            Some(4_000),
            Some("statement-1"),
        );
        no_currency.currency = None;
        let mut no_amount = row(
            "request-1",
            "erpx",
            "succeeded",
            Some(1_000),
            Some(4_000),
            Some("statement-1"),
        );
        no_amount.amount_minor = None;
        let mut no_verified_at = row(
            "request-1",
            "erpx",
            "succeeded",
            Some(1_000),
            Some(4_000),
            Some("statement-1"),
        );
        no_verified_at.verified_at = None;
        for rows in [vec![no_currency], vec![no_amount], vec![no_verified_at]] {
            assert_eq!(
                rate_statement_rows(&rows, "statement-1", Some(&price()))
                    .unwrap_err()
                    .code,
                "AI_COST_PLUS_STATEMENT_EVIDENCE_MISSING"
            );
        }
    }

    #[test]
    fn statement_rows_with_malformed_status_or_funding_fail_closed() {
        for status in ["pending", "SUCCEEDED", ""] {
            let rows = vec![row(
                "request-1",
                "erpx",
                status,
                Some(1_000),
                Some(4_000),
                Some("statement-1"),
            )];
            assert_eq!(
                rate_statement_rows(&rows, "statement-1", Some(&price()))
                    .unwrap_err()
                    .code,
                "AI_COST_PLUS_REQUEST_NOT_SUCCEEDED"
            );
        }
        for funding in ["ERPX", "simulation"] {
            let rows = vec![row(
                "request-1",
                funding,
                "succeeded",
                Some(1_000),
                Some(4_000),
                Some("statement-1"),
            )];
            assert_eq!(
                rate_statement_rows(&rows, "statement-1", Some(&price()))
                    .unwrap_err()
                    .code,
                "AI_QUOTA_INPUT_INVALID"
            );
        }
    }


    #[test]
    fn fx_evidence_ref_is_canonicalized_for_replay_equality() {
        assert_eq!(normalized_fx(None), None);
        assert_eq!(normalized_fx(Some("  ".to_owned())), None);
        assert_eq!(
            normalized_fx(Some(" bank-rate-1 ".to_owned())),
            Some("bank-rate-1".to_owned())
        );
    }

    #[test]
    fn cost_plus_price_configuration_requires_bounded_revision_and_capped_markup() {
        let validated = validated_cost_plus_price("price-revision-1", 10).unwrap();
        assert_eq!(validated.price_revision_id, "price-revision-1");
        assert_eq!(validated.markup_percent, 10);
        for (revision, markup) in [("", 10), ("price-revision-1", 101), ("price-revision-1", -1)] {
            assert_eq!(
                validated_cost_plus_price(revision, markup)
                    .unwrap_err()
                    .code,
                "AI_COST_PLUS_PRICE_INVALID"
            );
        }
    }
}
