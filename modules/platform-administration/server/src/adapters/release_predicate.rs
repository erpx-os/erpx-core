//! Rust port of the retained TypeScript `release-predicate.ts` string
//! generators used by the PMS scheduled-feature dispatch.
//!
//! `accepted_release_predicate` is byte-identical to
//! `acceptedReleasePredicate(companyExpression, scope)`: `FALSE` for an
//! `unbuilt` artifact, otherwise the commented EXISTS guard over the
//! latest unrevoked acceptance for the scope. The production scope adds
//! the exactly-one-active-branch and THB-currency clauses; the legal
//! scope intentionally does not. SQL heads are rendered through the
//! owner read-head contract (`platform_read_head`), and every owner
//! projection below is copied byte-exact from the owning module's
//! TypeScript platform-owner-projection source. The currency wrapper,
//! accepted predicate and required-gate templates (r23) live once in
//! the Rust-owned `release-predicate-sources.json` contract bound
//! below; the retained TypeScript generator fills the same templates,
//! so the byte-carrying template text has a single owner.
//!
//! This module only renders strings. It executes nothing and grants
//! nothing; callers keep their own binds, locks and transactions.

use crate::adapters::platform_read_head::{
    render_projection_from_head, render_row_head, render_select_one_from_where,
};
use std::sync::OnceLock;

/// Native-owned release-predicate template contract (r23): the currency
/// wrapper, accepted-release predicate and required-gate templates formerly
/// inlined in the TypeScript generator.
pub const RELEASE_PREDICATE_SOURCES_JSON: &str = include_str!("release-predicate-sources.json");

/// Parsed r23 template contract.
#[derive(serde::Deserialize)]
pub struct ReleasePredicateTemplates {
    #[serde(rename = "currencyPredicate")]
    pub currency_predicate: String,
    #[serde(rename = "acceptedPredicate")]
    pub accepted_predicate: String,
    #[serde(rename = "requiredGate")]
    pub required_gate: String,
}

static RELEASE_PREDICATE_TEMPLATES: OnceLock<ReleasePredicateTemplates> = OnceLock::new();

/// The frozen r23 template contract, parsed once.
pub fn release_predicate_templates() -> &'static ReleasePredicateTemplates {
    RELEASE_PREDICATE_TEMPLATES.get_or_init(|| {
        serde_json::from_str(RELEASE_PREDICATE_SOURCES_JSON).expect(
            "platform administration release predicate template contract must be valid JSON",
        )
    })
}

/// Frozen THB-currency wrapper template.
pub fn currency_predicate_template() -> &'static str {
    &release_predicate_templates().currency_predicate
}

/// Frozen accepted-release predicate template.
pub fn accepted_predicate_template() -> &'static str {
    &release_predicate_templates().accepted_predicate
}

/// Frozen required-gate predicate template.
pub fn required_gate_template() -> &'static str {
    &release_predicate_templates().required_gate
}

/// Substitute owner-controlled fragments into one frozen r23 template.
/// Every token must be present; fragments are inserted literally.
fn fill_template(template: &str, replacements: &[(&str, &str)]) -> String {
    let mut rendered = template.to_owned();
    for (name, value) in replacements {
        let token = format!("{{{name}}}");
        assert!(
            rendered.contains(&token),
            "release predicate template missing {token}"
        );
        rendered = rendered.replace(&token, value);
    }
    rendered
}

/// Release scope versions from `platform/catalogue/src/production-scope.ts`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReleaseScopeVersion {
    Production,
    Legal,
}

impl ReleaseScopeVersion {
    pub fn version(&self) -> &'static str {
        match self {
            Self::Production => "thai-hotel-v1-crm-analytics",
            Self::Legal => "legal-th-operations-v1",
        }
    }

    /// `(id, permission)` criteria in retained order, from
    /// `criteriaForScope(scope)` in production-scope.ts. A drift test
    /// pins these against the validated release catalogue resources.
    pub fn criteria(&self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Production => PRODUCTION_CRITERIA,
            Self::Legal => LEGAL_CRITERIA,
        }
    }

    /// `(id, label, owner, permission)` criteria in retained order, from
    /// `criteriaForScope(scope)` in production-scope.ts. The release
    /// status payload spreads the full criterion object, so the GET
    /// assembly needs the label and owner the `(id, permission)` table
    /// does not carry.
    pub fn criterion_details(&self) -> &'static [(&'static str, &'static str, &'static str, &'static str)] {
        match self {
            Self::Production => PRODUCTION_CRITERION_DETAILS,
            Self::Legal => LEGAL_CRITERION_DETAILS,
        }
    }
}

const PRODUCTION_CRITERIA: &[(&str, &str)] = &[
    ("documentation", "organization.manage"),
    ("hotel", "pms.approve"),
    ("crm_analytics", "commerce.approve"),
    ("marketing_analytics", "records.write"),
    ("restaurant", "pos.approve"),
    ("procurement", "organization.manage"),
    ("hr", "people.manage"),
    ("thai_payroll", "payroll.approve"),
    ("ai", "organization.manage"),
    ("money_access", "finance.approve"),
    ("release", "organization.manage"),
    ("operations", "organization.manage"),
    ("hotel_signoff", "pms.approve"),
    ("payroll_signoff", "payroll.approve"),
    ("finance_signoff", "finance.approve"),
];

const LEGAL_CRITERIA: &[(&str, &str)] = &[
    ("legal_workflows", "legal.manage"),
    ("legal_content", "legal.manage"),
    ("legal_access", "organization.manage"),
    ("legal_documents", "legal.manage"),
    ("legal_ai", "legal.manage"),
    ("legal_release", "organization.manage"),
    ("legal_operations", "organization.manage"),
];

/// `(id, label, owner, permission)` mirroring `releaseCriteria` in
/// `platform/catalogue/src/production-scope.ts` field for field.
const PRODUCTION_CRITERION_DETAILS: &[(&str, &str, &str, &str)] = &[
    ("documentation", "Current plan, contracts, links and evidence checksums", "Engineering", "organization.manage"),
    ("hotel", "Staff booking through Night Audit, corrections and checkout", "Hotel manager", "pms.approve"),
    ("crm_analytics", "Reviewed identities, lead to confirmed Sales or PMS outcome, posted net revenue, repeat business and scoped CRM reports", "Sales / Hotel manager", "commerce.approve"),
    ("marketing_analytics", "Form intake, campaign/source evidence, first and last touch, explicit posted costs and scoped Marketing reports", "Marketing / Finance", "records.write"),
    ("restaurant", "Kitchen, stock, verified tenders, room charge, refunds and shift close", "Restaurant manager / Finance", "pos.approve"),
    ("procurement", "Request, RFQ, PO, partial receipt, invoice match and supplier reconciliation", "Purchasing / Finance", "organization.manage"),
    ("hr", "Employment, reporting manager, access, roster, time, leave, OT and payroll handoff", "HR", "people.manage"),
    ("thai_payroll", "Independent Thai statutory expected results for every agreed employee group", "Thai payroll specialist", "payroll.approve"),
    ("ai", "Human-confirmed purchase drafts and source-linked day-close assistance, including provider failure", "AI / Source owners", "organization.manage"),
    ("money_access", "Independent approval, stale/repeated commands, revoked access and cross-company denial", "Finance / IT", "finance.approve"),
    ("release", "Lint, typecheck, integration, migration upgrade and production browser acceptance", "Engineering / QA", "organization.manage"),
    ("operations", "Off-machine restore (RPO 1h / RTO 4h), rollback and failed-job alerts", "Operations / IT", "organization.manage"),
    ("hotel_signoff", "Real hotel configuration and two consecutive reconciled day closes", "Hotel manager", "pms.approve"),
    ("payroll_signoff", "HR and Payroll sign-off after one independently reconciled full payroll cycle", "HR / Payroll", "payroll.approve"),
    ("finance_signoff", "Finance sign-off on accounting, settlement and external filing controls", "Finance", "finance.approve"),
];

/// `(id, label, owner, permission)` mirroring `legalReleaseCriteria` in
/// `platform/catalogue/src/production-scope.ts` field for field.
const LEGAL_CRITERION_DETAILS: &[(&str, &str, &str, &str)] = &[
    ("legal_workflows", "Scoped Legal UAT journeys, independent review and executed copies", "Legal owner / QA", "legal.manage"),
    ("legal_content", "Named legal specialist accepts rules, templates, applicability and Company policy", "Thai legal specialist", "legal.manage"),
    ("legal_access", "Current assignments, confidential membership and cross-Company denial", "IT / Legal reviewer", "organization.manage"),
    ("legal_documents", "Quarantine, scanner, OCR, provenance, private files and legal holds", "IT / Legal reviewer", "legal.manage"),
    ("legal_ai", "Company provider policy, citation evaluation, insufficient evidence and provider failure", "Legal specialist / AI owner", "legal.manage"),
    ("legal_release", "Lint, typecheck, migration upgrade and isolated production browser acceptance", "Engineering / QA", "organization.manage"),
    ("legal_operations", "Jobs, email, off-machine restore (RPO 1h / RTO 4h), rollback and alerts", "Operations / IT", "organization.manage"),
];

/// `releaseRevisionTable(scope)` from the TS generator.
pub fn release_revision_table(scope: ReleaseScopeVersion) -> &'static str {
    match scope {
        ReleaseScopeVersion::Legal => "company_legal_release_revisions",
        ReleaseScopeVersion::Production => "company_release_revisions",
    }
}

/// Compiled release artifact version (`release-artifact.json`
/// `softwareVersion`), read once from the same catalogue file the TS
/// generator imports; `unbuilt` when absent or unreadable.
pub(crate) fn current_artifact_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<serde_json::Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

/// `acceptedReleasePredicate(companyExpression)` with the default
/// production scope and the compiled artifact version.
pub fn accepted_release_predicate(company_expression: &str) -> String {
    accepted_release_predicate_with_artifact(
        company_expression,
        ReleaseScopeVersion::Production,
        current_artifact_version(),
    )
}

/// `acceptedReleasePredicate(companyExpression, scope)` with the
/// compiled artifact version.
pub fn accepted_release_predicate_for_scope(
    company_expression: &str,
    scope: ReleaseScopeVersion,
) -> String {
    accepted_release_predicate_with_artifact(
        company_expression,
        scope,
        current_artifact_version(),
    )
}

/// Explicit-artifact core of `acceptedReleasePredicate`. The compiled
/// artifact is substituted literally (single-quoted, `'` doubled),
/// exactly as the TS `literal` helper does.
pub fn accepted_release_predicate_with_artifact(
    company_expression: &str,
    scope: ReleaseScopeVersion,
    artifact: &str,
) -> String {
    if artifact == "unbuilt" {
        return "FALSE".to_owned();
    }
    let criteria = scope
        .criteria()
        .iter()
        .map(|(id, permission)| format!("({},{})", literal(id), literal(permission)))
        .collect::<Vec<_>>()
        .join(",");
    let branch_currency = if scope == ReleaseScopeVersion::Production {
        format!(
            "AND ({})=1 AND {}",
            active_branch_count_sql(
                "release.company_id",
                ActiveBranchCountOptions {
                    qualifier: Some("branch"),
                    count_alias: None,
                },
            ),
            release_currency_predicate("release.company_id")
        )
    } else {
        String::new()
    };
    let scope_literal = literal(scope.version());
    let software_literal = literal(artifact);
    let latest = latest_release_id_sql("release.company_id", "release.scope_version");
    let required_gate = fill_template(
        required_gate_template(),
        &[("assignmentsProjection", ASSIGNMENTS_COMPACT)],
    );
    let derived = derived_source_exists_sql(
        &format!("VALUES {criteria}"),
        "AS required(id,permission)",
        &required_gate,
    );
    fill_template(
        accepted_predicate_template(),
        &[
            ("revisionTable", release_revision_table(scope)),
            ("setupProjection", COMPANY_BUSINESS_ACCEPTANCE),
            ("companyExpression", company_expression),
            ("scopeLiteral", scope_literal.as_str()),
            ("softwareLiteral", software_literal.as_str()),
            ("latestReleaseId", latest.as_str()),
            ("branchCurrency", branch_currency.as_str()),
            ("requiredGate", derived.as_str()),
        ],
    )
}

/// `releaseTableExistsSql(from, where)` from the TS generator.
pub fn release_table_exists_sql(from: &str, predicate: &str) -> String {
    release_table_exists_sql_with_gap(from, predicate, " ")
}

/// `releaseTableExistsSql(from, where, gap)` with the caller's exact
/// separator (the PMS feature-release guard passes a newline gap).
pub fn release_table_exists_sql_with_gap(from: &str, predicate: &str, gap: &str) -> String {
    format!(
        "EXISTS({})",
        render_select_one_from_where(from, predicate, gap)
    )
}

/// `releaseAcceptanceExistsSql(where)`: the single acceptance-table
/// EXISTS guard shared by the version, latest and attachment-owner
/// checks (attachments-finance-facts `versionGuard`).
pub fn release_acceptance_exists_sql(predicate: &str) -> String {
    release_table_exists_sql("company_release_acceptances", predicate)
}

/// The finance-attachment owner version guard of
/// `attachments-finance-facts.ts`: target `company_release_acceptance`
/// exists at `(id, company_id, version)`; binds stay with the caller
/// as `(targetId, companyId, version)`.
pub fn release_acceptance_version_guard_sql() -> String {
    release_acceptance_exists_sql("id=? AND company_id=? AND version=?")
}

/// `derivedSourceExistsSql(source, alias, predicate)`.
pub fn derived_source_exists_sql(source: &str, alias: &str, predicate: &str) -> String {
    render_select_one_from_where(&format!("({source}) {alias}"), predicate, " ")
}

/// `releaseAcceptanceRowSql(columns, predicate, suffix, table)` with
/// the TS defaults (`suffix=""`, acceptance table).
pub fn release_acceptance_row_sql(
    columns: &str,
    predicate: &str,
    suffix: &str,
    table: &str,
) -> String {
    render_row_head(columns, predicate, suffix, table)
}

/// `releaseRevisionReadSql(scope, suffix)`: the row head over the
/// scope revision table.
pub fn release_revision_read_sql(scope: ReleaseScopeVersion, suffix: &str) -> String {
    release_acceptance_row_sql("revision", "company_id=?", suffix, release_revision_table(scope))
}

/// `latestReleaseRowSql(columns, idPredicate)`.
pub fn latest_release_row_sql(columns: &str, id_predicate: &str) -> String {
    release_acceptance_row_sql(
        columns,
        &format!("company_id=? {id_predicate}"),
        " ORDER BY created_at DESC,id DESC LIMIT 1",
        "company_release_acceptances",
    )
}

/// `latestReleaseIdSql(companyExpression, scopeExpression)`.
pub fn latest_release_id_sql(company_expression: &str, scope_expression: &str) -> String {
    format!(
        "({})",
        release_acceptance_row_sql(
            "latest.id",
            &format!(
                "latest.company_id={company_expression} AND latest.scope_version={scope_expression}"
            ),
            " ORDER BY latest.created_at DESC,latest.id DESC LIMIT 1",
            "company_release_acceptances latest",
        )
    )
}

/// Options of TS `activeBranchCountSql(companyExpression, options)`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ActiveBranchCountOptions<'a> {
    pub qualifier: Option<&'a str>,
    pub count_alias: Option<&'a str>,
}

/// `activeBranchCountSql(companyExpression, options)`: the
/// exactly-one-active-branch count subquery. Default alias is
/// `organization_nodes`; a qualifier renames both alias and columns.
pub fn active_branch_count_sql(
    company_expression: &str,
    options: ActiveBranchCountOptions<'_>,
) -> String {
    let qualifier = options.qualifier.unwrap_or_default();
    let prefix = if qualifier.is_empty() {
        String::new()
    } else {
        format!("{qualifier}.")
    };
    let count = match options.count_alias {
        Some(alias) => format!("count(*) {alias}"),
        None => "count(*)".to_owned(),
    };
    let alias = if qualifier.is_empty() {
        "organization_nodes"
    } else {
        qualifier
    };
    projection_source_head_sql(
        &count,
        ORGANIZATION_NODES,
        alias,
        &format!(
            "{prefix}company_id={company_expression} AND {prefix}kind='branch' AND {prefix}status='active'"
        ),
    )
}

/// Options of TS `businessAcceptanceSetupSql(companyExpression, options)`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BusinessAcceptanceSetupOptions<'a> {
    pub columns: Option<&'a str>,
    pub accepted_version: Option<&'a str>,
}

/// `businessAcceptanceSetupSql(companyExpression, options)`: the
/// Company setup projection read (default columns `1`, optional
/// accepted-status/version suffix).
pub fn business_acceptance_setup_sql(
    company_expression: &str,
    options: BusinessAcceptanceSetupOptions<'_>,
) -> String {
    let suffix = match options.accepted_version {
        Some(version) => format!(" AND status='accepted' AND version={version}"),
        None => String::new(),
    };
    projection_source_head_sql(
        options.columns.unwrap_or("1"),
        COMPANY_BUSINESS_ACCEPTANCE,
        "company_business_acceptance",
        &format!("company_id={company_expression}{suffix}"),
    )
}

fn projection_source_head_sql(columns: &str, projection: &str, alias: &str, predicate: &str) -> String {
    render_projection_from_head(columns, projection, alias, predicate)
}

fn thb_currency_probe_sql(source: &str, condition: &str) -> String {
    projection_source_head_sql(
        "1",
        source,
        "c",
        &format!("c.company_id=scope_company.id AND {condition}"),
    )
}

/// `releaseCurrencyPredicate(companyExpression)`.
pub fn release_currency_predicate(company_expression: &str) -> String {
    let finance_probe = thb_currency_probe_sql(FINANCE_CHARTS, "c.base_currency<>'THB'");
    let commerce_probe = thb_currency_probe_sql(COMMERCE_SETTINGS, "c.currency<>'THB'");
    let pos_probe = thb_currency_probe_sql(POS_SETTINGS, "c.currency<>'THB'");
    let pms_probe = thb_currency_probe_sql(
        PMS_PROPERTIES,
        "c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB'",
    );
    let people_probe = thb_currency_probe_sql(
        HR_PAY_GROUPS,
        "c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB')",
    );
    fill_template(
        currency_predicate_template(),
        &[
            ("financeProbe", finance_probe.as_str()),
            ("commerceProbe", commerce_probe.as_str()),
            ("posProbe", pos_probe.as_str()),
            ("pmsProbe", pms_probe.as_str()),
            ("peopleProbe", people_probe.as_str()),
            ("companyExpression", company_expression),
        ],
    )
}

fn literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

// Owner projections copied byte-exact from each owner's TS
// platform-owner-projection-sources (see module docs).
const COMPANY_BUSINESS_ACCEPTANCE: &str =
    "SELECT \"company_id\",\"status\",\"version\" FROM company_business_acceptance";
const ORGANIZATION_NODES: &str = "SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes";
const ASSIGNMENTS_COMPACT: &str = "SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments";
const FINANCE_CHARTS: &str = "SELECT \"id\",\"company_id\",\"name\",\"base_currency\",\"accounting_basis\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM finance_charts";
const COMMERCE_SETTINGS: &str = "SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings";
const POS_SETTINGS: &str = "SELECT \"company_id\",\"currency\" FROM pos_settings";
const PMS_PROPERTIES: &str = "SELECT \"id\",\"company_id\",\"branch_id\",\"name\",\"business_date\",\"state\",\"config_json\",\"version\",\"created_by\",\"updated_at\" FROM pms_properties";
const HR_PAY_GROUPS: &str = "SELECT \"id\",\"company_id\",\"name\",\"country_code\",\"currency\",\"frequency\",\"timezone\",\"calendar_json\",\"status\",\"created_by\",\"created_at\",\"updated_at\",\"overtime_multiplier_bps\",\"proration_method\",\"schedule_enabled\",\"pay_delay_days\",\"schedule_anchor_date\",\"schedule_version\" FROM hr_pay_groups";

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    const BUILT: &str =
        "release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[test]
    fn unbuilt_artifact_is_false_for_both_scopes() {
        assert_eq!(
            accepted_release_predicate_with_artifact(
                "f.company_id",
                ReleaseScopeVersion::Production,
                "unbuilt"
            ),
            "FALSE"
        );
        assert_eq!(
            accepted_release_predicate_with_artifact(
                "f.company_id",
                ReleaseScopeVersion::Legal,
                "unbuilt"
            ),
            "FALSE"
        );
        // The compiled artifact in this checkout is unbuilt, so the
        // TS-named wrappers render the same FALSE arm.
        assert_eq!(current_artifact_version(), "unbuilt");
        assert_eq!(accepted_release_predicate("f.company_id"), "FALSE");
        assert_eq!(
            accepted_release_predicate_for_scope(
                "f.company_id",
                ReleaseScopeVersion::Legal
            ),
            "FALSE"
        );
    }

    #[test]
    fn built_predicates_are_byte_identical_to_typescript() {
        // Hashes/lengths of the strings rendered by the retained TS
        // `acceptedReleasePredicate('f.company_id'[,'legal-th-operations-v1'])`
        // with artifact `release-<64 a>` (oracle generated 2026-12-10).
        let prod = accepted_release_predicate_with_artifact(
            "f.company_id",
            ReleaseScopeVersion::Production,
            BUILT,
        );
        assert_eq!(prod.len(), 4245);
        assert_eq!(
            sha(&prod),
            "c6483cbd7f813ef4fc1bf374c1b72e29576a329b7be31aeca1c2477b07bf90b7"
        );
        assert!(prod.contains("JOIN company_release_revisions revision"));
        assert!(prod.contains("AND (SELECT count(*) FROM"));
        assert!(prod.contains("scope_company)"));

        let legal = accepted_release_predicate_with_artifact(
            "f.company_id",
            ReleaseScopeVersion::Legal,
            BUILT,
        );
        assert_eq!(legal.len(), 2208);
        assert_eq!(
            sha(&legal),
            "63629e29b3ec01913a2ee43bbd85aa50209c59e33df1df1103ddc64b059bcd7d"
        );
        assert!(legal.contains("JOIN company_legal_release_revisions revision"));
        // Legal scope carries no branch-count/currency clauses; the
        // retained blank conditional line stays byte-exact.
        assert!(!legal.contains("organization_nodes"));
        assert!(!legal.contains("scope_company"));
        assert!(legal.contains("LIMIT 1)\n    \n    AND NOT EXISTS"));
    }

    #[test]
    fn criteria_match_the_validated_release_catalogues() {
        let prod = crate::adapters::production_release::current_production_release_catalogue()
            .unwrap();
        let prod_criteria: Vec<(&str, &str)> = prod
            .criteria()
            .iter()
            .map(|c| (c.id.as_str(), c.permission.as_str()))
            .collect();
        assert_eq!(prod_criteria.as_slice(), ReleaseScopeVersion::Production.criteria());
        assert_eq!(prod.scope_version(), ReleaseScopeVersion::Production.version());
        // The detailed tables carry the same ids/permissions in order;
        // labels and owners mirror production-scope.ts verbatim.
        for scope in [ReleaseScopeVersion::Production, ReleaseScopeVersion::Legal] {
            let details: Vec<(&str, &str)> = scope
                .criterion_details()
                .iter()
                .map(|(id, _, _, permission)| (*id, *permission))
                .collect();
            assert_eq!(details.as_slice(), scope.criteria());
            assert!(scope
                .criterion_details()
                .iter()
                .all(|(_, label, owner, _)| !label.is_empty() && !owner.is_empty()));
        }
        assert_eq!(ReleaseScopeVersion::Production.criterion_details().len(), 15);
        assert_eq!(ReleaseScopeVersion::Legal.criterion_details().len(), 7);
        assert_eq!(
            ReleaseScopeVersion::Production.criterion_details()[1],
            ("hotel", "Staff booking through Night Audit, corrections and checkout", "Hotel manager", "pms.approve")
        );

        let legal = crate::adapters::legal_release::current_legal_release_catalogue().unwrap();
        let legal_criteria: Vec<(&str, &str)> = legal
            .criteria()
            .iter()
            .map(|c| (c.id.as_str(), c.permission.as_str()))
            .collect();
        assert_eq!(legal_criteria.as_slice(), ReleaseScopeVersion::Legal.criteria());
        assert_eq!(legal.scope_version(), ReleaseScopeVersion::Legal.version());
    }

    #[test]
    fn literals_escape_single_quotes_like_typescript() {
        let rendered = accepted_release_predicate_with_artifact(
            "f.company_id",
            ReleaseScopeVersion::Legal,
            "o'brien",
        );
        assert!(rendered.contains("release.software_version='o''brien'"));
        assert_eq!(release_revision_table(ReleaseScopeVersion::Legal), "company_legal_release_revisions");
        assert_eq!(release_revision_table(ReleaseScopeVersion::Production), "company_release_revisions");
    }

    #[test]
    fn generators_are_byte_identical_to_typescript() {
        // Oracle hashes/lengths from the retained TS generators rendered
        // 2026-12-11 over the frozen read-head contract.
        let guard = release_acceptance_version_guard_sql();
        assert_eq!(guard.len(), 91);
        assert_eq!(
            sha(&guard),
            "fde374f27683a8bad1f37e77e79da57ef3a05b31f52ce4f0f443b15531bff1d6"
        );
        assert_eq!(release_acceptance_exists_sql("id=? AND company_id=? AND version=?"), guard);

        let revision = release_revision_read_sql(ReleaseScopeVersion::Production, "");
        assert_eq!(revision, "SELECT revision FROM company_release_revisions WHERE company_id=?");
        assert_eq!(
            sha(&revision),
            "9f5d714fa5d12f33e63c1944be307c245d7f63f365c6592607d638006308d535"
        );
        assert_eq!(
            release_revision_read_sql(ReleaseScopeVersion::Legal, " /*probe*/"),
            "SELECT revision FROM company_legal_release_revisions WHERE company_id=? /*probe*/"
        );

        let active_default = active_branch_count_sql("?", ActiveBranchCountOptions::default());
        assert_eq!(active_default.len(), 230);
        assert_eq!(
            sha(&active_default),
            "e46c250bef3d514a9259d1ac230a6226f214e030c16d183c91a850cb402db25e"
        );
        let active_qualified = active_branch_count_sql(
            "release.company_id",
            ActiveBranchCountOptions { qualifier: Some("branch"), count_alias: None },
        );
        assert_eq!(active_qualified.len(), 256);
        assert_eq!(
            sha(&active_qualified),
            "941818271f235a274393911220fdd458f7b4dd8f4d02c5ce4403a17060543ade"
        );
        let active_alias = active_branch_count_sql(
            "?",
            ActiveBranchCountOptions { qualifier: None, count_alias: Some("n") },
        );
        assert_eq!(active_alias.len(), 232);
        assert_eq!(
            sha(&active_alias),
            "0a97af7a0a6229dfb63a7db3ecc6fa95b836690f3986ed1d7238a12d70614e37"
        );

        let biz = business_acceptance_setup_sql("?", BusinessAcceptanceSetupOptions::default());
        assert_eq!(biz.len(), 134);
        assert_eq!(
            sha(&biz),
            "cc4a2624216749b270aed4a501aa5a1ea42ab5c9775cfa02d9fc212c646a1689"
        );
        let biz_accepted = business_acceptance_setup_sql(
            "?",
            BusinessAcceptanceSetupOptions { columns: None, accepted_version: Some("?") },
        );
        assert_eq!(biz_accepted.len(), 170);
        assert_eq!(
            sha(&biz_accepted),
            "ea7245f3cd1a9d182bdbbf54b407b6827dc4d660b1b2889ff0768f7110c92ce0"
        );
        let biz_cols = business_acceptance_setup_sql(
            "c.id",
            BusinessAcceptanceSetupOptions {
                columns: Some("status,version"),
                accepted_version: Some("3"),
            },
        );
        assert_eq!(biz_cols.len(), 186);
        assert_eq!(
            sha(&biz_cols),
            "22957e516700a0782275a1643a6b8b6918c23f80a397573ba2bdeefb53c942c7"
        );

        let latest = latest_release_id_sql("?", "?");
        assert_eq!(latest.len(), 166);
        assert_eq!(
            sha(&latest),
            "099f18d97a6dd957438d0b19f9eb58bb8b092de9d7cafe500023c251dcfdeaee"
        );
        let latest_row = latest_release_row_sql("id,name", "id=?");
        assert_eq!(latest_row.len(), 112);
        assert_eq!(
            sha(&latest_row),
            "27e7beb4a8cf349ae2415644bb07b297b2b0ac23c5f810ba1a1dfbd59227a5f2"
        );
        let derived = derived_source_exists_sql("VALUES (1)", "AS required(id,permission)", "x=1");
        assert_eq!(derived.len(), 63);
        assert_eq!(
            sha(&derived),
            "52802043fa82e20cc2c4248fd88aa7c6f5b990215bd997d20a04c14f59e47f41"
        );

        // Table-exists default gap is a single space; the newline gap
        // used by the PMS guard renders verbatim.
        assert_eq!(
            release_table_exists_sql("t", "x=?"),
            "EXISTS(SELECT 1 FROM t WHERE x=?)"
        );
        assert_eq!(
            release_table_exists_sql_with_gap("t", "x=?", "\n  "),
            "EXISTS(SELECT 1 FROM t\n  WHERE x=?)"
        );
        assert!(release_currency_predicate("release.company_id").contains("scope_company"));
    }

    #[test]
    fn r23_templates_are_the_single_owner_and_typescript_carries_none() {
        assert_eq!(
            sha(RELEASE_PREDICATE_SOURCES_JSON),
            "543299dcaba06988e4c13c09e51fe93dd5fe432a526939b701589fd6047b2195"
        );
        assert_eq!(currency_predicate_template().len(), 231);
        assert_eq!(currency_predicate_template().matches("SELECT ").count(), 2);
        assert_eq!(accepted_predicate_template().len(), 597);
        assert_eq!(accepted_predicate_template().matches("SELECT ").count(), 1);
        assert_eq!(required_gate_template().len(), 842);
        assert_eq!(required_gate_template().matches("SELECT ").count(), 1);
        for token in [
            "{financeProbe}",
            "{commerceProbe}",
            "{posProbe}",
            "{pmsProbe}",
            "{peopleProbe}",
            "{companyExpression}",
        ] {
            assert!(currency_predicate_template().contains(token), "{token}");
        }
        for token in [
            "{revisionTable}",
            "{setupProjection}",
            "{scopeLiteral}",
            "{softwareLiteral}",
            "{latestReleaseId}",
            "{branchCurrency}",
            "{requiredGate}",
        ] {
            assert!(accepted_predicate_template().contains(token), "{token}");
        }
        assert!(required_gate_template().contains("{assignmentsProjection}"));
        for template in [
            currency_predicate_template(),
            accepted_predicate_template(),
            required_gate_template(),
        ] {
            assert!(!template.contains("INSERT INTO"), "{template}");
            assert!(!template.contains("DELETE FROM"), "{template}");
            assert!(!template.contains("LOCK TABLE"), "{template}");
            assert!(!template.contains("FOR UPDATE"), "{template}");
            assert!(!template.contains("FOR SHARE"), "{template}");
        }
        let typescript = include_str!("release-predicate.ts");
        assert!(!typescript.contains("SELECT "));
        assert!(typescript.contains("release-predicate-sources.json"));
        assert!(typescript.contains("predicateTemplates.currencyPredicate"));
        assert!(typescript.contains("predicateTemplates.acceptedPredicate"));
        assert!(typescript.contains("predicateTemplates.requiredGate"));
    }
}
