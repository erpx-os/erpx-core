//! AI gateway policy, statement, cost and reconciliation commands. The port
//! owns SQL and the caller owns the transaction; this layer validates facts and
//! maps exact retained failure codes.
use crate::gateway::domain_gateway::{
    AiExistingCost, AiGatewayPolicyView, AiGatewayRow, AiPolicyChange, AiPolicyFacts,
    AiProviderStatement, AiReconciliationFact, AiSetEnabledInput, AiStatementEvidence,
    AiVerifiedCost, billing_month, cost_evidence_conflict, cost_evidence_invalid, currency_valid,
    digest_valid, month_bounds, policy_changed, policy_invalid, policy_missing, policy_unchanged,
    positive_integer, reason_required, reservation_allowed, statement_conflict, statement_invalid,
    statement_unbalanced,
};
use crate::quota::domain_quota::FundingSource;
use crate::transport::domain_transport::{AiGatewayScope, loopback_literal_of};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::future::Future;

/// The outcome of the atomic compare-and-set on the singleton policy row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiSetEnabledOutcome {
    Updated,
    Missing,
    Changed,
    Unchanged,
}

pub trait AiGatewayPorts {
    type Error: From<BusinessError> + Send;

    fn policy(
        &mut self,
        start: i64,
        end: i64,
    ) -> impl Future<Output = Result<Option<AiPolicyFacts>, Self::Error>> + Send;

    fn set_enabled(
        &mut self,
        input: &AiSetEnabledInput,
        actor_id: &str,
        audit_id: &str,
        now: i64,
    ) -> impl Future<Output = Result<AiSetEnabledOutcome, Self::Error>> + Send;

    fn update_policy(
        &mut self,
        input: &AiPolicyChange,
        actor_id: &str,
        audit_id: &str,
        now: i64,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    fn insert_statement(
        &mut self,
        input: &AiProviderStatement,
        now: i64,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    fn statement_evidence(
        &mut self,
        id: &str,
    ) -> impl Future<Output = Result<Option<AiStatementEvidence>, Self::Error>> + Send;

    fn insert_cost_evidence(
        &mut self,
        input: &AiVerifiedCost,
        now: i64,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    fn existing_cost_evidence(
        &mut self,
        request_id: &str,
    ) -> impl Future<Output = Result<Option<AiExistingCost>, Self::Error>> + Send;

    fn reconcile(
        &mut self,
        statement_id: &str,
        now: i64,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    fn existing_reconciliation(
        &mut self,
        statement_id: &str,
    ) -> impl Future<Output = Result<Option<AiReconciliationFact>, Self::Error>> + Send;

    fn safe_rows(
        &mut self,
        start: i64,
        end: i64,
    ) -> impl Future<Output = Result<Vec<AiGatewayRow>, Self::Error>> + Send;
}

pub trait AiGatewayReservationPorts: AiGatewayPorts {
    fn lock_holding(
        &mut self,
        holding_id: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    fn reservation_facts(
        &mut self,
        holding_id: &str,
        company_id: &str,
        request_id: &str,
    ) -> impl Future<Output = Result<(bool, bool), Self::Error>> + Send;

    fn reserve(
        &mut self,
        scope: &AiGatewayScope,
        provider: &str,
        model: &str,
        now: i64,
        start: i64,
        end: i64,
        monthly_request_limit: i64,
        reservation_satang: i64,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
}

fn ok() -> Value {
    json!({"ok": true})
}

fn fields_required(value: &str) -> bool {
    !value.trim().is_empty()
}

pub async fn read_ai_gateway_policy<P: AiGatewayPorts>(
    ports: &mut P,
    now: i64,
) -> Result<AiGatewayPolicyView, P::Error> {
    let (start, end) = month_bounds(&billing_month(now))?;
    let facts = ports.policy(start, end).await?.ok_or_else(policy_missing)?;
    Ok(facts.into())
}

pub async fn set_ai_platform_key_enabled<P: AiGatewayPorts>(
    ports: &mut P,
    now: i64,
    audit_id: &str,
    input: &AiSetEnabledInput,
    actor_id: &str,
) -> Result<AiGatewayPolicyView, P::Error> {
    if !fields_required(actor_id) || !fields_required(&input.reason) {
        return Err(reason_required().into());
    }
    positive_integer(input.expected_updated_at)?;
    match ports.set_enabled(input, actor_id, audit_id, now).await? {
        AiSetEnabledOutcome::Updated => read_ai_gateway_policy(ports, now).await,
        AiSetEnabledOutcome::Missing => Err(policy_missing().into()),
        AiSetEnabledOutcome::Changed => Err(policy_changed().into()),
        AiSetEnabledOutcome::Unchanged => Err(policy_unchanged().into()),
    }
}

pub async fn update_ai_gateway_policy<P: AiGatewayPorts>(
    ports: &mut P,
    now: i64,
    audit_id: &str,
    input: &AiPolicyChange,
    actor_id: &str,
) -> Result<AiGatewayPolicyView, P::Error> {
    for value in [
        input.monthly_request_limit,
        input.monthly_spend_cap_satang,
        input.reservation_satang,
    ] {
        positive_integer(value)?;
        if value == 0 {
            return Err(policy_invalid().into());
        }
    }
    if !fields_required(actor_id) || !fields_required(&input.reason) {
        return Err(reason_required().into());
    }
    if !ports.update_policy(input, actor_id, audit_id, now).await? {
        return Err(policy_missing().into());
    }
    read_ai_gateway_policy(ports, now).await
}

pub async fn record_ai_provider_statement<P: AiGatewayPorts>(
    ports: &mut P,
    now: i64,
    input: &AiProviderStatement,
) -> Result<Value, P::Error> {
    positive_integer(input.amount_minor)?;
    let _ = month_bounds(&input.month).map_err(|_| statement_invalid())?;
    if !fields_required(&input.id)
        || !fields_required(&input.holding_id)
        || !fields_required(&input.provider)
        || !currency_valid(&input.currency)
        || !digest_valid(&input.statement_digest)
        || !fields_required(&input.verified_by)
    {
        return Err(statement_invalid().into());
    }
    if ports.insert_statement(input, now).await? {
        return Ok(ok());
    }
    let existing = ports
        .statement_evidence(&input.id)
        .await?
        .ok_or_else(statement_conflict)?;
    if existing.holding_id == input.holding_id
        && existing.provider == input.provider
        && existing.month == input.month
        && existing.currency == input.currency
        && existing.amount_minor == input.amount_minor
        && existing.statement_digest == input.statement_digest
    {
        Ok(ok())
    } else {
        Err(statement_conflict().into())
    }
}

pub async fn record_verified_ai_cost<P: AiGatewayPorts>(
    ports: &mut P,
    now: i64,
    input: &AiVerifiedCost,
) -> Result<Value, P::Error> {
    positive_integer(input.amount_minor)?;
    positive_integer(input.thb_satang)?;
    let fx_required = input
        .fx_evidence_ref
        .as_deref()
        .is_none_or(|value| value.trim().is_empty());
    if !fields_required(&input.request_id)
        || !currency_valid(&input.currency)
        || !fields_required(&input.provider_statement_id)
        || !fields_required(&input.verified_by)
        || (input.currency != "THB" && fx_required)
    {
        return Err(cost_evidence_invalid().into());
    }
    if ports.insert_cost_evidence(input, now).await? {
        return Ok(ok());
    }
    let existing = ports
        .existing_cost_evidence(&input.request_id)
        .await?
        .ok_or_else(cost_evidence_conflict)?;
    if existing.provider_statement_id == input.provider_statement_id
        && existing.currency == input.currency
        && existing.amount_minor == input.amount_minor
        && existing.thb_satang == input.thb_satang
        && existing.fx_evidence_ref == input.fx_evidence_ref
    {
        Ok(ok())
    } else {
        Err(cost_evidence_conflict().into())
    }
}

pub async fn reconcile_ai_provider_statement<P: AiGatewayPorts>(
    ports: &mut P,
    now: i64,
    statement_id: &str,
) -> Result<Value, P::Error> {
    if !ports.reconcile(statement_id, now).await? {
        let existing = ports.existing_reconciliation(statement_id).await?;
        if !existing.and_then(|fact| fact.reconciled_at).is_some() {
            return Err(statement_unbalanced().into());
        }
    }
    Ok(ok())
}

pub async fn safe_ai_gateway_rows<P: AiGatewayPorts>(
    ports: &mut P,
    month: &str,
) -> Result<Vec<AiGatewayRow>, P::Error> {
    let (start, end) = month_bounds(month)?;
    ports.safe_rows(start, end).await
}

fn gateway_scope_error() -> BusinessError {
    BusinessError::invalid(
        "AI_GATEWAY_SCOPE",
        "The AI request is missing its billing scope.",
    )
}

fn gateway_blocked() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "AI_GATEWAY_BLOCKED",
        "AI is paused, its monthly limit was reached, or this request was already sent. Continue manually or ask an administrator to review the limit.",
    )
}

fn provider_admitted(scope: &AiGatewayScope, provider: &str) -> bool {
    let loopback = loopback_literal_of(&provider.to_ascii_lowercase()).is_some();
    matches!(scope.funding_source, FundingSource::Local) == loopback
}

pub async fn reserve_ai_gateway_request<P: AiGatewayReservationPorts>(
    ports: &mut P,
    now: i64,
    scope: &AiGatewayScope,
    provider: &str,
    model: &str,
) -> Result<(), P::Error> {
    if !fields_required(&scope.request_id)
        || !fields_required(&scope.feature)
        || !fields_required(&scope.company_id)
        || !fields_required(&scope.holding_id)
        || !fields_required(provider)
        || !fields_required(model)
    {
        return Err(gateway_scope_error().into());
    }
    if !provider_admitted(scope, provider) {
        return Err(gateway_blocked().into());
    }
    let (start, end) = month_bounds(&billing_month(now))?;
    ports.lock_holding(&scope.holding_id).await?;
    let policy = ports.policy(start, end).await?;
    let (scope_valid, already_reserved) = ports
        .reservation_facts(&scope.holding_id, &scope.company_id, &scope.request_id)
        .await?;
    if !reservation_allowed(
        policy.as_ref(),
        scope.funding_source.as_str(),
        scope_valid,
        already_reserved,
    ) {
        return Err(gateway_blocked().into());
    }
    let Some(policy) = policy else {
        return Err(gateway_blocked().into());
    };
    if !ports
        .reserve(
            scope,
            provider,
            model,
            now,
            start,
            end,
            policy.monthly_request_limit,
            if scope.funding_source.is_erpx_funded() {
                policy.reservation_satang
            } else {
                0
            },
        )
        .await?
    {
        return Err(gateway_blocked().into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        policy: Option<AiPolicyFacts>,
        scope_valid: bool,
        reserve_result: bool,
        calls: Vec<&'static str>,
        reserved: Option<(String, String)>,
        reserved_satang: Option<i64>,
    }

    impl AiGatewayPorts for Fake {
        type Error = BusinessError;

        async fn policy(&mut self, _: i64, _: i64) -> Result<Option<AiPolicyFacts>, BusinessError> {
            self.calls.push("policy");
            Ok(self.policy.clone())
        }

        async fn set_enabled(
            &mut self,
            _: &AiSetEnabledInput,
            _: &str,
            _: &str,
            _: i64,
        ) -> Result<AiSetEnabledOutcome, BusinessError> {
            Ok(AiSetEnabledOutcome::Updated)
        }

        async fn update_policy(
            &mut self,
            _: &AiPolicyChange,
            _: &str,
            _: &str,
            _: i64,
        ) -> Result<bool, BusinessError> {
            Ok(true)
        }

        async fn insert_statement(
            &mut self,
            _: &AiProviderStatement,
            _: i64,
        ) -> Result<bool, BusinessError> {
            Ok(true)
        }

        async fn statement_evidence(
            &mut self,
            _: &str,
        ) -> Result<Option<AiStatementEvidence>, BusinessError> {
            Ok(None)
        }

        async fn insert_cost_evidence(
            &mut self,
            _: &AiVerifiedCost,
            _: i64,
        ) -> Result<bool, BusinessError> {
            self.calls.push("insert_cost_evidence");
            Ok(true)
        }

        async fn existing_cost_evidence(
            &mut self,
            _: &str,
        ) -> Result<Option<AiExistingCost>, BusinessError> {
            Ok(None)
        }

        async fn reconcile(&mut self, _: &str, _: i64) -> Result<bool, BusinessError> {
            Ok(true)
        }

        async fn existing_reconciliation(
            &mut self,
            _: &str,
        ) -> Result<Option<AiReconciliationFact>, BusinessError> {
            Ok(None)
        }

        async fn safe_rows(&mut self, _: i64, _: i64) -> Result<Vec<AiGatewayRow>, BusinessError> {
            Ok(Vec::new())
        }
    }

    impl AiGatewayReservationPorts for Fake {
        async fn lock_holding(&mut self, _: &str) -> Result<(), BusinessError> {
            self.calls.push("lock_holding");
            Ok(())
        }

        async fn reservation_facts(
            &mut self,
            _: &str,
            _: &str,
            _: &str,
        ) -> Result<(bool, bool), BusinessError> {
            self.calls.push("reservation_facts");
            Ok((self.scope_valid, false))
        }

        async fn reserve(
            &mut self,
            _: &AiGatewayScope,
            provider: &str,
            model: &str,
            _: i64,
            _: i64,
            _: i64,
            _: i64,
            reservation_satang: i64,
        ) -> Result<bool, BusinessError> {
            self.calls.push("reserve");
            self.reserved = Some((provider.to_owned(), model.to_owned()));
            self.reserved_satang = Some(reservation_satang);
            Ok(self.reserve_result)
        }
    }

    fn policy(enabled: bool) -> AiPolicyFacts {
        AiPolicyFacts {
            platform_enabled: enabled,
            monthly_request_limit: 100,
            monthly_spend_cap_satang: 100_000,
            reservation_satang: 10,
            updated_by: "owner".into(),
            updated_at: 42,
            monthly_requests: 1,
            monthly_reserved_or_verified_satang: 0,
            pending_platform_cost_requests: 0,
        }
    }

    fn scope(funding_source: FundingSource) -> AiGatewayScope {
        AiGatewayScope {
            holding_id: "holding-1".into(),
            company_id: "company-1".into(),
            branch_id: None,
            connection_id: Some("conn-1".into()),
            funding_source,
            feature: "assistant".into(),
            request_id: "request-1".into(),
            usage_id: None,
        }
    }

    #[tokio::test]
    async fn local_failure_fallback_to_remote_provider_is_blocked() {
        let mut fake = Fake {
            policy: Some(policy(false)),
            scope_valid: true,
            reserve_result: true,
            ..Fake::default()
        };
        let result = reserve_ai_gateway_request(
            &mut fake,
            0,
            &scope(FundingSource::Local),
            "api.provider.example",
            "remote-model",
        )
        .await;
        assert_eq!(result.unwrap_err().code, "AI_GATEWAY_BLOCKED");
        assert!(fake.calls.is_empty());
        assert!(fake.reserved.is_none());
    }

    #[tokio::test]
    async fn local_scope_admits_loopback_provider() {
        let mut fake = Fake {
            policy: Some(policy(false)),
            scope_valid: true,
            reserve_result: true,
            ..Fake::default()
        };
        reserve_ai_gateway_request(
            &mut fake,
            0,
            &scope(FundingSource::Local),
            "localhost:11434",
            "local-model",
        )
        .await
        .expect("loopback reserve");
        assert_eq!(
            fake.reserved,
            Some(("localhost:11434".to_owned(), "local-model".to_owned()))
        );
        assert_eq!(
            fake.calls,
            vec!["lock_holding", "policy", "reservation_facts", "reserve"]
        );
    }

    #[tokio::test]
    async fn local_scope_admits_uppercase_loopback_provider() {
        let mut fake = Fake {
            policy: Some(policy(false)),
            scope_valid: true,
            reserve_result: true,
            ..Fake::default()
        };
        reserve_ai_gateway_request(
            &mut fake,
            0,
            &scope(FundingSource::Local),
            "LOCALHOST:11434",
            "local-model",
        )
        .await
        .expect("loopback reserve");
        assert_eq!(
            fake.reserved,
            Some(("LOCALHOST:11434".to_owned(), "local-model".to_owned()))
        );
        assert_eq!(
            fake.calls,
            vec!["lock_holding", "policy", "reservation_facts", "reserve"]
        );
    }

    #[tokio::test]
    async fn local_scope_blocks_localhost_lookalike_provider() {
        let mut fake = Fake {
            policy: Some(policy(false)),
            scope_valid: true,
            reserve_result: true,
            ..Fake::default()
        };
        let result = reserve_ai_gateway_request(
            &mut fake,
            0,
            &scope(FundingSource::Local),
            "LOCALHOST.evil.example:11434",
            "remote-model",
        )
        .await;
        assert_eq!(result.unwrap_err().code, "AI_GATEWAY_BLOCKED");
        assert!(fake.calls.is_empty());
        assert!(fake.reserved.is_none());
    }

    #[tokio::test]
    async fn remote_scope_stays_blocked_when_platform_disabled() {
        let mut fake = Fake {
            policy: Some(policy(false)),
            scope_valid: true,
            reserve_result: true,
            ..Fake::default()
        };
        let result = reserve_ai_gateway_request(
            &mut fake,
            0,
            &scope(FundingSource::Erpx),
            "api.provider.example",
            "model-1",
        )
        .await;
        assert_eq!(result.unwrap_err().code, "AI_GATEWAY_BLOCKED");
        assert!(fake.reserved.is_none());
    }

    #[tokio::test]
    async fn missing_model_is_a_scope_error_before_any_port_call() {
        let mut fake = Fake {
            policy: Some(policy(true)),
            scope_valid: true,
            reserve_result: true,
            ..Fake::default()
        };
        let result = reserve_ai_gateway_request(
            &mut fake,
            0,
            &scope(FundingSource::Byok),
            "api.provider.example",
            " ",
        )
        .await;
        assert_eq!(result.unwrap_err().code, "AI_GATEWAY_SCOPE");
        assert!(fake.calls.is_empty());
    }

    #[tokio::test]
    async fn erpx_scope_blocks_loopback_provider_before_any_port_call() {
        let mut fake = Fake {
            policy: Some(policy(true)),
            scope_valid: true,
            reserve_result: true,
            ..Fake::default()
        };
        let result = reserve_ai_gateway_request(
            &mut fake,
            0,
            &scope(FundingSource::Erpx),
            "localhost:11434",
            "local-model",
        )
        .await;
        assert_eq!(result.unwrap_err().code, "AI_GATEWAY_BLOCKED");
        assert!(fake.calls.is_empty());
        assert!(fake.reserved.is_none());
        assert_eq!(fake.reserved_satang, None);
    }

    #[tokio::test]
    async fn byok_scope_blocks_loopback_provider_before_any_port_call() {
        let mut fake = Fake {
            policy: Some(policy(true)),
            scope_valid: true,
            reserve_result: true,
            ..Fake::default()
        };
        let result = reserve_ai_gateway_request(
            &mut fake,
            0,
            &scope(FundingSource::Byok),
            "127.0.0.1:11434",
            "local-model",
        )
        .await;
        assert_eq!(result.unwrap_err().code, "AI_GATEWAY_BLOCKED");
        assert!(fake.calls.is_empty());
        assert!(fake.reserved.is_none());
        assert_eq!(fake.reserved_satang, None);
    }

    #[tokio::test]
    async fn non_erpx_reservations_carry_zero_satang() {
        for (funding, provider) in [
            (FundingSource::Local, "localhost:11434"),
            (FundingSource::Byok, "api.provider.example"),
        ] {
            let mut fake = Fake {
                policy: Some(policy(true)),
                scope_valid: true,
                reserve_result: true,
                ..Fake::default()
            };
            reserve_ai_gateway_request(&mut fake, 0, &scope(funding), provider, "model-1")
                .await
                .expect("non-erpx reserve");
            assert_eq!(fake.reserved_satang, Some(0));
        }
        let mut fake = Fake {
            policy: Some(policy(true)),
            scope_valid: true,
            reserve_result: true,
            ..Fake::default()
        };
        reserve_ai_gateway_request(
            &mut fake,
            0,
            &scope(FundingSource::Erpx),
            "api.provider.example",
            "model-1",
        )
        .await
        .expect("erpx reserve");
        assert_eq!(fake.reserved_satang, Some(10));
    }

    #[tokio::test]
    async fn empty_request_id_is_invalid_cost_evidence_not_conflict() {
        for request_id in ["", "   "] {
            let mut fake = Fake::default();
            let input = AiVerifiedCost {
                request_id: request_id.to_owned(),
                provider_statement_id: "statement-1".into(),
                currency: "THB".into(),
                amount_minor: 100,
                thb_satang: 350,
                fx_evidence_ref: None,
                verified_by: "admin-1".into(),
            };
            let result = record_verified_ai_cost(&mut fake, 0, &input).await;
            assert_eq!(result.unwrap_err().code, "AI_COST_EVIDENCE_INVALID");
            assert!(fake.calls.is_empty());
        }
    }
}
