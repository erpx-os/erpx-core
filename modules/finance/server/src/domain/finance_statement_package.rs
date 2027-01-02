//! Native Finance statement-package domain model.
//!
//! Owner successor of the retained TS domain
//! `modules/finance/server/src/domain/reporting.ts` for the
//! statement-package POST family only (`statementPackageSchema`,
//! `reportingDecisionSchema`, `createReportingPolicy.statement`,
//! `statementHtml`). Year-closing schemas/logic in the same TS file
//! are a sibling owner (`StatementPackage*` DUE arms here;
//! `YearClosing*` stays DUE) and are not ported.
//!
//! Pure layer: Zod-equivalent validation (`.strict()` objects via
//! `deny_unknown_fields`, trimmed `reason` 10..4000 UTF-16 units,
//! ISO dates, presentation 1..1000 lines), the TFRS-for-NPAEs
//! presentation table (copied verbatim, in TS key order, from
//! `modules/finance/ui/src/lib/finance-reporting.ts`
//! `financialPresentation` / `financialNoteTitles`), the statement
//! aggregation policy, the export HTML renderer, and the canonical
//! JSON builders whose byte shapes the owner-write binds and the
//! replay fingerprint consume. No SQL, no actor, no clock.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};

/// One `financialPresentation` definition (label/category/statement).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentationDef {
    pub code: &'static str,
    pub label: &'static str,
    pub category: &'static str,
    pub statement: &'static str,
}

/// The 29 TFRS-for-NPAEs presentation codes in retained TS key order
/// (`Object.keys(financialPresentation)`; also the export-HTML row
/// order). Do not sort.
pub const PRESENTATION: &[PresentationDef] = &[
    PresentationDef {
        code: "cash_equivalents",
        label: "Cash and cash equivalents",
        category: "asset",
        statement: "position",
    },
    PresentationDef {
        code: "trade_receivables",
        label: "Trade and other receivables",
        category: "asset",
        statement: "position",
    },
    PresentationDef {
        code: "current_investments",
        label: "Current investments",
        category: "asset",
        statement: "position",
    },
    PresentationDef {
        code: "inventory",
        label: "Inventories",
        category: "asset",
        statement: "position",
    },
    PresentationDef {
        code: "other_current_assets",
        label: "Other current assets",
        category: "asset",
        statement: "position",
    },
    PresentationDef {
        code: "non_current_investments",
        label: "Non-current investments",
        category: "asset",
        statement: "position",
    },
    PresentationDef {
        code: "property_plant_equipment",
        label: "Property, plant and equipment",
        category: "asset",
        statement: "position",
    },
    PresentationDef {
        code: "intangible_assets",
        label: "Intangible assets",
        category: "asset",
        statement: "position",
    },
    PresentationDef {
        code: "investment_property",
        label: "Investment property",
        category: "asset",
        statement: "position",
    },
    PresentationDef {
        code: "other_non_current_assets",
        label: "Other non-current assets",
        category: "asset",
        statement: "position",
    },
    PresentationDef {
        code: "trade_payables",
        label: "Trade and other payables",
        category: "liability",
        statement: "position",
    },
    PresentationDef {
        code: "current_borrowings",
        label: "Current borrowings",
        category: "liability",
        statement: "position",
    },
    PresentationDef {
        code: "current_tax_payable",
        label: "Current income tax payable",
        category: "liability",
        statement: "position",
    },
    PresentationDef {
        code: "other_current_liabilities",
        label: "Other current liabilities",
        category: "liability",
        statement: "position",
    },
    PresentationDef {
        code: "non_current_borrowings",
        label: "Non-current borrowings",
        category: "liability",
        statement: "position",
    },
    PresentationDef {
        code: "other_non_current_liabilities",
        label: "Other non-current liabilities",
        category: "liability",
        statement: "position",
    },
    PresentationDef {
        code: "paid_in_capital",
        label: "Paid-in capital",
        category: "equity",
        statement: "position",
    },
    PresentationDef {
        code: "share_premium",
        label: "Share premium",
        category: "equity",
        statement: "position",
    },
    PresentationDef {
        code: "reserves",
        label: "Other reserves",
        category: "equity",
        statement: "position",
    },
    PresentationDef {
        code: "retained_earnings",
        label: "Retained earnings and current result",
        category: "equity",
        statement: "position",
    },
    PresentationDef {
        code: "sales_revenue",
        label: "Sales and service revenue",
        category: "revenue",
        statement: "income",
    },
    PresentationDef {
        code: "other_income",
        label: "Other income",
        category: "other_income",
        statement: "income",
    },
    PresentationDef {
        code: "cost_of_sales",
        label: "Cost of sales and services",
        category: "expense",
        statement: "income",
    },
    PresentationDef {
        code: "selling_expenses",
        label: "Selling expenses",
        category: "expense",
        statement: "income",
    },
    PresentationDef {
        code: "administrative_expenses",
        label: "Administrative expenses",
        category: "expense",
        statement: "income",
    },
    PresentationDef {
        code: "finance_costs",
        label: "Finance costs",
        category: "expense",
        statement: "income",
    },
    PresentationDef {
        code: "current_tax_expense",
        label: "Current income tax expense",
        category: "expense",
        statement: "income",
    },
    PresentationDef {
        code: "other_operating_expenses",
        label: "Other operating expenses",
        category: "expense",
        statement: "income",
    },
    PresentationDef {
        code: "other_expenses",
        label: "Other expenses",
        category: "other_expense",
        statement: "income",
    },
];

/// Note titles in retained TS key order (`financialNoteTitles`).
pub const NOTE_TITLES: &[(&str, &str)] = &[
    ("basis", "Basis of preparation"),
    ("policies", "Significant accounting policies"),
    ("going_concern", "Going concern"),
    ("judgments", "Material judgments and estimates"),
    (
        "disclosures",
        "Account disclosures, commitments and events after reporting date",
    ),
];

pub fn presentation_def(code: &str) -> Option<&'static PresentationDef> {
    PRESENTATION.iter().find(|def| def.code == code)
}

/// Exact browser request shape of `statementPackageSchema`
/// (`.strict()`; `previousPackageId` optional). Unknown keys fail
/// deserialization, mirroring Zod strict mode.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct StatementPackageInput {
    pub chart_id: String,
    pub start_date: String,
    pub end_date: String,
    pub comparative_start_date: String,
    pub comparative_end_date: String,
    pub previous_package_id: Option<String>,
    pub presentation: Vec<StatementPresentationInput>,
    pub notes: StatementNotesInput,
    pub reason: String,
}

/// One presentation row (`{accountId, line}`; `.strict()` via the
/// parent array element shape in Zod — unknown keys fail).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct StatementPresentationInput {
    pub account_id: String,
    pub line: String,
}

/// The five note texts, each a trimmed `reason` (10..4000 units).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct StatementNotesInput {
    pub basis: String,
    pub policies: String,
    pub going_concern: String,
    pub judgments: String,
    pub disclosures: String,
}

/// Exact browser request shape of `reportingDecisionSchema`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct ReportingDecisionInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Validated prepare facts: trimmed reason + note texts, presentation
/// rows in caller order, dates verbatim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedStatementPackage {
    pub chart_id: String,
    pub start_date: String,
    pub end_date: String,
    pub comparative_start_date: String,
    pub comparative_end_date: String,
    pub previous_package_id: Option<String>,
    pub presentation: Vec<StatementPresentationInput>,
    pub notes: StatementNotesInput,
    pub reason: String,
}

/// Validated decision facts: positive expected version, trimmed reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedReportingDecision {
    pub expected_version: i64,
    pub reason: String,
}

/// Chart row (`finance_rd_report_chart`): snake-case keys are the
/// retained snapshot shape (`SELECT ... n.display_name company_name`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartRow {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub status: String,
    pub company_name: String,
}

/// Accounting-profile row (`finance_rd_report_profile`, `SELECT *`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileRow {
    pub id: String,
    pub version: i64,
    pub statutory_chart_id: String,
    pub fiscal_start_month: i64,
    pub effective_date: String,
    pub policy_evidence: String,
    pub eligibility_evidence: String,
    pub inventory_policy: String,
    pub depreciation_policy: String,
    pub tax_basis: String,
}

/// Account totals row (`finance_rd_report_totals` aliases).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AccountRow {
    pub id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    pub status: String,
    pub balance_minor: i64,
    pub opening_minor: i64,
    pub income_minor: i64,
    pub owner_movements_minor: i64,
    pub closing_transfer_minor: i64,
}

/// Source-evidence line (`finance_rd_reporting_source_lines` aliases,
/// in SELECT order; part of the source-fingerprint digest input).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceLineRow {
    pub id: String,
    pub version: i64,
    pub entry_date: String,
    pub source_type: String,
    pub source_id: Option<String>,
    pub currency: String,
    pub fx_rate_micros: i64,
    pub line_id: String,
    pub account_id: String,
    pub base_debit_minor: i64,
    pub base_credit_minor: i64,
    pub ordinal: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatementDates {
    pub start: String,
    pub end: String,
}

/// One aggregated presentation line (`amountMinor` in JSON).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatementLine {
    pub code: String,
    pub label: String,
    pub category: String,
    #[serde(rename = "amountMinor")]
    pub amount_minor: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquityComponent {
    #[serde(rename = "accountId")]
    pub account_id: String,
    pub code: String,
    pub name: String,
    #[serde(rename = "openingMinor")]
    pub opening_minor: i64,
    #[serde(rename = "ownerMovementsMinor")]
    pub owner_movements_minor: i64,
    #[serde(rename = "transferMinor")]
    pub transfer_minor: i64,
    #[serde(rename = "closingMinor")]
    pub closing_minor: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnclosedEquity {
    #[serde(rename = "openingMinor")]
    pub opening_minor: i64,
    #[serde(rename = "profitMinor")]
    pub profit_minor: i64,
    #[serde(rename = "transferMinor")]
    pub transfer_minor: i64,
    #[serde(rename = "closingMinor")]
    pub closing_minor: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EquitySet {
    #[serde(rename = "openingMinor")]
    pub opening_minor: i64,
    #[serde(rename = "ownerMovementsMinor")]
    pub owner_movements_minor: i64,
    #[serde(rename = "profitMinor")]
    pub profit_minor: i64,
    #[serde(rename = "closingMinor")]
    pub closing_minor: i64,
    pub components: Vec<EquityComponent>,
    pub unclosed: UnclosedEquity,
}

/// `StatementSet` of `domain/reporting.ts` (camelCase JSON keys).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatementSet {
    pub dates: StatementDates,
    pub position: Vec<StatementLine>,
    pub income: Vec<StatementLine>,
    #[serde(rename = "assetsMinor")]
    pub assets_minor: i64,
    #[serde(rename = "liabilitiesMinor")]
    pub liabilities_minor: i64,
    #[serde(rename = "equityMinor")]
    pub equity_minor: i64,
    #[serde(rename = "profitMinor")]
    pub profit_minor: i64,
    pub equity: EquitySet,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandardsSource {
    pub url: String,
    #[serde(rename = "effectiveFrom")]
    pub effective_from: String,
    #[serde(rename = "verifiedOn")]
    pub verified_on: String,
}

/// `StatementSnapshot` of `domain/reporting.ts`. Notes deserialize
/// with the snake-case keys TS writes (`going_concern` etc.);
/// all other camelCase keys match the TS `JSON.stringify` shape.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatementSnapshot {
    pub standard: String,
    pub certified: bool,
    pub company: String,
    pub chart: ChartRow,
    pub profile: ProfileRow,
    pub current: StatementSet,
    pub comparative: StatementSet,
    pub notes: StatementNotesInput,
    #[serde(rename = "sourceFingerprint")]
    pub source_fingerprint: String,
    #[serde(rename = "sourceRevision")]
    pub source_revision: i64,
    #[serde(rename = "standardsSource")]
    pub standards_source: StandardsSource,
}

/// Prepare result retained by the TS `collab_statement_package` commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct PreparedStatementResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub edition: i64,
    #[serde(rename = "sourceFingerprint")]
    pub source_fingerprint: String,
}

/// Decide result retained by the TS decision commit.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DecidedStatementResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub edition: i64,
    pub sha256: Option<String>,
}

fn leak(message: String) -> &'static str {
    Box::leak(message.into_boxed_str())
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// JS string length (UTF-16 code units), the unit Zod min/max measure.
fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn valid_date(value: &str) -> bool {
    value.chars().count() == 10
        && time::Date::parse(
            value,
            &time::macros::format_description!("[year]-[month]-[day]"),
        )
        .is_ok()
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
}

/// The shared TS `reason`: trimmed, 10..4000 UTF-16 units.
fn reason(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (10..=4000)
        .contains(&utf16_len(trimmed))
        .then(|| trimmed.to_owned())
}

/// Mirror `statementPackageSchema`: ISO dates, optional previous id
/// of at least 1 unit, 1..1000 presentation rows with a known line
/// code, five trimmed note reasons, trimmed reason. Duplicate
/// account ids and date ordering are application checks in TS
/// (after replay), not schema checks, so they stay out of here.
pub fn validate_statement_input(
    input: &StatementPackageInput,
) -> Result<PreparedStatementPackage, BusinessError> {
    let bad = || invalid("Review the statement package details.");
    if !valid_date(&input.start_date)
        || !valid_date(&input.end_date)
        || !valid_date(&input.comparative_start_date)
        || !valid_date(&input.comparative_end_date)
    {
        return Err(bad());
    }
    if let Some(previous) = &input.previous_package_id
        && utf16_len(previous) < 1 {
            return Err(bad());
        }
    if !(1..=1000).contains(&input.presentation.len()) {
        return Err(bad());
    }
    for row in &input.presentation {
        if utf16_len(&row.account_id) < 1 || presentation_def(&row.line).is_none() {
            return Err(bad());
        }
    }
    let notes = StatementNotesInput {
        basis: reason(&input.notes.basis).ok_or_else(bad)?,
        policies: reason(&input.notes.policies).ok_or_else(bad)?,
        going_concern: reason(&input.notes.going_concern).ok_or_else(bad)?,
        judgments: reason(&input.notes.judgments).ok_or_else(bad)?,
        disclosures: reason(&input.notes.disclosures).ok_or_else(bad)?,
    };
    Ok(PreparedStatementPackage {
        chart_id: input.chart_id.clone(),
        start_date: input.start_date.clone(),
        end_date: input.end_date.clone(),
        comparative_start_date: input.comparative_start_date.clone(),
        comparative_end_date: input.comparative_end_date.clone(),
        previous_package_id: input.previous_package_id.clone(),
        presentation: input.presentation.clone(),
        notes,
        reason: reason(&input.reason).ok_or_else(bad)?,
    })
}

/// Mirror `reportingDecisionSchema`: positive expected version and
/// a trimmed reason of 10..4000 UTF-16 units.
pub fn validate_reporting_decision(
    input: &ReportingDecisionInput,
) -> Result<PreparedReportingDecision, BusinessError> {
    let bad = || invalid("Review the statement decision.");
    let reason = reason(&input.reason).ok_or_else(bad)?;
    if input.expected_version < 1 {
        return Err(bad());
    }
    Ok(PreparedReportingDecision {
        expected_version: input.expected_version,
        reason,
    })
}

/// TS `amount`: safe-integer guard on every accumulated total.
fn amount(value: i64) -> Result<i64, BusinessError> {
    // i64 accumulation stands in for JS Number.isSafeInteger; the
    // checked adds below never silently wrap into the unsafe range
    // the TS check exists to reject.
    Ok(value).and_then(|value| {
        if value.abs() <= 9_007_199_254_740_991 {
            Ok(value)
        } else {
            Err(BusinessError::new(
                FailureKind::InvalidInput,
                "MONEY_OVERFLOW",
                "A financial statement exceeds supported integer precision.",
            ))
        }
    })
}

fn add_amount(total: i64, delta: i64) -> Result<i64, BusinessError> {
    amount(total.checked_add(delta).ok_or_else(|| {
        BusinessError::new(
            FailureKind::InvalidInput,
            "MONEY_OVERFLOW",
            "A financial statement exceeds supported integer precision.",
        )
    })?)
}

fn bump(
    rows: &mut Vec<StatementLine>,
    code: &str,
    category: &str,
    delta: i64,
) -> Result<(), BusinessError> {
    if let Some(row) = rows.iter_mut().find(|row| row.code == code) {
        row.amount_minor = add_amount(row.amount_minor, delta)?;
        return Ok(());
    }
    let def = presentation_def(code).expect("validated presentation code");
    rows.push(StatementLine {
        code: code.to_owned(),
        label: def.label.to_owned(),
        category: category.to_owned(),
        amount_minor: amount(delta)?,
    });
    Ok(())
}

const INCOME_CATEGORIES: &[&str] = &["revenue", "other_income", "expense", "other_expense"];

/// Faithful port of `createReportingPolicy().statement`
/// (`application/reporting.ts` via `domain/reporting.ts`).
/// Row order is first-seen account order (totals are code-ordered);
/// `retained_earnings` keeps its first-seen slot or appends last,
/// exactly like the TS `Map.set`.
pub fn statement(
    accounts: &[AccountRow],
    presentation: &[StatementPresentationInput],
    start: &str,
    end: &str,
) -> Result<StatementSet, BusinessError> {
    let mut position: Vec<StatementLine> = Vec::new();
    let mut income: Vec<StatementLine> = Vec::new();
    let mut components: Vec<EquityComponent> = Vec::new();
    let mut profit: i64 = 0;
    let mut unclosed: i64 = 0;
    let mut opening_unclosed: i64 = 0;
    for account in accounts {
        if INCOME_CATEGORIES.contains(&account.category.as_str()) {
            profit = add_amount(
                profit,
                account.income_minor.checked_neg().ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::InvalidInput,
                        "MONEY_OVERFLOW",
                        "A financial statement exceeds supported integer precision.",
                    )
                })?,
            )?;
            unclosed = add_amount(
                unclosed,
                account.balance_minor.checked_neg().ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::InvalidInput,
                        "MONEY_OVERFLOW",
                        "A financial statement exceeds supported integer precision.",
                    )
                })?,
            )?;
            opening_unclosed = add_amount(
                opening_unclosed,
                account.opening_minor.checked_neg().ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::InvalidInput,
                        "MONEY_OVERFLOW",
                        "A financial statement exceeds supported integer precision.",
                    )
                })?,
            )?;
        }
        let code = presentation
            .iter()
            .find(|row| row.account_id == account.id)
            .map(|row| row.line.as_str());
        let nonzero =
            account.balance_minor != 0 || account.opening_minor != 0 || account.income_minor != 0;
        if nonzero && code.is_none() {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "STATEMENT_PRESENTATION_REQUIRED",
                leak(format!(
                    "Classify {} · {} for the current and comparative statements.",
                    account.code, account.name
                )),
            ));
        }
        let Some(code) = code else { continue };
        let def = presentation_def(code).expect("validated presentation code");
        if def.category != account.category {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "STATEMENT_PRESENTATION_INVALID",
                leak(format!(
                    "The reporting line for {} · {} does not match its immutable account category.",
                    account.code, account.name
                )),
            ));
        }
        let positive: i64 =
            if ["asset", "expense", "other_expense"].contains(&account.category.as_str()) {
                1
            } else {
                -1
            };
        if def.statement == "position" {
            bump(
                &mut position,
                code,
                def.category,
                account.balance_minor * positive,
            )?;
        } else {
            bump(
                &mut income,
                code,
                def.category,
                account.income_minor * positive,
            )?;
        }
        if account.category == "equity" {
            components.push(EquityComponent {
                account_id: account.id.clone(),
                code: account.code.clone(),
                name: account.name.clone(),
                opening_minor: -account.opening_minor,
                owner_movements_minor: account.owner_movements_minor,
                transfer_minor: account.closing_transfer_minor,
                closing_minor: -account.balance_minor,
            });
        }
    }
    bump(&mut position, "retained_earnings", "equity", unclosed)?;
    let category_sum = |rows: &[StatementLine], category: &str| -> Result<i64, BusinessError> {
        let mut total: i64 = 0;
        for row in rows.iter().filter(|row| row.category == category) {
            total = add_amount(total, row.amount_minor)?;
        }
        amount(total)
    };
    let assets = category_sum(&position, "asset")?;
    let liabilities = category_sum(&position, "liability")?;
    let equity = category_sum(&position, "equity")?;
    if assets != liabilities + equity {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "STATEMENT_LEDGER_UNBALANCED",
            "Financial position does not reconcile to the posted ledger.",
        ));
    }
    let mut opening_equity = opening_unclosed;
    for component in &components {
        opening_equity = add_amount(opening_equity, component.opening_minor)?;
    }
    let mut owner_movements: i64 = 0;
    let mut transfer: i64 = 0;
    for component in &components {
        owner_movements = add_amount(owner_movements, component.owner_movements_minor)?;
        transfer = add_amount(transfer, component.transfer_minor)?;
    }
    if opening_equity + owner_movements + profit != equity
        || opening_unclosed + profit - transfer != unclosed
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "STATEMENT_EQUITY_UNRECONCILED",
            "Owner movements and current result do not reconcile to equity.",
        ));
    }
    Ok(StatementSet {
        dates: StatementDates {
            start: start.to_owned(),
            end: end.to_owned(),
        },
        position,
        income,
        assets_minor: assets,
        liabilities_minor: liabilities,
        equity_minor: equity,
        profit_minor: amount(profit)?,
        equity: EquitySet {
            opening_minor: opening_equity,
            owner_movements_minor: owner_movements,
            profit_minor: amount(profit)?,
            closing_minor: equity,
            components,
            unclosed: UnclosedEquity {
                opening_minor: opening_unclosed,
                profit_minor: amount(profit)?,
                transfer_minor: -transfer,
                closing_minor: unclosed,
            },
        },
    })
}

/// TS `minorToDecimal(value)` at scale 2.
pub fn minor_to_decimal(value: i64) -> String {
    let negative = value < 0;
    let absolute = (value as i128).unsigned_abs();
    format!(
        "{}{}.{:02}",
        if negative { "-" } else { "" },
        absolute / 100,
        absolute % 100
    )
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Faithful port of `statementHtml` (`domain/reporting.ts`):
/// byte-identical template, rows in `PRESENTATION` key order,
/// amounts via `minor_to_decimal`, every interpolated text escaped.
pub fn statement_html(snapshot: &StatementSnapshot, edition: i64) -> String {
    let number = minor_to_decimal;
    let table = |kind_position: bool| -> String {
        let current_rows = if kind_position {
            &snapshot.current.position
        } else {
            &snapshot.current.income
        };
        let comparison_rows = if kind_position {
            &snapshot.comparative.position
        } else {
            &snapshot.comparative.income
        };
        let mut rows = String::new();
        for def in PRESENTATION {
            let a = current_rows.iter().find(|row| row.code == def.code);
            let b = comparison_rows.iter().find(|row| row.code == def.code);
            if a.is_none() && b.is_none() {
                continue;
            }
            rows.push_str(&format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(def.label),
                number(a.map_or(0, |row| row.amount_minor)),
                number(b.map_or(0, |row| row.amount_minor)),
            ));
        }
        format!(
            "<table><thead><tr><th>Account presentation</th><th>{}</th><th>{}</th></tr></thead><tbody>{}</tbody></table>",
            escape(&snapshot.current.dates.end),
            escape(&snapshot.comparative.dates.end),
            rows
        )
    };
    let equity_row = |set: &StatementSet| -> String {
        format!(
            "<tr><td>{} to {}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
            escape(&set.dates.start),
            escape(&set.dates.end),
            number(set.equity.opening_minor),
            number(set.equity.owner_movements_minor),
            number(set.profit_minor),
            number(set.equity_minor),
        )
    };
    let mut components_html = String::new();
    for set in [&snapshot.current, &snapshot.comparative] {
        components_html.push_str(&format!(
            "<h3>{} · Equity components</h3><table><thead><tr><th>Component</th><th>Opening</th><th>Owner movements</th><th>Closing transfers</th><th>Closing</th></tr></thead><tbody>",
            escape(&set.dates.end)
        ));
        for row in &set.equity.components {
            components_html.push_str(&format!(
                "<tr><td>{} · {}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                escape(&row.code),
                escape(&row.name),
                number(row.opening_minor),
                number(row.owner_movements_minor),
                number(row.transfer_minor),
                number(row.closing_minor),
            ));
        }
        components_html.push_str(&format!(
            "<tr><td>Unclosed result</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr></tbody></table>",
            number(set.equity.unclosed.opening_minor),
            number(set.equity.unclosed.profit_minor),
            number(set.equity.unclosed.transfer_minor),
            number(set.equity.unclosed.closing_minor),
        ));
    }
    let mut notes_html = String::new();
    for (index, (key, title)) in NOTE_TITLES.iter().enumerate() {
        let text = match *key {
            "basis" => &snapshot.notes.basis,
            "policies" => &snapshot.notes.policies,
            "going_concern" => &snapshot.notes.going_concern,
            "judgments" => &snapshot.notes.judgments,
            _ => &snapshot.notes.disclosures,
        };
        notes_html.push_str(&format!(
            "<h3>{}. {}</h3><p>{}</p>",
            index + 1,
            escape(title),
            escape(text)
        ));
    }
    let current = &snapshot.current;
    let comparison = &snapshot.comparative;
    format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>{} · Financial statements edition {}</title><style>body{{font:15px/1.6 system-ui,sans-serif;color:#17202a;max-width:1000px;margin:48px auto;padding:0 24px}}h1,h2,h3{{line-height:1.2}}table{{width:100%;border-collapse:collapse;margin:20px 0}}th,td{{padding:10px;border-bottom:1px solid #cbd5e1;text-align:right}}th:first-child,td:first-child{{text-align:left}}small{{color:#475569}}p{{white-space:pre-wrap}}section{{break-inside:avoid}}a{{color:inherit}}@media print{{body{{margin:0;font-size:11pt}}h2{{break-after:avoid}}}}</style><body><h1>{}</h1><h2>Financial statements · Edition {}</h2><p>{} to {} · Comparative {} to {}<br>Ledger: {} · Functional currency: {}</p><small>Prepared under the Company's approved {} policies. Independent internal approval; certification: not claimed.</small><section><h2>Statement of financial position</h2>{}<p>Assets {} · Liabilities {} · Equity {}</p></section><section><h2>Income statement</h2>{}<p>Current profit or loss {} · Comparative {}</p></section><section><h2>Statement of changes in equity</h2><table><thead><tr><th>Reporting period</th><th>Opening equity</th><th>Owner movements</th><th>Profit or loss</th><th>Closing equity</th></tr></thead><tbody>{}{}</tbody></table>{}</section><section><h2>Notes to the financial statements</h2>{}</section><small>Source fingerprint: {}<br>Approved policy revision: {} / {}<br>Presentation basis: <a href=\"{}\">TFAC NPAEs</a> · effective {}</small></body></html>",
        escape(&snapshot.company),
        edition,
        escape(&snapshot.company),
        edition,
        escape(&current.dates.start),
        escape(&current.dates.end),
        escape(&comparison.dates.start),
        escape(&comparison.dates.end),
        escape(&snapshot.chart.name),
        escape(&snapshot.chart.base_currency),
        escape(&snapshot.standard),
        table(true),
        number(current.assets_minor),
        number(current.liabilities_minor),
        number(current.equity_minor),
        table(false),
        number(current.profit_minor),
        number(comparison.profit_minor),
        equity_row(current),
        equity_row(comparison),
        components_html,
        notes_html,
        escape(&snapshot.source_fingerprint),
        escape(&snapshot.profile.id),
        snapshot.profile.version,
        escape(&snapshot.standards_source.url),
        escape(&snapshot.standards_source.effective_from),
    )
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Canonical `presentation_json` bind: TS `JSON.stringify` of the
/// parsed presentation (schema key order `accountId`,`line`).
pub fn presentation_json(presentation: &[StatementPresentationInput]) -> String {
    let rows: Vec<String> = presentation
        .iter()
        .map(|row| {
            format!(
                "{{\"accountId\":{},\"line\":{}}}",
                json_string(&row.account_id),
                json_string(&row.line)
            )
        })
        .collect();
    format!("[{}]", rows.join(","))
}

/// Canonical `notes_json` bind: TS `JSON.stringify` of the parsed
/// notes (trimmed values, TS key order).
pub fn notes_json(notes: &StatementNotesInput) -> String {
    format!(
        "{{\"basis\":{},\"policies\":{},\"going_concern\":{},\"judgments\":{},\"disclosures\":{}}}",
        json_string(&notes.basis),
        json_string(&notes.policies),
        json_string(&notes.going_concern),
        json_string(&notes.judgments),
        json_string(&notes.disclosures),
    )
}

/// Canonical parsed-prepare JSON in TS schema key order (the byte
/// shape `JSON.stringify` hashes for replay).
pub fn statement_input_json(prepared: &PreparedStatementPackage) -> String {
    let previous = prepared
        .previous_package_id
        .as_deref()
        .map_or_else(String::new, |value| {
            format!(",\"previousPackageId\":{}", json_string(value))
        });
    format!(
        "{{\"chartId\":{},\"startDate\":{},\"endDate\":{},\"comparativeStartDate\":{},\"comparativeEndDate\":{}{},\"presentation\":{},\"notes\":{},\"reason\":{}}}",
        json_string(&prepared.chart_id),
        json_string(&prepared.start_date),
        json_string(&prepared.end_date),
        json_string(&prepared.comparative_start_date),
        json_string(&prepared.comparative_end_date),
        previous,
        presentation_json(&prepared.presentation),
        notes_json(&prepared.notes),
        json_string(&prepared.reason),
    )
}

/// Canonical parsed-decision JSON in TS schema key order.
pub fn decision_input_json(decision: &PreparedReportingDecision) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        decision.expected_version,
        json_string(&decision.reason),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, category: &str, balance: i64, income: i64) -> AccountRow {
        AccountRow {
            id: id.to_owned(),
            code: id.to_owned(),
            name: id.to_owned(),
            category: category.to_owned(),
            currency: "THB".to_owned(),
            status: "active".to_owned(),
            balance_minor: balance,
            opening_minor: 0,
            income_minor: income,
            owner_movements_minor: 0,
            closing_transfer_minor: 0,
        }
    }

    #[test]
    fn minor_decimal_sign_and_padding() {
        assert_eq!(minor_to_decimal(0), "0.00");
        assert_eq!(minor_to_decimal(5), "0.05");
        assert_eq!(minor_to_decimal(-12345), "-123.45");
        assert_eq!(minor_to_decimal(100), "1.00");
    }

    #[test]
    fn balanced_statement_reconciles() {
        // Cash asset 10000 debit balance; equity credit 10000
        // (balance_minor negative for credit-normal equity).
        let mut equity = account("a2", "equity", -10000, 0);
        equity.opening_minor = -10000;
        let accounts = vec![account("a1", "asset", 10000, 0), equity];
        let presentation = vec![
            StatementPresentationInput {
                account_id: "a1".to_owned(),
                line: "cash_equivalents".to_owned(),
            },
            StatementPresentationInput {
                account_id: "a2".to_owned(),
                line: "paid_in_capital".to_owned(),
            },
        ];
        let set = statement(&accounts, &presentation, "2026-01-01", "2026-12-31").unwrap();
        assert_eq!(set.assets_minor, 10000);
        assert_eq!(set.equity_minor, 10000);
        assert_eq!(set.profit_minor, 0);
    }

    #[test]
    fn unclassified_nonzero_account_fails() {
        let accounts = vec![account("a1", "asset", 100, 0)];
        let error = statement(&accounts, &[], "2026-01-01", "2026-12-31").unwrap_err();
        assert_eq!(error.code, "STATEMENT_PRESENTATION_REQUIRED");
    }

    #[test]
    fn reason_trim_and_bounds() {
        let mut input = ReportingDecisionInput {
            expected_version: 1,
            reason: " 0123456789 ".to_owned(),
        };
        let prepared = validate_reporting_decision(&input).unwrap();
        assert_eq!(prepared.reason, "0123456789");
        input.reason = "short".to_owned();
        assert!(validate_reporting_decision(&input).is_err());
    }
}
