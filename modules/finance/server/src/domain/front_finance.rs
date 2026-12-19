//! Front catch-all finance facts (census G2/G6/P16): the money actor
//! subset, `moneyContext` assembly, the ISO 4217 preference refine and
//! the idempotent-replay predicate. Pure facts only; SQL lives in the
//! adapters and session/permission proof stays with composition.
use crate::domain::company_money::{CurrencyRules, CurrencyView, ManualRate, MoneyContext};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;

/// Money facts the front actor carries (`WorkContext` subset the
/// retained `moneyContext` reads). `finance_approve` is the resolved
/// `finance.approve` membership; composition proves it, this crate
/// never re-derives it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontMoneyActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub finance_approve: bool,
}

/// `canConfirmRate` of the retained `moneyContext`: company-level
/// approvers only. The front ingress pins `false` over this value.
pub fn can_confirm_rate(actor: &FrontMoneyActor) -> bool {
    actor.branch_id.is_none() && actor.department_id.is_none() && actor.finance_approve
}

/// Assemble `moneyContext` exactly as the retained application does:
/// default falls back to `USD`, display falls back preference ->
/// settings -> `USD`.
#[allow(clippy::too_many_arguments)]
pub fn assemble_money_context(
    actor: &FrontMoneyActor,
    settings: Option<String>,
    preference: Option<String>,
    scales: BTreeMap<String, i64>,
    rates: Vec<ManualRate>,
    currencies: Vec<CurrencyView>,
) -> MoneyContext {
    let default_currency = settings.clone().unwrap_or_else(|| "USD".to_owned());
    let display_currency = preference
        .or(settings)
        .unwrap_or_else(|| "USD".to_owned());
    MoneyContext {
        company_id: actor.company_id.clone(),
        default_currency,
        display_currency,
        scales,
        rates,
        currencies,
        can_confirm_rate: can_confirm_rate(actor),
    }
}

/// Retained `preferenceSchema` refine (`domain/company-money.ts`):
/// `^[A-Z]{3}$` plus a current ISO 4217 code, surfaced by the routes
/// as 422 `INVALID_CURRENCY` with the first Zod issue message
/// verbatim.
pub fn validate_preference_currency(
    rules: &CurrencyRules,
    currency: &str,
) -> Result<(), BusinessError> {
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err(BusinessError::invalid(
            "INVALID_CURRENCY",
            "Invalid string: must match pattern /^[A-Z]{3}$/",
        ));
    }
    if !rules.contains(currency) {
        return Err(BusinessError::invalid(
            "INVALID_CURRENCY",
            "Use a current ISO 4217 code.",
        ));
    }
    Ok(())
}

/// A stored command receipt replays only when hash, operation and
/// record all match the incoming command.
pub fn replay_matches(
    receipt_hash: &str,
    fingerprint: &str,
    receipt_operation: &str,
    operation: &str,
    receipt_record_id: &str,
    record_id: &str,
) -> bool {
    receipt_hash == fingerprint && receipt_operation == operation && receipt_record_id == record_id
}

pub fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::company_money::CurrencyDefinition;

    fn rules() -> CurrencyRules {
        CurrencyRules::new(vec![
            CurrencyDefinition {
                code: "THB".to_owned(),
                scale: Some(2),
            },
            CurrencyDefinition {
                code: "USD".to_owned(),
                scale: Some(2),
            },
            CurrencyDefinition {
                code: "XAU".to_owned(),
                scale: None,
            },
        ])
        .unwrap()
    }

    fn actor(branch: Option<&str>, dept: Option<&str>, approve: bool) -> FrontMoneyActor {
        FrontMoneyActor {
            user_id: "u1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: branch.map(str::to_owned),
            department_id: dept.map(str::to_owned),
            finance_approve: approve,
        }
    }

    #[test]
    fn preference_refine_accepts_only_shaped_known_codes() {
        let rules = rules();
        assert!(validate_preference_currency(&rules, "THB").is_ok());
        assert!(validate_preference_currency(&rules, "XAU").is_ok());
        for bad in ["thb", "TH", "THBB", "T1B", "T B"] {
            let error = validate_preference_currency(&rules, bad).unwrap_err();
            assert_eq!(error.code, "INVALID_CURRENCY", "{bad}");
            assert_eq!(
                error.message, "Invalid string: must match pattern /^[A-Z]{3}$/",
                "{bad}"
            );
            assert_eq!(error.kind, FailureKind::InvalidInput, "{bad}");
        }
        let error = validate_preference_currency(&rules, "ZZZ").unwrap_err();
        assert_eq!(error.code, "INVALID_CURRENCY");
        assert_eq!(error.message, "Use a current ISO 4217 code.");
    }

    #[test]
    fn can_confirm_rate_needs_company_level_approver() {
        assert!(can_confirm_rate(&actor(None, None, true)));
        assert!(!can_confirm_rate(&actor(Some("b"), None, true)));
        assert!(!can_confirm_rate(&actor(None, Some("d"), true)));
        assert!(!can_confirm_rate(&actor(None, None, false)));
    }

    #[test]
    fn context_fallbacks_mirror_retained_money_context() {
        let a = actor(None, None, true);
        let bare = assemble_money_context(&a, None, None, BTreeMap::new(), vec![], vec![]);
        assert_eq!(bare.company_id, "c1");
        assert_eq!(bare.default_currency, "USD");
        assert_eq!(bare.display_currency, "USD");
        assert!(bare.can_confirm_rate);

        let with_settings = assemble_money_context(
            &a,
            Some("THB".into()),
            None,
            BTreeMap::new(),
            vec![],
            vec![],
        );
        assert_eq!(with_settings.default_currency, "THB");
        assert_eq!(with_settings.display_currency, "THB");

        let with_preference = assemble_money_context(
            &a,
            Some("THB".into()),
            Some("EUR".into()),
            BTreeMap::new(),
            vec![],
            vec![],
        );
        assert_eq!(with_preference.default_currency, "THB");
        assert_eq!(with_preference.display_currency, "EUR");
    }

    #[test]
    fn replay_requires_every_fact() {
        assert!(replay_matches("h", "h", "op", "op", "r", "r"));
        assert!(!replay_matches("x", "h", "op", "op", "r", "r"));
        assert!(!replay_matches("h", "h", "x", "op", "r", "r"));
        assert!(!replay_matches("h", "h", "op", "op", "x", "r"));
        let error = idempotency_conflict();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(
            error.message,
            "This command key belongs to a different request."
        );
    }
}
