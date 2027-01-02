//! Native Finance expense-setup mapping ingress (Commerce-owned
//! snapshot + initialize write, behind a composition port).
//!
//! Retained TS parity: `GET .../finance/expense-setup` bundles
//! `expensePostingSetup(actor)` (Commerce) next to the Finance
//! prerequisites view, and
//! `POST .../finance/expense-setup/mapping` runs
//! `initializeExpensePostingSetup(actor,
//! expensePostingSetupSchema.parse(input), key)` returning 201
//! `{id, status: "configured", version: 1}`. The mapping row
//! itself is Commerce-owned (`settings.initialize` over the
//! Commerce expense-settings table, reached in TS from
//! `modules/commerce/server/src/adapters/expense-posting-setup.ts`);
//! Finance owns only the reference validation it delegates to
//! (`validateCommercePostingFinanceReferences`) and the
//! authority shape (Company Finance `finance.read` +
//! `finance.write`, holding scope, no branch/department).
//! This module therefore never fabricates a mapping: reads and
//! writes go through [`ExpenseMappingPort`], which composition
//! implements with the Commerce owner. While the port is
//! unbound the write fails closed (503 unavailable) and the
//! read degrades only where TS itself degrades (the
//! `authority-required` empty view); composition must not bind
//! the router without the port.
//!
//! The Commerce port impl owns, exactly as the TS Commerce
//! adapter does: the source locks and purchase checks
//! (`people.directory` / `people.expenses`), the
//! context-key/state agreement checks, the history guards, the
//! Finance reference validation, the `settings.initialize`
//! write and the `commerce.expense-posting-setup.initialize`
//! receipt/replay. Finance-side facts (grants) are decided by
//! composition and passed in; purchase verdicts stay with the
//! port.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

type Error = PgTransactionError<BusinessError>;

// Exact browser request shape of `expensePostingSetupSchema`
// (= `commercePostingSetupSchema.extend({expectedSalesDefaults})`;
// validated output: string fields trimmed like zod `.trim()`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct ExpenseMappingInput {
    pub expected_version: i64,
    pub context_key: String,
    pub chart_id: String,
    pub currency: String,
    pub reason: String,
    pub receivable_account_id: String,
    pub payable_account_id: String,
    pub revenue_account_id: String,
    pub inventory_account_id: String,
    pub clearing_account_id: String,
    pub cogs_account_id: String,
    pub input_tax_account_id: String,
    pub output_tax_account_id: String,
    pub cash_account_id: String,
    pub expected_sales_defaults: Option<Option<SalesDefaultsIdentity>>,
}

/// `salesDefaultsIdentity` (nullable, optional in TS).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct SalesDefaultsIdentity {
    pub id: String,
    pub version: i64,
}

/// Initialize result (`ExpensePostingSetupResult`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ExpenseMappingResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// The decided Finance actor (organization ids only).
#[derive(Clone, Debug)]
pub struct ExpenseMappingActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub scope_kind: String,
}

/// Facts composition already proved: the Finance grants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExpenseMappingFacts {
    pub has_read_permission: bool,
    pub has_write_permission: bool,
    pub has_approve_permission: bool,
}

/// Mapping snapshot (`ExpensePostingSetupView`).
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ExpenseMappingView {
    #[serde(rename = "companyId")]
    pub company_id: String,
    pub available: bool,
    pub configured: Option<bool>,
    pub version: Option<i64>,
    #[serde(rename = "canConfigure")]
    pub can_configure: bool,
    #[serde(rename = "contextKey")]
    pub context_key: Option<String>,
    pub configuration: Option<ExpenseMappingConfiguration>,
    pub charts: Vec<ExpenseMappingChartChoice>,
    pub accounts: Vec<ExpenseMappingAccountChoice>,
    #[serde(rename = "expectedSalesDefaults")]
    pub expected_sales_defaults: Option<SalesDefaultsIdentity>,
    #[serde(rename = "approvedSalesDefaults")]
    pub approved_sales_defaults: Option<ApprovedSalesDefaults>,
    #[serde(rename = "unavailableReason")]
    pub unavailable_reason: Option<String>,
}

/// Stored configuration (`CommercePostingSetupConfiguration`).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseMappingConfiguration {
    #[serde(rename = "chartId")]
    pub chart_id: String,
    pub currency: String,
    #[serde(rename = "receivableAccountId")]
    pub receivable_account_id: String,
    #[serde(rename = "payableAccountId")]
    pub payable_account_id: String,
    #[serde(rename = "revenueAccountId")]
    pub revenue_account_id: String,
    #[serde(rename = "inventoryAccountId")]
    pub inventory_account_id: String,
    #[serde(rename = "clearingAccountId")]
    pub clearing_account_id: String,
    #[serde(rename = "cogsAccountId")]
    pub cogs_account_id: String,
    #[serde(rename = "inputTaxAccountId")]
    pub input_tax_account_id: String,
    #[serde(rename = "outputTaxAccountId")]
    pub output_tax_account_id: String,
    #[serde(rename = "cashAccountId")]
    pub cash_account_id: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ExpenseMappingChartChoice {
    pub id: String,
    pub name: String,
    #[serde(rename = "baseCurrency")]
    pub base_currency: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ExpenseMappingAccountChoice {
    pub id: String,
    #[serde(rename = "chartId")]
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    #[serde(rename = "controlKind")]
    pub control_kind: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct ApprovedSalesDefaults {
    pub id: String,
    pub version: i64,
    #[serde(rename = "chartId")]
    pub chart_id: String,
    pub currency: String,
    #[serde(rename = "receivableAccountId")]
    pub receivable_account_id: String,
    #[serde(rename = "revenueAccountId")]
    pub revenue_account_id: String,
    #[serde(rename = "taxAccountId")]
    pub tax_account_id: Option<String>,
}

/// Cross-owner port composition wires (Commerce owner impl).
pub trait ExpenseMappingPort: Send + Sync {
    fn snapshot<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ExpenseMappingActor,
        facts: &'a ExpenseMappingFacts,
    ) -> Pin<Box<dyn Future<Output = Result<ExpenseMappingView, Error>> + Send + 'a>>;
    fn initialize<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ExpenseMappingActor,
        facts: &'a ExpenseMappingFacts,
        command: &'a CommandKey,
        input: &'a ExpenseMappingInput,
    ) -> Pin<Box<dyn Future<Output = Result<ExpenseMappingResult, Error>> + Send + 'a>>;
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_EXPENSE_MAPPING_COMMAND_UNAVAILABLE",
        "The expense mapping command is unavailable.",
    )
    .into()
}

fn permission_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
    .into()
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn account_id(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (1..=180)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// Mirror `expensePostingSetupSchema` (trimmed output).
pub fn validate_expense_mapping_input(
    input: &ExpenseMappingInput,
) -> Result<ExpenseMappingInput, BusinessError> {
    let invalid = || BusinessError::invalid("VALIDATION_FAILED", "Invalid expense mapping.");
    let trimmed = |value: &str| value.trim().to_owned();
    let reason = trimmed(&input.reason);
    let currency_ok =
        input.currency.chars().count() == 3 && input.currency.bytes().all(|byte| byte.is_ascii_uppercase());
    let context_ok = input.context_key.chars().count() == 64
        && input
            .context_key
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    let fields = [
        account_id(&input.chart_id),
        account_id(&input.receivable_account_id),
        account_id(&input.payable_account_id),
        account_id(&input.revenue_account_id),
        account_id(&input.inventory_account_id),
        account_id(&input.clearing_account_id),
        account_id(&input.cogs_account_id),
        account_id(&input.input_tax_account_id),
        account_id(&input.output_tax_account_id),
        account_id(&input.cash_account_id),
    ];
    let defaults_ok = match &input.expected_sales_defaults {
        None | Some(None) => true,
        Some(Some(identity)) => {
            (1..=180).contains(&utf16_len(identity.id.trim())) && identity.version >= 1
        }
    };
    let valid = input.expected_version == 0
        && context_ok
        && currency_ok
        && (3..=1000).contains(&utf16_len(&reason))
        && defaults_ok
        && fields.iter().all(Option::is_some);
    if !valid {
        return Err(invalid());
    }
    let unwrapped: Vec<String> = fields.into_iter().map(Option::unwrap).collect();
    Ok(ExpenseMappingInput {
        expected_version: 0,
        context_key: input.context_key.clone(),
        chart_id: unwrapped[0].clone(),
        currency: input.currency.clone(),
        reason,
        receivable_account_id: unwrapped[1].clone(),
        payable_account_id: unwrapped[2].clone(),
        revenue_account_id: unwrapped[3].clone(),
        inventory_account_id: unwrapped[4].clone(),
        clearing_account_id: unwrapped[5].clone(),
        cogs_account_id: unwrapped[6].clone(),
        input_tax_account_id: unwrapped[7].clone(),
        output_tax_account_id: unwrapped[8].clone(),
        cash_account_id: unwrapped[9].clone(),
        expected_sales_defaults: input.expected_sales_defaults.clone(),
    })
}

/// TS `expensePostingSetup` early exit: holding scope, no
/// branch/department, `finance.read` plus write-or-approve.
fn authority_required(actor: &ExpenseMappingActor, facts: &ExpenseMappingFacts) -> bool {
    actor.scope_kind != "holding"
        || actor.branch_id.is_some()
        || actor.department_id.is_some()
        || !facts.has_read_permission
        || !(facts.has_write_permission || facts.has_approve_permission)
}

/// The TS `empty(...)` view with `authority-required`.
fn empty_mapping_view(actor: &ExpenseMappingActor) -> ExpenseMappingView {
    ExpenseMappingView {
        company_id: actor.company_id.clone(),
        available: false,
        configured: None,
        version: None,
        can_configure: false,
        context_key: None,
        configuration: None,
        charts: Vec::new(),
        accounts: Vec::new(),
        expected_sales_defaults: None,
        approved_sales_defaults: None,
        unavailable_reason: Some("authority-required".to_owned()),
    }
}

/// Read the Commerce mapping snapshot (dedicated GET mapping
/// route / the bundled GET field). Fails closed when the
/// Commerce port is unbound; the TS authority-required empty
/// view is returned without touching the port or the unit.
pub async fn expense_mapping_view(
    connection: &mut PgConnection,
    actor: &ExpenseMappingActor,
    facts: &ExpenseMappingFacts,
    port: Option<&dyn ExpenseMappingPort>,
) -> Result<ExpenseMappingView, Error> {
    if authority_required(actor, facts) {
        return Ok(empty_mapping_view(actor));
    }
    let port = port.ok_or_else(unavailable)?;
    port.snapshot(connection, actor, facts).await
}

/// Initialize the Commerce mapping (POST mapping, 201).
/// Schema validation precedes the authority checks exactly as
/// the retained route parses before calling the owner; while
/// the Commerce port is unbound the write fails closed (503),
/// never fabricated.
pub async fn initialize_expense_mapping(
    connection: &mut PgConnection,
    actor: &ExpenseMappingActor,
    facts: &ExpenseMappingFacts,
    command: &CommandKey,
    input: &ExpenseMappingInput,
    port: Option<&dyn ExpenseMappingPort>,
) -> Result<ExpenseMappingResult, Error> {
    let prepared = validate_expense_mapping_input(input).map_err(Error::from)?;
    if actor.scope_kind != "holding" || actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_FINANCE_REQUIRED",
            "Use a current Company Finance assignment for Expense posting setup.",
        )
        .into());
    }
    if !facts.has_read_permission || !facts.has_write_permission {
        return Err(permission_required());
    }
    let port = port.ok_or_else(unavailable)?;
    port.initialize(connection, actor, facts, command, &prepared)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_input() -> ExpenseMappingInput {
        ExpenseMappingInput {
            expected_version: 0,
            context_key: "a".repeat(64),
            chart_id: "chart-1".to_owned(),
            currency: "THB".to_owned(),
            reason: "Initial expense posting setup".to_owned(),
            receivable_account_id: "acc-receivable".to_owned(),
            payable_account_id: "acc-payable".to_owned(),
            revenue_account_id: "acc-revenue".to_owned(),
            inventory_account_id: "acc-inventory".to_owned(),
            clearing_account_id: "acc-clearing".to_owned(),
            cogs_account_id: "acc-cogs".to_owned(),
            input_tax_account_id: "acc-input-tax".to_owned(),
            output_tax_account_id: "acc-output-tax".to_owned(),
            cash_account_id: "acc-cash".to_owned(),
            expected_sales_defaults: None,
        }
    }

    fn actor() -> ExpenseMappingActor {
        ExpenseMappingActor {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "accountant".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            scope_kind: "holding".to_owned(),
        }
    }

    #[test]
    fn validate_mapping_input_mirrors_schema() {
        let ok = validate_expense_mapping_input(&valid_input()).unwrap();
        assert_eq!(ok.currency, "THB");
        let trimmed = validate_expense_mapping_input(&ExpenseMappingInput {
            chart_id: "  chart-1  ".to_owned(),
            reason: "  Initial expense posting setup  ".to_owned(),
            ..valid_input()
        })
        .unwrap();
        assert_eq!(trimmed.chart_id, "chart-1");
        assert_eq!(trimmed.reason, "Initial expense posting setup");
        for mutated in [
            ExpenseMappingInput {
                expected_version: 1,
                ..valid_input()
            },
            ExpenseMappingInput {
                context_key: "A".repeat(64),
                ..valid_input()
            },
            ExpenseMappingInput {
                currency: "thb".to_owned(),
                ..valid_input()
            },
            ExpenseMappingInput {
                reason: "no".to_owned(),
                ..valid_input()
            },
            ExpenseMappingInput {
                cash_account_id: String::new(),
                ..valid_input()
            },
            ExpenseMappingInput {
                expected_sales_defaults: Some(Some(SalesDefaultsIdentity {
                    id: "defaults-1".to_owned(),
                    version: 0,
                })),
                ..valid_input()
            },
        ] {
            assert!(
                validate_expense_mapping_input(&mutated).is_err(),
                "{mutated:?}"
            );
        }
        let null_defaults = validate_expense_mapping_input(&ExpenseMappingInput {
            expected_sales_defaults: Some(None),
            ..valid_input()
        });
        assert!(null_defaults.is_ok());
    }

    #[test]
    fn authority_required_matches_ts_early_exit() {
        let facts = ExpenseMappingFacts {
            has_read_permission: true,
            has_write_permission: true,
            has_approve_permission: false,
        };
        assert!(!authority_required(&actor(), &facts));
        assert!(authority_required(
            &actor(),
            &ExpenseMappingFacts {
                has_write_permission: false,
                ..facts
            }
        ));
        assert!(authority_required(
            &ExpenseMappingActor {
                branch_id: Some("branch-1".to_owned()),
                ..actor()
            },
            &facts
        ));
        let empty = empty_mapping_view(&actor());
        assert!(!empty.available);
        assert_eq!(
            empty.unavailable_reason.as_deref(),
            Some("authority-required")
        );
        assert_eq!(empty.configured, None);
    }
}
