//! PostgreSQL facts for the business-readiness read.
//!
//! `PgBusinessReadinessFacts` binds the wave-1 `BusinessReadinessFacts` port
//! to the Holding write pool, mirroring the retained TypeScript adapter
//! (`adapters/business-readiness.ts`): `prepare` is the no-op closure (the
//! pool composition supplies is the resolved `holdingResources` write unit),
//! Company authority is the Operations `companyAuthority` read (identity
//! kind `pc_staff_company_authority`, default role `organization.manage`),
//! Company acceptance is the Organization `companyBusinessAcceptance` read
//! (setup readiness checks, current record and events), and release
//! acceptance is the platform-administration `companyReleaseStatus` read for
//! the production scope (with the legal scope selected only when the latest
//! row itself carries it, exactly as the retained application re-derives the
//! scope from the row).
//!
//! Cross-owner statements are the owning crates' public registry texts,
//! executed here on the caller connection: Organization kinds
//! `acceptance_read_company|branches|ceo|current|events` (organization_owner_write),
//! Operations lane-28 acceptance level count, people-payroll kind
//! `people_payroll_rd_company_acceptance_incomplete_placement`, identity kind
//! `pc_staff_company_authority`, and the platform-administration
//! release-acceptance renderers (`revision_sql`, `setup_sql`, `branches_sql`,
//! `currency_sql`, `row_sql`, `latest_sql`, `reviews_sql` with their
//! `platform_read_head` templates and owner projections). Those crates all
//! depend on this crate for `DatabasePool`, so importing their adapters here
//! would cycle; the registry SQL is therefore carried byte-exact (pinned by
//! SHA-256 in the tests below, against the owners' own pins) and executed on
//! the caller's connection. No owner adapter is imported.
use crate::application::business_readiness::{
    BusinessReadinessFacts, CompanyAcceptanceFact, ReadinessFuture, ReleaseAcceptanceFact,
};
use crate::domain::business_readiness::ReadinessActor;
use crate::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{Arguments, PgConnection, Row};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BUSINESS_READINESS_FACTS_UNAVAILABLE",
        "The business-readiness facts are unavailable.",
    )
}

/// The retained Organization `requireCompanyScope` fence error.
fn workspace_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_AUTHORITY_REQUIRED",
        "Open the Company workspace to review Company acceptance.",
    )
}

fn now_millis() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(i64::MAX)
}

/// Identity kind `pc_staff_company_authority`: the active holding-scope
/// assignment read behind Operations `companyAuthority` (binds: assignment,
/// company, permission, now, now).
pub const AUTHORITY_SQL: &str = concat!(
    "SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND iam_role_allows(role,company_id,$3)",
    " AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    "\n    AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    " AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    " AND valid_from<=$4 AND valid_until>$5 LIMIT 1",
);
/// Organization kind `acceptance_read_company` (binds: company, company).
pub const COMPANY_SQL: &str = "SELECT id,display_name,status FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='company'";
/// Organization kind `acceptance_read_branches` (binds: company).
pub const BRANCHES_SQL: &str = "SELECT count(*) count FROM organization_nodes WHERE company_id=$1 AND kind='branch' AND status='active'";
/// Operations lane-28 acceptance level count (binds: company).
pub const LEVELS_SQL: &str = concat!(
    "SELECT count(*)::bigint active_count FROM (SELECT ",
    "\"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\"",
    " FROM staff_levels) staff_levels WHERE company_id=$1 AND active=1 AND level_number BETWEEN 1 AND 6",
);
/// Organization kind `acceptance_read_ceo` (binds: company).
pub const CEO_SQL: &str = "SELECT count(*) count FROM organization_positions WHERE company_id=$1 AND active=1 AND is_ceo=1";
/// Organization kind `acceptance_read_current` (binds: company).
pub const CURRENT_SQL: &str = "SELECT * FROM company_business_acceptance WHERE company_id=$1";
/// Organization kind `acceptance_read_events` (binds: company).
pub const EVENTS_SQL: &str = "SELECT id,action,actor_id,version,reason,created_at FROM company_business_acceptance_events WHERE company_id=$1 ORDER BY version,created_at,id";
/// People-payroll kind `people_payroll_rd_company_acceptance_incomplete_placement`
/// (binds: company); cross-owner placement count, read-only.
pub const PLACEMENT_SQL: &str = concat!(
    "SELECT count(*) count FROM hr_engagements e",
    " JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id",
    " LEFT JOIN (SELECT \"id\",\"company_id\",\"code\",\"name\",\"rank\",\"active\",\"version\",\"created_at\",\"updated_at\",\"level_number\" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id",
    " WHERE e.company_id=$1 AND e.status='active' AND p.status='active'",
    " AND (l.id IS NULL OR l.active!=1 OR e.position_id IS NULL)",
);

// --- Platform-administration release-acceptance registry ---------------------
// Owner projection heads, copied byte-exact from the PA registry
// (`native_release_acceptance_read/postgres.rs`, `release_predicate.rs`).
const CBA_PROJECTION: &str =
    "SELECT \"company_id\",\"status\",\"version\" FROM company_business_acceptance";
const ORG_NODES_PROJECTION: &str = "SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes";
const ASSIGNMENTS_PROJECTION: &str = "SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments";
const FINANCE_CHARTS_PROJECTION: &str = "SELECT \"id\",\"company_id\",\"name\",\"base_currency\",\"accounting_basis\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM finance_charts";
const COMMERCE_SETTINGS_PROJECTION: &str = "SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings";
const POS_SETTINGS_PROJECTION: &str = "SELECT \"company_id\",\"currency\" FROM pos_settings";
const PMS_PROPERTIES_PROJECTION: &str = "SELECT \"id\",\"company_id\",\"branch_id\",\"name\",\"business_date\",\"state\",\"config_json\",\"version\",\"created_by\",\"updated_at\" FROM pms_properties";
const HR_PAY_GROUPS_PROJECTION: &str = "SELECT \"id\",\"company_id\",\"name\",\"country_code\",\"currency\",\"frequency\",\"timezone\",\"calendar_json\",\"status\",\"created_by\",\"created_at\",\"updated_at\",\"overtime_multiplier_bps\",\"proration_method\",\"schedule_enabled\",\"pay_delay_days\",\"schedule_anchor_date\",\"schedule_version\" FROM hr_pay_groups";
/// PA `release-predicate-sources.json` currency template, byte-exact.
const CURRENCY_TEMPLATE: &str = "(SELECT NOT EXISTS({financeProbe})\n    AND NOT EXISTS({commerceProbe})\n    AND NOT EXISTS({posProbe})\n    AND NOT EXISTS({pmsProbe})\n    AND NOT EXISTS({peopleProbe})\n    FROM (SELECT {companyExpression}::text AS id) scope_company)";
const REVIEWS_PREDICATE: &str = "a.id=g.assignment_id\n     AND a.company_id=g.company_id AND a.user_id=g.reviewer_id AND a.scope_kind='holding'\n     AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n     AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n     AND iam_role_allows(a.role,a.company_id,g.permission)\n     AND NOT iam_same_person(g.reviewer_id,?,g.company_id)";

/// One release criterion: `(id, label, owner, permission)` from
/// `platform/catalogue/src/production-scope.ts`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Criterion {
    pub id: &'static str,
    pub label: &'static str,
    pub owner: &'static str,
    pub permission: &'static str,
}

/// Release scopes from the catalogue `production-scope.ts` versions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReleaseScope {
    Production,
    Legal,
}

impl ReleaseScope {
    pub fn version(&self) -> &'static str {
        match self {
            Self::Production => "thai-hotel-v1-crm-analytics",
            Self::Legal => "legal-th-operations-v1",
        }
    }

    pub fn revision_table(&self) -> &'static str {
        match self {
            Self::Production => "company_release_revisions",
            Self::Legal => "company_legal_release_revisions",
        }
    }

    pub fn criteria(&self) -> &'static [Criterion] {
        match self {
            Self::Production => PRODUCTION_CRITERIA,
            Self::Legal => LEGAL_CRITERIA,
        }
    }
}

/// `scopeVersionSchema.parse` in the retained application: only the two
/// catalogue versions are admitted.
pub fn parse_scope(value: &str) -> Option<ReleaseScope> {
    match value {
        "thai-hotel-v1-crm-analytics" => Some(ReleaseScope::Production),
        "legal-th-operations-v1" => Some(ReleaseScope::Legal),
        _ => None,
    }
}

const PRODUCTION_CRITERIA: &[Criterion] = &[
    Criterion {
        id: "documentation",
        label: "Current plan, contracts, links and evidence checksums",
        owner: "Engineering",
        permission: "organization.manage",
    },
    Criterion {
        id: "hotel",
        label: "Staff booking through Night Audit, corrections and checkout",
        owner: "Hotel manager",
        permission: "pms.approve",
    },
    Criterion {
        id: "crm_analytics",
        label: "Reviewed identities, lead to confirmed Sales or PMS outcome, posted net revenue, repeat business and scoped CRM reports",
        owner: "Sales / Hotel manager",
        permission: "commerce.approve",
    },
    Criterion {
        id: "marketing_analytics",
        label: "Form intake, campaign/source evidence, first and last touch, explicit posted costs and scoped Marketing reports",
        owner: "Marketing / Finance",
        permission: "records.write",
    },
    Criterion {
        id: "restaurant",
        label: "Kitchen, stock, verified tenders, room charge, refunds and shift close",
        owner: "Restaurant manager / Finance",
        permission: "pos.approve",
    },
    Criterion {
        id: "procurement",
        label: "Request, RFQ, PO, partial receipt, invoice match and supplier reconciliation",
        owner: "Purchasing / Finance",
        permission: "organization.manage",
    },
    Criterion {
        id: "hr",
        label: "Employment, reporting manager, access, roster, time, leave, OT and payroll handoff",
        owner: "HR",
        permission: "people.manage",
    },
    Criterion {
        id: "thai_payroll",
        label: "Independent Thai statutory expected results for every agreed employee group",
        owner: "Thai payroll specialist",
        permission: "payroll.approve",
    },
    Criterion {
        id: "ai",
        label: "Human-confirmed purchase drafts and source-linked day-close assistance, including provider failure",
        owner: "AI / Source owners",
        permission: "organization.manage",
    },
    Criterion {
        id: "money_access",
        label: "Independent approval, stale/repeated commands, revoked access and cross-company denial",
        owner: "Finance / IT",
        permission: "finance.approve",
    },
    Criterion {
        id: "release",
        label: "Lint, typecheck, integration, migration upgrade and production browser acceptance",
        owner: "Engineering / QA",
        permission: "organization.manage",
    },
    Criterion {
        id: "operations",
        label: "Off-machine restore (RPO 1h / RTO 4h), rollback and failed-job alerts",
        owner: "Operations / IT",
        permission: "organization.manage",
    },
    Criterion {
        id: "hotel_signoff",
        label: "Real hotel configuration and two consecutive reconciled day closes",
        owner: "Hotel manager",
        permission: "pms.approve",
    },
    Criterion {
        id: "payroll_signoff",
        label: "HR and Payroll sign-off after one independently reconciled full payroll cycle",
        owner: "HR / Payroll",
        permission: "payroll.approve",
    },
    Criterion {
        id: "finance_signoff",
        label: "Finance sign-off on accounting, settlement and external filing controls",
        owner: "Finance",
        permission: "finance.approve",
    },
];

const LEGAL_CRITERIA: &[Criterion] = &[
    Criterion {
        id: "legal_workflows",
        label: "Scoped Legal UAT journeys, independent review and executed copies",
        owner: "Legal owner / QA",
        permission: "legal.manage",
    },
    Criterion {
        id: "legal_content",
        label: "Named legal specialist accepts rules, templates, applicability and Company policy",
        owner: "Thai legal specialist",
        permission: "legal.manage",
    },
    Criterion {
        id: "legal_access",
        label: "Current assignments, confidential membership and cross-Company denial",
        owner: "IT / Legal reviewer",
        permission: "organization.manage",
    },
    Criterion {
        id: "legal_documents",
        label: "Quarantine, scanner, OCR, provenance, private files and legal holds",
        owner: "IT / Legal reviewer",
        permission: "legal.manage",
    },
    Criterion {
        id: "legal_ai",
        label: "Company provider policy, citation evaluation, insufficient evidence and provider failure",
        owner: "Legal specialist / AI owner",
        permission: "legal.manage",
    },
    Criterion {
        id: "legal_release",
        label: "Lint, typecheck, migration upgrade and isolated production browser acceptance",
        owner: "Engineering / QA",
        permission: "organization.manage",
    },
    Criterion {
        id: "legal_operations",
        label: "Jobs, email, off-machine restore (RPO 1h / RTO 4h), rollback and alerts",
        owner: "Operations / IT",
        permission: "organization.manage",
    },
];

fn row_head(columns: &str, predicate: &str, suffix: &str, table: &str) -> String {
    format!("SELECT {columns} FROM {table} WHERE {predicate}{suffix}")
}

fn projection_from_head(columns: &str, projection: &str, alias: &str, predicate: &str) -> String {
    format!("SELECT {columns} FROM ({projection}) {alias} WHERE {predicate}")
}

fn select_one_from_where(from: &str, predicate: &str, gap: &str) -> String {
    format!("SELECT 1 FROM {from}{gap}WHERE {predicate}")
}

/// Render each `?` bind as `$1`, `$2`, … in order (PA `bind_sql`).
pub fn bind_sql(rendered: &str) -> String {
    let mut bound = String::with_capacity(rendered.len() + 8);
    let mut index = 0usize;
    for ch in rendered.chars() {
        if ch == '?' {
            index += 1;
            bound.push('$');
            bound.push_str(&index.to_string());
        } else {
            bound.push(ch);
        }
    }
    bound
}

fn thb_probe(source: &str, condition: &str) -> String {
    projection_from_head(
        "1",
        source,
        "c",
        &format!("c.company_id=scope_company.id AND {condition}"),
    )
}

/// `releaseCurrencyPredicate(companyExpression)` from the PA registry.
pub fn currency_predicate(company_expression: &str) -> String {
    CURRENCY_TEMPLATE
        .replace(
            "{financeProbe}",
            &thb_probe(FINANCE_CHARTS_PROJECTION, "c.base_currency<>'THB'"),
        )
        .replace(
            "{commerceProbe}",
            &thb_probe(COMMERCE_SETTINGS_PROJECTION, "c.currency<>'THB'"),
        )
        .replace(
            "{posProbe}",
            &thb_probe(POS_SETTINGS_PROJECTION, "c.currency<>'THB'"),
        )
        .replace(
            "{pmsProbe}",
            &thb_probe(
                PMS_PROPERTIES_PROJECTION,
                "c.config_json::jsonb->>'currency' IS DISTINCT FROM 'THB'",
            ),
        )
        .replace(
            "{peopleProbe}",
            &thb_probe(
                HR_PAY_GROUPS_PROJECTION,
                "c.status='active' AND (c.country_code<>'TH' OR c.currency<>'THB')",
            ),
        )
        .replace("{companyExpression}", company_expression)
}

/// PA `revision_sql(scope)` (`?` form; binds: company).
pub fn revision_sql(scope: ReleaseScope) -> String {
    row_head("revision", "company_id=?", "", scope.revision_table())
}

/// PA `setup_sql()` (binds: company).
pub fn setup_sql() -> String {
    projection_from_head(
        "version,status",
        CBA_PROJECTION,
        "company_business_acceptance",
        "company_id=?",
    )
}

/// PA `branches_sql()` (binds: company).
pub fn branches_sql() -> String {
    projection_from_head(
        "count(*) count",
        ORG_NODES_PROJECTION,
        "organization_nodes",
        "company_id=? AND kind='branch' AND status='active'",
    )
}

/// PA `currency_sql()` (binds: company).
pub fn currency_sql() -> String {
    format!("SELECT {} AS compatible", currency_predicate("?"))
}

/// PA `row_sql(false)`: latest row for the scope (binds: company, scope).
pub fn row_sql() -> String {
    row_head(
        "*",
        "company_id=? AND scope_version=?",
        " ORDER BY created_at DESC,id DESC LIMIT 1",
        "company_release_acceptances",
    )
}

/// PA `latest_sql()` (binds: company, scope).
pub fn latest_sql() -> String {
    row_head(
        "id",
        "company_id=? AND scope_version=?",
        " ORDER BY created_at DESC,id DESC LIMIT 1",
        "company_release_acceptances",
    )
}

/// PA `reviews_sql()` (binds, in order: requested_by, company, release).
pub fn reviews_sql() -> String {
    let derived = select_one_from_where(
        &format!("({ASSIGNMENTS_PROJECTION}) a"),
        REVIEWS_PREDICATE,
        " ",
    );
    format!(
        "SELECT g.*,EXISTS({derived}) authority_current\n     FROM company_release_gate_reviews g WHERE g.company_id=? AND g.release_id=?"
    )
}

/// Compiled release artifact version (`release-artifact.json`
/// `softwareVersion`), `unbuilt` when absent or unreadable — the same
/// catalogue file the retained TypeScript application imports.
pub fn software_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<Value>(include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../catalogue/src/release-artifact.json"
            )))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

// --- Company setup acceptance facts and payload ------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct CompanyRowRec {
    pub display_name: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AcceptanceRowRec {
    pub status: String,
    pub version: i64,
    pub requested_by: String,
    pub reviewed_by: Option<String>,
    pub reason: String,
    pub review_reason: Option<String>,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EventRowRec {
    pub id: String,
    pub action: String,
    pub actor_id: String,
    pub version: i64,
    pub reason: String,
    pub created_at: i64,
}

/// Every fact the retained `companyBusinessAcceptance` read derives from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompanyFactsRec {
    pub company: Option<CompanyRowRec>,
    pub branches: i64,
    pub levels: i64,
    pub ceo: i64,
    pub incomplete: i64,
    pub current: Option<AcceptanceRowRec>,
    pub events: Vec<EventRowRec>,
}

/// Field-for-field successor of the retained `readChecks` projection.
pub fn company_checks(facts: &CompanyFactsRec) -> Vec<Value> {
    let branches = facts.branches;
    let levels = facts.levels;
    let ceo = facts.ceo;
    let incomplete = facts.incomplete;
    let (company_ready, company_detail) = match &facts.company {
        Some(row) => (row.status == "active", row.display_name.clone()),
        None => (false, "Company record is unavailable.".to_owned()),
    };
    let check = |id: &str, label: &str, ready: bool, owner: &str, detail: String| json!({"id": id, "label": label, "ready": ready, "owner": owner, "detail": detail});
    vec![
        check(
            "company-active",
            "Company identity is active",
            company_ready,
            "Company administrator",
            company_detail,
        ),
        check(
            "branch-ready",
            "At least one active branch",
            branches > 0,
            "Company administrator",
            if branches > 0 {
                format!("{branches} active branch(es)")
            } else {
                "Create and approve the first branch.".into()
            },
        ),
        check(
            "levels-ready",
            "Six numbered staff levels",
            levels == 6,
            "Company HR administrator",
            if levels == 6 {
                "Levels 1–6 are installed.".into()
            } else {
                "Install all six numbered levels.".into()
            },
        ),
        check(
            "ceo-ready",
            "Active CEO position",
            ceo == 1,
            "People administrator",
            if ceo == 1 {
                "One active CEO position is configured.".into()
            } else {
                "Create exactly one active CEO position.".into()
            },
        ),
        check(
            "staff-ready",
            "Active staff have an organization placement",
            incomplete == 0,
            "People manager",
            if incomplete == 0 {
                "All active staff have a level and position.".into()
            } else {
                format!("{incomplete} active staff record(s) need a level or position.")
            },
        ),
    ]
}

/// The complete retained `companyBusinessAcceptance(actor)` payload and its
/// status. Authority itself is the caller's earlier port read; the retained
/// read's internal authority re-check is memoized there, so it is not
/// repeated here.
pub fn company_payload(actor: &ReadinessActor, facts: &CompanyFactsRec) -> (String, Value) {
    let checks = company_checks(facts);
    let blockers: Vec<Value> = checks
        .iter()
        .filter(|check| check["ready"] != json!(true))
        .map(|check| check["detail"].clone())
        .collect();
    let current = facts.current.as_ref();
    let independent = current.is_some_and(|row| !actor.same_person(&row.requested_by));
    let can_review = current.is_some_and(|row| {
        row.status == "submitted" && independent && actor.has_organization_manage()
    });
    let can_submit = checks.iter().all(|check| check["ready"] == json!(true))
        && current
            .is_none_or(|row| matches!(row.status.as_str(), "draft" | "rejected" | "revoked"));
    let can_revoke =
        current.is_some_and(|row| row.status == "accepted" && actor.same_person(&row.requested_by));
    let status = current
        .map(|row| row.status.clone())
        .unwrap_or_else(|| "draft".to_owned());
    let events: Vec<Value> = facts
        .events
        .iter()
        .map(|row| {
            json!({
                "id": row.id, "action": row.action, "actor_id": row.actor_id,
                "version": row.version, "reason": row.reason, "created_at": row.created_at,
            })
        })
        .collect();
    let value = json!({
        "companyId": actor.company_id,
        "status": status,
        "version": current.map(|row| row.version).unwrap_or(0),
        "checks": checks,
        "blockers": blockers,
        "canSubmit": can_submit,
        "canReview": can_review,
        "canRevoke": can_revoke,
        "requestedBy": current.map(|row| json!(row.requested_by)),
        "reviewedBy": current.and_then(|row| row.reviewed_by.clone()).map(|v| json!(v)),
        "reason": current.map(|row| json!(row.reason)),
        "reviewReason": current.and_then(|row| row.review_reason.clone()).map(|v| json!(v)),
        "updatedAt": current.map(|row| json!(row.updated_at)),
        "events": events,
    });
    (
        current
            .map(|row| row.status.clone())
            .unwrap_or_else(|| "draft".to_owned()),
        value,
    )
}

// --- Release acceptance facts and payload ------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseRowRec {
    pub id: String,
    pub scope_version: String,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub evidence_sha256: String,
    pub evidence_json: String,
    pub requested_by: String,
    pub version: i64,
    pub revoked_at: Option<i64>,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewRowRec {
    pub criterion_id: String,
    pub state: String,
    pub reviewer_id: String,
    pub reason: String,
    pub reviewed_at: i64,
    pub authority_current: bool,
}

/// The PA `inputFacts` result: optional revision/setup rows plus the two
/// always-present count/probe facts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReleaseInputFactsRec {
    pub revision: Option<i64>,
    pub setup: Option<(i64, String)>,
    pub branches: i64,
    pub currency_compatible: bool,
}

/// `currentReleaseInputs(scope)` from the retained application.
#[derive(Clone, Debug, PartialEq)]
pub struct ReleaseInputsRec {
    pub scope_version: &'static str,
    pub software_version: String,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub setup_accepted: bool,
    pub establishment_count: i64,
    pub currency_compatible: bool,
}

pub fn release_inputs(
    scope: ReleaseScope,
    facts: &ReleaseInputFactsRec,
    software_version: &str,
) -> ReleaseInputsRec {
    ReleaseInputsRec {
        scope_version: scope.version(),
        software_version: software_version.to_owned(),
        configuration_revision: facts.revision.unwrap_or(0),
        setup_version: facts
            .setup
            .as_ref()
            .map(|(version, _)| *version)
            .unwrap_or(0),
        setup_accepted: facts
            .setup
            .as_ref()
            .is_some_and(|(_, status)| status == "accepted"),
        establishment_count: facts.branches,
        currency_compatible: scope == ReleaseScope::Legal || facts.currency_compatible,
    }
}

fn inputs_json(inputs: &ReleaseInputsRec) -> Value {
    json!({
        "scopeVersion": inputs.scope_version,
        "softwareVersion": inputs.software_version,
        "configurationRevision": inputs.configuration_revision,
        "setupVersion": inputs.setup_version,
        "setupAccepted": inputs.setup_accepted,
        "establishmentCount": inputs.establishment_count,
        "currencyCompatible": inputs.currency_compatible,
    })
}

/// `inputBlockers(row, inputs)` from the retained domain read, in order.
pub fn input_blockers(row: &ReleaseRowRec, inputs: &ReleaseInputsRec) -> Vec<String> {
    let mut blockers = Vec::new();
    if row.revoked_at.is_some_and(|value| value != 0) {
        blockers.push("Release acceptance was revoked.".to_owned());
    }
    if inputs.software_version == "unbuilt" {
        blockers
            .push("Use an isolated production release build for release acceptance.".to_owned());
    }
    if row.scope_version != inputs.scope_version {
        blockers.push("The release scope changed.".to_owned());
    }
    if row.software_version != inputs.software_version {
        blockers.push("The software build changed.".to_owned());
    }
    if row.configuration_revision != inputs.configuration_revision {
        blockers.push("Material Company configuration changed.".to_owned());
    }
    if !inputs.setup_accepted || row.setup_version != inputs.setup_version {
        blockers.push("Company setup needs current independent acceptance.".to_owned());
    }
    if inputs.scope_version == ReleaseScope::Production.version() && inputs.establishment_count != 1
    {
        blockers.push("This release requires exactly one active establishment.".to_owned());
    }
    if !inputs.currency_compatible {
        blockers.push("Company settings must use THB and Thai payroll jurisdiction.".to_owned());
    }
    blockers
}

fn gate_json(criterion: &Criterion, review: Option<&ReviewRowRec>) -> Value {
    let state = match review {
        Some(row) if row.authority_current => row.state.as_str(),
        _ => "pending",
    };
    json!({
        "id": criterion.id,
        "label": criterion.label,
        "owner": criterion.owner,
        "permission": criterion.permission,
        "state": state,
        "reviewerId": review.map(|row| json!(row.reviewer_id)),
        "reason": review.map(|row| json!(row.reason)),
        "reviewedAt": review.map(|row| json!(row.reviewed_at)),
    })
}

/// The retained `companyReleaseStatus(undefined, production)` payload and its
/// effective state. `latest_id` is the row itself on this path, exactly as
/// the retained application resolves it without a release id.
pub fn release_payload(
    row: Option<&ReleaseRowRec>,
    latest_id: Option<&str>,
    reviews: &[ReviewRowRec],
    inputs: &ReleaseInputsRec,
    scope: ReleaseScope,
) -> Result<(String, Value), BusinessError> {
    let criteria = scope.criteria();
    if let Some(row) = row {
        let gates: Vec<Value> = criteria
            .iter()
            .map(|criterion| {
                gate_json(
                    criterion,
                    reviews
                        .iter()
                        .find(|entry| entry.criterion_id == criterion.id),
                )
            })
            .collect();
        let mut blockers: Vec<Value> = Vec::new();
        if latest_id != Some(row.id.as_str()) {
            blockers.push(json!("A newer release superseded this acceptance."));
        }
        blockers.extend(
            input_blockers(row, inputs)
                .into_iter()
                .map(|text| json!(text)),
        );
        blockers.extend(
            gates
                .iter()
                .filter(|gate| gate["state"] != json!("passed"))
                .map(|gate| {
                    json!(format!(
                        "{}: independent acceptance pending.",
                        gate["label"].as_str().unwrap_or_default()
                    ))
                }),
        );
        let evidence: Value =
            serde_json::from_str(&row.evidence_json).map_err(|_| unavailable())?;
        let state = if blockers.is_empty() {
            "passed"
        } else {
            "pending"
        };
        let value = json!({
            "state": state,
            "inputs": inputs_json(inputs),
            "release": {
                "id": row.id,
                "version": row.version,
                "requestedBy": row.requested_by,
                "reason": row.reason,
                "scopeVersion": row.scope_version,
                "softwareVersion": row.software_version,
                "configurationRevision": row.configuration_revision,
                "setupVersion": row.setup_version,
                "evidenceSha256": row.evidence_sha256,
                "evidence": evidence,
                "revokedAt": row.revoked_at,
                "createdAt": row.created_at,
            },
            "gates": gates,
            "blockers": blockers,
        });
        return Ok((state.to_owned(), value));
    }
    let gates: Vec<Value> = criteria
        .iter()
        .map(|criterion| gate_json(criterion, None))
        .collect();
    let mut blockers: Vec<Value> = vec![json!(
        "No release has been submitted for independent review."
    )];
    if inputs.software_version == "unbuilt" {
        blockers.push(json!(
            "Use an isolated production release build for release acceptance."
        ));
    }
    if !inputs.setup_accepted {
        blockers.push(json!("Company setup needs current independent acceptance."));
    }
    if scope == ReleaseScope::Production && inputs.establishment_count != 1 {
        blockers.push(json!(
            "This release requires exactly one active establishment."
        ));
    }
    if !inputs.currency_compatible {
        blockers.push(json!(
            "Company settings must use THB and Thai payroll jurisdiction."
        ));
    }
    let value = json!({
        "state": "pending",
        "inputs": inputs_json(inputs),
        "release": Value::Null,
        "gates": gates,
        "blockers": blockers,
    });
    Ok(("pending".to_owned(), value))
}

// --- PostgreSQL facts port implementation ------------------------------------

fn str_args(values: &[&str]) -> Result<sqlx::postgres::PgArguments, BusinessError> {
    let mut args = sqlx::postgres::PgArguments::default();
    for value in values {
        args.add((*value).to_owned()).map_err(|_| unavailable())?;
    }
    Ok(args)
}

fn text(row: &sqlx::postgres::PgRow, name: &str) -> Result<String, BusinessError> {
    row.try_get(name).map_err(|_| unavailable())
}

fn int(row: &sqlx::postgres::PgRow, name: &str) -> Result<i64, BusinessError> {
    row.try_get(name).map_err(|_| unavailable())
}

fn prepare_ok(holding_id: &str) -> bool {
    !holding_id.is_empty()
}

/// Holding-write facts reader. The pool is the resolved Holding write unit
/// (the retained adapter's `holdingResources(holdingId).write`); every owner
/// read runs on that caller connection.
#[derive(Clone)]
pub struct PgBusinessReadinessFacts {
    pool: DatabasePool,
}

impl PgBusinessReadinessFacts {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &DatabasePool {
        &self.pool
    }

    async fn company_facts(
        connection: &mut PgConnection,
        company: &str,
    ) -> Result<CompanyFactsRec, BusinessError> {
        let company_row = sqlx::query(COMPANY_SQL)
            .bind(company)
            .bind(company)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        let company_rec = company_row
            .map(|row| -> Result<CompanyRowRec, BusinessError> {
                Ok(CompanyRowRec {
                    display_name: text(&row, "display_name")?,
                    status: text(&row, "status")?,
                })
            })
            .transpose()?;
        let branches: i64 = sqlx::query_scalar(BRANCHES_SQL)
            .bind(company)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        let levels: i64 = sqlx::query_scalar(LEVELS_SQL)
            .bind(company)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        let ceo: i64 = sqlx::query_scalar(CEO_SQL)
            .bind(company)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        let incomplete: i64 = sqlx::query_scalar(PLACEMENT_SQL)
            .bind(company)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        let current_row = sqlx::query(CURRENT_SQL)
            .bind(company)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        let current = current_row
            .map(|row| -> Result<AcceptanceRowRec, BusinessError> {
                Ok(AcceptanceRowRec {
                    status: text(&row, "status")?,
                    version: int(&row, "version")?,
                    requested_by: text(&row, "requested_by")?,
                    reviewed_by: row.try_get("reviewed_by").map_err(|_| unavailable())?,
                    reason: text(&row, "reason")?,
                    review_reason: row.try_get("review_reason").map_err(|_| unavailable())?,
                    updated_at: int(&row, "updated_at")?,
                })
            })
            .transpose()?;
        let event_rows = sqlx::query(EVENTS_SQL)
            .bind(company)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        let mut events = Vec::with_capacity(event_rows.len());
        for row in &event_rows {
            events.push(EventRowRec {
                id: text(row, "id")?,
                action: text(row, "action")?,
                actor_id: text(row, "actor_id")?,
                version: int(row, "version")?,
                reason: text(row, "reason")?,
                created_at: int(row, "created_at")?,
            });
        }
        Ok(CompanyFactsRec {
            company: company_rec,
            branches,
            levels,
            ceo,
            incomplete,
            current,
            events,
        })
    }

    async fn release_facts(
        connection: &mut PgConnection,
        company: &str,
        scope: ReleaseScope,
    ) -> Result<ReleaseInputFactsRec, BusinessError> {
        let revision_row = sqlx::query_with(
            sqlx::AssertSqlSafe(bind_sql(&revision_sql(scope))),
            str_args(&[company])?,
        )
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        let revision = revision_row
            .as_ref()
            .map(|row| int(row, "revision"))
            .transpose()?;
        let setup_row = sqlx::query_with(
            sqlx::AssertSqlSafe(bind_sql(&setup_sql())),
            str_args(&[company])?,
        )
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        let setup = setup_row
            .as_ref()
            .map(|row| -> Result<(i64, String), BusinessError> {
                Ok((int(row, "version")?, text(row, "status")?))
            })
            .transpose()?;
        let branches_row = sqlx::query_with(
            sqlx::AssertSqlSafe(bind_sql(&branches_sql())),
            str_args(&[company])?,
        )
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        let currency_row = sqlx::query_with(
            sqlx::AssertSqlSafe(bind_sql(&currency_sql())),
            str_args(&[company])?,
        )
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        let compatible: bool = currency_row
            .try_get("compatible")
            .map_err(|_| unavailable())?;
        Ok(ReleaseInputFactsRec {
            revision,
            setup,
            branches: int(&branches_row, "count")?,
            currency_compatible: compatible,
        })
    }
}

fn release_row(row: &sqlx::postgres::PgRow) -> Result<ReleaseRowRec, BusinessError> {
    Ok(ReleaseRowRec {
        id: text(row, "id")?,
        scope_version: text(row, "scope_version")?,
        software_version: text(row, "software_version")?,
        configuration_revision: int(row, "configuration_revision")?,
        setup_version: int(row, "setup_version")?,
        evidence_sha256: text(row, "evidence_sha256")?,
        evidence_json: text(row, "evidence_json")?,
        requested_by: text(row, "requested_by")?,
        version: int(row, "version")?,
        revoked_at: row.try_get("revoked_at").map_err(|_| unavailable())?,
        reason: text(row, "reason")?,
        created_at: int(row, "created_at")?,
    })
}

impl BusinessReadinessFacts for PgBusinessReadinessFacts {
    fn prepare<'a>(&'a self, holding_id: &'a str) -> ReadinessFuture<'a, ()> {
        Box::pin(async move {
            // The retained TS `prepare` closure is empty: the write unit is
            // resolved before the application runs. The pool here is that
            // resolved unit; only an unbound holding id fails closed.
            if prepare_ok(holding_id) {
                Ok(())
            } else {
                Err(unavailable())
            }
        })
    }

    fn company_authority<'a>(&'a self, actor: &'a ReadinessActor) -> ReadinessFuture<'a, bool> {
        Box::pin(async move {
            let now = now_millis();
            let found: Option<i32> = sqlx::query_scalar(AUTHORITY_SQL)
                .bind(&actor.assignment_id)
                .bind(&actor.company_id)
                .bind("organization.manage")
                .bind(now)
                .bind(now)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(found.is_some())
        })
    }

    fn company_acceptance<'a>(
        &'a self,
        actor: &'a ReadinessActor,
    ) -> ReadinessFuture<'a, CompanyAcceptanceFact> {
        Box::pin(async move {
            if !actor.company_scope() || !actor.company_workspace() {
                return Err(workspace_required());
            }
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            let facts = Self::company_facts(&mut *connection, &actor.company_id).await?;
            let (status, value) = company_payload(actor, &facts);
            Ok(CompanyAcceptanceFact { status, value })
        })
    }

    fn release_acceptance<'a>(
        &'a self,
        company_id: &'a str,
    ) -> ReadinessFuture<'a, ReleaseAcceptanceFact> {
        Box::pin(async move {
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            let row_found = sqlx::query_with(
                sqlx::AssertSqlSafe(bind_sql(&row_sql())),
                str_args(&[company_id, ReleaseScope::Production.version()])?,
            )
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            let row = row_found.as_ref().map(release_row).transpose()?;
            let scope = match &row {
                Some(row) => parse_scope(&row.scope_version).ok_or_else(unavailable)?,
                None => ReleaseScope::Production,
            };
            let facts = Self::release_facts(&mut *connection, company_id, scope).await?;
            let inputs = release_inputs(scope, &facts, software_version());
            let reviews = match &row {
                Some(row) => {
                    let rows = sqlx::query_with(
                        sqlx::AssertSqlSafe(bind_sql(&reviews_sql())),
                        str_args(&[&row.requested_by, company_id, &row.id])?,
                    )
                    .fetch_all(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                    let mut reviews = Vec::with_capacity(rows.len());
                    for entry in &rows {
                        reviews.push(ReviewRowRec {
                            criterion_id: text(entry, "criterion_id")?,
                            state: text(entry, "state")?,
                            reviewer_id: text(entry, "reviewer_id")?,
                            reason: text(entry, "reason")?,
                            reviewed_at: int(entry, "reviewed_at")?,
                            authority_current: entry
                                .try_get("authority_current")
                                .map_err(|_| unavailable())?,
                        });
                    }
                    reviews
                }
                None => Vec::new(),
            };
            let latest_id = row.as_ref().map(|row| row.id.as_str());
            // The retained read resolves `latest` from the row itself when
            // no release id is supplied (this port never supplies one); the
            // `latest_sql` registry text stays exported for that variant.
            let (state, value) =
                release_payload(row.as_ref(), latest_id, &reviews, &inputs, scope)?;
            Ok(ReleaseAcceptanceFact { state, value })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        hex::encode(Sha256::digest(value.as_bytes()))
    }

    fn actor() -> ReadinessActor {
        ReadinessActor {
            holding_id: "holding".into(),
            company_id: "company".into(),
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            permissions: vec!["organization.manage".into()],
            scope_kind: "holding".into(),
            ..Default::default()
        }
    }

    fn ready_facts() -> CompanyFactsRec {
        CompanyFactsRec {
            company: Some(CompanyRowRec {
                display_name: "Acme".into(),
                status: "active".into(),
            }),
            branches: 2,
            levels: 6,
            ceo: 1,
            incomplete: 0,
            current: None,
            events: vec![],
        }
    }

    fn accepted_row() -> AcceptanceRowRec {
        AcceptanceRowRec {
            status: "accepted".into(),
            version: 3,
            requested_by: "requester-1".into(),
            reviewed_by: Some("reviewer-1".into()),
            reason: "Ready".into(),
            review_reason: None,
            updated_at: 12,
        }
    }

    fn release_row() -> ReleaseRowRec {
        ReleaseRowRec {
            id: "release-1".into(),
            scope_version: ReleaseScope::Production.version().into(),
            software_version: "built-1".into(),
            configuration_revision: 7,
            setup_version: 3,
            evidence_sha256: "hash".into(),
            evidence_json: "[]".into(),
            requested_by: "requester-1".into(),
            version: 2,
            revoked_at: None,
            reason: "Ship".into(),
            created_at: 10,
        }
    }

    fn ready_inputs() -> ReleaseInputsRec {
        release_inputs(
            ReleaseScope::Production,
            &ReleaseInputFactsRec {
                revision: Some(7),
                setup: Some((3, "accepted".into())),
                branches: 1,
                currency_compatible: true,
            },
            "built-1",
        )
    }

    #[test]
    fn authority_sql_is_the_identity_registry_text() {
        assert_eq!(
            AUTHORITY_SQL,
            concat!(
                "SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND iam_role_allows(role,company_id,$3)",
                " AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
                "    AND scope_kind='holding' AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
                " AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
                " AND valid_from<=$4 AND valid_until>$5 LIMIT 1",
            )
        );
    }

    #[test]
    fn company_sql_is_the_organization_registry_text() {
        assert_eq!(
            COMPANY_SQL,
            "SELECT id,display_name,status FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='company'"
        );
        assert_eq!(
            CURRENT_SQL,
            "SELECT * FROM company_business_acceptance WHERE company_id=$1"
        );
        assert!(EVENTS_SQL.contains("ORDER BY version,created_at,id"));
        for sql in [BRANCHES_SQL, LEVELS_SQL, CEO_SQL, PLACEMENT_SQL] {
            assert!(sql.starts_with("SELECT"));
            assert!(sql.contains("company_id=$1"));
            assert!(!sql.contains('?'));
        }
    }

    #[test]
    fn release_rendered_sql_matches_the_pa_registry_pins() {
        // Hashes/lengths pinned by the PA owner registry tests.
        for (sql, len, hash) in [
            (
                revision_sql(ReleaseScope::Production),
                65,
                "9f5d714fa5d12f33e63c1944be307c245d7f63f365c6592607d638006308d535",
            ),
            (
                setup_sql(),
                147,
                "10b42439c30864fc32ce1ebc64ed83e59609049427c419f0c4a1c8c69fbd988b",
            ),
            (
                branches_sql(),
                236,
                "fd1535555fbb376bcb2499c2b67e6dc9d68344185b5d2a54ee11a8daab2e4087",
            ),
            (
                currency_sql(),
                1517,
                "cf2f5d2217e0bcfd55f5eaf6dffe2e29bc3039b0067e65ecc8303e7f1ce6f108",
            ),
            (
                row_sql(),
                121,
                "fe0c8ad95e092a091f6216fef1daef7605eef8e53d325f76c70dfad15d45490d",
            ),
            (
                latest_sql(),
                122,
                "f03e55f963f152000035aa5a27e6194908dea25cc704fff7a0cfdd93fd66dda4",
            ),
            (
                reviews_sql(),
                775,
                "fed33514c5df603e8982a9af8b98743aa99fb645e1a3234c72ff607a0582381d",
            ),
        ] {
            assert_eq!(sql.len(), len, "{sql}");
            assert_eq!(sha(&sql), hash, "{sql}");
            for banned in [
                "INSERT INTO",
                "UPDATE ",
                "DELETE FROM",
                "LOCK TABLE",
                "FOR UPDATE",
                "FOR SHARE",
            ] {
                assert!(!sql.contains(banned), "{banned} in {sql}");
            }
        }
    }

    #[test]
    fn release_binds_render_in_order_without_literal_placeholders() {
        let reviews = bind_sql(&reviews_sql());
        assert!(!reviews.contains('?'));
        assert!(reviews.contains("iam_same_person(g.reviewer_id,$1,g.company_id)"));
        assert!(reviews.contains("g.company_id=$2 AND g.release_id=$3"));
        assert_eq!(
            bind_sql(&revision_sql(ReleaseScope::Production)),
            "SELECT revision FROM company_release_revisions WHERE company_id=$1"
        );
        assert_eq!(
            bind_sql(&row_sql()),
            "SELECT * FROM company_release_acceptances WHERE company_id=$1 AND scope_version=$2 ORDER BY created_at DESC,id DESC LIMIT 1"
        );
    }

    #[test]
    fn criteria_match_the_catalogue_production_scope() {
        assert_eq!(ReleaseScope::Production.criteria().len(), 15);
        assert_eq!(ReleaseScope::Production.criteria()[0].id, "documentation");
        assert_eq!(
            ReleaseScope::Production.criteria()[14].id,
            "finance_signoff"
        );
        assert_eq!(ReleaseScope::Legal.criteria().len(), 7);
        assert_eq!(
            parse_scope("legal-th-operations-v1"),
            Some(ReleaseScope::Legal)
        );
        assert_eq!(parse_scope("other"), None);
        assert_eq!(software_version(), "unbuilt");
    }

    #[test]
    fn prepare_fails_closed_on_unbound_holding() {
        assert!(prepare_ok("holding"));
        assert!(!prepare_ok(""));
    }

    #[test]
    fn company_payload_without_record_is_draft_with_ready_checks() {
        let (status, value) = company_payload(&actor(), &ready_facts());
        assert_eq!(status, "draft");
        assert_eq!(value["companyId"], "company");
        assert_eq!(value["version"], 0);
        assert_eq!(value["checks"][0]["detail"], "Acme");
        assert_eq!(value["checks"][1]["detail"], "2 active branch(es)");
        assert_eq!(value["checks"][2]["detail"], "Levels 1–6 are installed.");
        assert_eq!(value["blockers"].as_array().expect("blockers").len(), 0);
        assert_eq!(value["canSubmit"], true);
        assert_eq!(value["canReview"], false);
        assert_eq!(value["canRevoke"], false);
        assert!(value["requestedBy"].is_null());
        assert!(value["updatedAt"].is_null());
    }

    #[test]
    fn company_payload_blockers_follow_unready_checks() {
        let mut facts = ready_facts();
        facts.branches = 0;
        facts.incomplete = 2;
        facts.levels = 5;
        let (_, value) = company_payload(&actor(), &facts);
        assert_eq!(
            value["blockers"],
            json!([
                "Create and approve the first branch.",
                "Install all six numbered levels.",
                "2 active staff record(s) need a level or position."
            ])
        );
        assert_eq!(value["canSubmit"], false);
    }

    #[test]
    fn company_payload_review_and_revoke_flags_follow_same_person() {
        let mut facts = ready_facts();
        facts.current = Some(AcceptanceRowRec {
            status: "submitted".into(),
            ..accepted_row()
        });
        let (_, value) = company_payload(&actor(), &facts);
        assert_eq!(value["status"], "submitted");
        assert_eq!(value["canReview"], true);
        assert_eq!(value["canSubmit"], false);

        // The requester cannot review their own submission.
        let mut requester = actor();
        requester.user_id = "requester-1".into();
        let (_, value) = company_payload(&requester, &facts);
        assert_eq!(value["canReview"], false);

        // Only the requester can revoke an accepted record.
        facts.current = Some(accepted_row());
        let (_, value) = company_payload(&actor(), &facts);
        assert_eq!(value["canRevoke"], false);
        let (_, value) = company_payload(&requester, &facts);
        assert_eq!(value["canRevoke"], true);
        assert_eq!(value["requestedBy"], "requester-1");
        assert_eq!(value["reviewedBy"], "reviewer-1");
        assert_eq!(value["updatedAt"], 12);
    }

    #[test]
    fn release_payload_without_row_is_pending_with_input_blockers() {
        let inputs = release_inputs(
            ReleaseScope::Production,
            &ReleaseInputFactsRec {
                revision: Some(7),
                setup: None,
                branches: 2,
                currency_compatible: false,
            },
            "unbuilt",
        );
        let (state, value) = release_payload(None, None, &[], &inputs, ReleaseScope::Production)
            .expect("pending payload");
        assert_eq!(state, "pending");
        assert!(value["release"].is_null());
        assert_eq!(value["gates"].as_array().expect("gates").len(), 15);
        assert_eq!(value["gates"][0]["state"], "pending");
        assert!(value["gates"][0]["reviewerId"].is_null());
        assert_eq!(
            value["blockers"],
            json!([
                "No release has been submitted for independent review.",
                "Use an isolated production release build for release acceptance.",
                "Company setup needs current independent acceptance.",
                "This release requires exactly one active establishment.",
                "Company settings must use THB and Thai payroll jurisdiction."
            ])
        );
        assert_eq!(value["inputs"]["establishmentCount"], 2);
        assert_eq!(value["inputs"]["setupVersion"], 0);
    }

    #[test]
    fn release_payload_passes_when_inputs_and_gates_match() {
        let row = release_row();
        let reviews: Vec<ReviewRowRec> = ReleaseScope::Production
            .criteria()
            .iter()
            .map(|criterion| ReviewRowRec {
                criterion_id: criterion.id.into(),
                state: "passed".into(),
                reviewer_id: "reviewer-1".into(),
                reason: "Checked".into(),
                reviewed_at: 9,
                authority_current: true,
            })
            .collect();
        let (state, value) = release_payload(
            Some(&row),
            Some(row.id.as_str()),
            &reviews,
            &ready_inputs(),
            ReleaseScope::Production,
        )
        .expect("passed payload");
        assert_eq!(state, "passed");
        assert_eq!(value["blockers"].as_array().expect("blockers").len(), 0);
        assert_eq!(value["release"]["id"], "release-1");
        assert_eq!(value["release"]["evidence"], json!([]));
        assert_eq!(value["gates"][0]["reviewerId"], "reviewer-1");
    }

    #[test]
    fn release_payload_keeps_reviewer_when_authority_lapsed() {
        let row = release_row();
        let reviews = vec![ReviewRowRec {
            criterion_id: "hotel".into(),
            state: "passed".into(),
            reviewer_id: "reviewer-1".into(),
            reason: "Checked".into(),
            reviewed_at: 9,
            authority_current: false,
        }];
        let (state, value) = release_payload(
            Some(&row),
            Some(row.id.as_str()),
            &reviews,
            &ready_inputs(),
            ReleaseScope::Production,
        )
        .expect("payload");
        assert_eq!(state, "pending");
        // State falls back to pending, reviewer facts stay (retained quirk).
        assert_eq!(value["gates"][1]["state"], "pending");
        assert_eq!(value["gates"][1]["reviewerId"], "reviewer-1");
        let blockers = value["blockers"].as_array().expect("blockers");
        assert_eq!(blockers.len(), 15);
        assert_eq!(
            blockers[0],
            "Current plan, contracts, links and evidence checksums: independent acceptance pending."
        );
    }

    #[test]
    fn release_payload_revoked_and_changed_inputs_block_first() {
        let mut row = release_row();
        row.revoked_at = Some(11);
        let (_, value) = release_payload(
            Some(&row),
            Some(row.id.as_str()),
            &[],
            &ready_inputs(),
            ReleaseScope::Production,
        )
        .expect("payload");
        assert_eq!(value["blockers"][0], "Release acceptance was revoked.");
    }

    #[test]
    fn release_payload_legal_scope_skips_establishment_and_currency() {
        let mut row = release_row();
        row.scope_version = ReleaseScope::Legal.version().into();
        row.software_version = "built-1".into();
        let inputs = release_inputs(
            ReleaseScope::Legal,
            &ReleaseInputFactsRec {
                revision: Some(7),
                setup: Some((3, "accepted".into())),
                branches: 0,
                currency_compatible: false,
            },
            "built-1",
        );
        assert!(inputs.currency_compatible);
        let (_, value) = release_payload(
            Some(&row),
            Some(row.id.as_str()),
            &[],
            &inputs,
            ReleaseScope::Legal,
        )
        .expect("payload");
        assert_eq!(value["gates"].as_array().expect("gates").len(), 7);
        assert_eq!(
            input_blockers(&row, &inputs),
            Vec::<String>::new(),
            "legal scope has no establishment or currency blocker"
        );
    }

    #[test]
    fn release_payload_rejects_malformed_evidence_json() {
        let mut row = release_row();
        row.evidence_json = "not-json".into();
        let err = release_payload(
            Some(&row),
            Some(row.id.as_str()),
            &[],
            &ready_inputs(),
            ReleaseScope::Production,
        )
        .expect_err("malformed evidence fails closed");
        assert_eq!(err.code, "BUSINESS_READINESS_FACTS_UNAVAILABLE");
    }
}
