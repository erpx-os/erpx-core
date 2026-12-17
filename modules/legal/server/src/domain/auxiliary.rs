//! Auxiliary Legal reads and command boundaries.
//!
//! These are the former TypeScript-only workspace/report/knowledge/corpus/
//! governance/retention/reference/trust reads and the retention/governance
//! command rules that do not need a provider. Authorization, Company and
//! record scope, bounded input, replay and the exact original-bytes/trust
//! semantics stay here in the owner; adapters only bind parameters.
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};

/// Maximum accepted free-text search term for knowledge/law reads.
pub const SEARCH_MIN: usize = 2;
pub const SEARCH_MAX: usize = 200;
/// Maximum accepted opaque record/chunk identifier length.
pub const AUXILIARY_ID_MAX: usize = 200;
/// Maximum accepted people-picker search term, as in the retained route.
pub const PEOPLE_SEARCH_MAX: usize = 100;
/// A runtime-health heartbeat older than five minutes is stale, exactly as
/// the retained runtime-gate application compared it.
pub const STALE_AFTER_MILLIS: i64 = 5 * 60_000;
/// Constant notice emitted by the retained runtime-health read.
pub const RUNTIME_HEALTH_NOTICE: &str = "Production operation requires current Company release acceptance. Electronic signing and automatic destruction are deferred.";
/// Exact Legal production scope version the retained route passed to the
/// release-acceptance read.
pub const LEGAL_RELEASE_SCOPE_VERSION: &str = "legal-th-operations-v1";
/// Legal release criteria `(id, label, owner, permission)` exactly as the
/// retained catalogue defined them for the Legal scope.
pub const LEGAL_RELEASE_CRITERIA: [(&str, &str, &str, &str); 7] = [
    (
        "legal_workflows",
        "Scoped Legal UAT journeys, independent review and executed copies",
        "Legal owner / QA",
        "legal.manage",
    ),
    (
        "legal_content",
        "Named legal specialist accepts rules, templates, applicability and Company policy",
        "Thai legal specialist",
        "legal.manage",
    ),
    (
        "legal_access",
        "Current assignments, confidential membership and cross-Company denial",
        "IT / Legal reviewer",
        "organization.manage",
    ),
    (
        "legal_documents",
        "Quarantine, scanner, OCR, provenance, private files and legal holds",
        "IT / Legal reviewer",
        "legal.manage",
    ),
    (
        "legal_ai",
        "Company provider policy, citation evaluation, insufficient evidence and provider failure",
        "Legal specialist / AI owner",
        "legal.manage",
    ),
    (
        "legal_release",
        "Lint, typecheck, migration upgrade and isolated production browser acceptance",
        "Engineering / QA",
        "organization.manage",
    ),
    (
        "legal_operations",
        "Jobs, email, off-machine restore (RPO 1h / RTO 4h), rollback and alerts",
        "Operations / IT",
        "organization.manage",
    ),
];
/// Distinct permissions over the Legal release criteria. The retained read
/// admitted an actor holding any one of them on a current Company assignment.
pub const RELEASE_ACCEPTANCE_PERMISSIONS: [&str; 2] = ["legal.manage", "organization.manage"];
/// Maximum length of a trusted, code-owned scheduled-feature predicate.
pub const FEATURE_PREDICATE_MAX: usize = 8192;
/// Bounded Retention report row limits that match the retained route.
pub const AUXILIARY_ROW_LIMIT: i64 = 200;
pub const AUXILIARY_JOB_LIMIT: i64 = 100;
pub const AUXILIARY_CHUNK_LIMIT: i64 = 1000;
pub const REASON_MIN: usize = 3;
pub const REASON_MAX: usize = 4000;
pub const RETENTION_DAYS_MAX: i64 = 36_500;

/// Current assignment scope captured by composition from the Account session.
/// It grants nothing by itself; every read re-checks it against owned rows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalAuxiliaryActor {
    pub user_id: UserId,
    pub assignment_id: AssignmentId,
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub role: String,
    pub permissions: Vec<String>,
}

impl LegalAuxiliaryActor {
    pub fn company_scoped(&self) -> bool {
        self.branch_id.is_none() && self.department_id.is_none()
    }
    pub fn is_requester(&self) -> bool {
        self.role == "legal_requester"
    }
    pub fn can(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// One bounded auxiliary read. `as_of` is the selected Gregorian date used by
/// the law/knowledge reads; `None` means the current Bangkok date.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LegalAuxiliaryRead {
    Workspace,
    Reports,
    Retention {
        id: Option<String>,
    },
    Governance {
        id: Option<String>,
    },
    LawCorpus {
        rule_id: Option<String>,
    },
    Knowledge {
        query: String,
        as_of: Option<String>,
        /// Bounded item id for the authored-text presenter read. No SQL text
        /// crosses this boundary; the owner applies the same visibility.
        item_id: Option<String>,
    },
    LawCitation {
        id: String,
        as_of: Option<String>,
    },
    Citation {
        id: String,
        as_of: Option<String>,
    },
    References {
        item_id: String,
    },
    /// Bounded document-to-item inspection source lookup. The owner owns the
    /// SQL and binds the document id and selected Company; no SQL crosses the
    /// native transport.
    InspectionSource {
        document_id: String,
    },
    Trust,
    /// Company runtime-health read. It takes no query parameter: the
    /// retained branch gates on `legal.manage`, reads the fixed task
    /// table and probes only the actor's selected Company.
    RuntimeHealth,
    /// Company release-acceptance read for the Legal scope. It takes no
    /// query parameter: the retained branch required a Company-scoped
    /// assignment holding any Legal release-criterion permission and read
    /// the latest Legal release with its gate reviews.
    ReleaseAcceptance,
    SavedViews,
    /// Bounded people-picker read. The raw transport values stay unvalidated
    /// here; `parse_people_query` applies the retained query bounds before
    /// the owner port sees them and no SQL text crosses this boundary.
    People {
        purpose: Option<String>,
        item_id: Option<String>,
        search: String,
        role: Option<String>,
        branch_id: Option<String>,
        department_id: Option<String>,
    },
    AiHistory {
        item_id: String,
        /// Current purchase/Company-enabled witness. `Some` is a
        /// composition-supplied witness the owner re-checks against its own
        /// settings in the same unit. `None` (the request-path form) asks the
        /// owner adapter to derive the same facts from authoritative
        /// same-transaction sources instead; it is never inferred from the
        /// actor JSON or a query parameter.
        authority: Option<AiHistoryAuthority>,
    },
    /// Current Workflow approval view for one item: instance, route steps
    /// and decision history. The raw transport id stays unvalidated here;
    /// the application applies `parse_identifier` before any port call.
    Approval {
        item_id: String,
    },
    /// Grouped feature-workflow rows for one item. Raw transport values stay
    /// unvalidated here; `parse_feature_query` applies the retained bounds.
    FeatureDetail {
        item_id: String,
        category: Option<String>,
        page: Option<String>,
        search: String,
    },
    /// Register export for one Legal kind. The kind is validated against
    /// `LEGAL_REGISTER_TABLES` before any port call; a request value never
    /// selects a relation directly.
    RegisterExport {
        kind: String,
    },
    /// Evidence bundle for one item under `legal.export`.
    EvidenceBundle {
        item_id: String,
    },
    /// Recursive linked-record hold preview under `legal.hold`.
    HoldPreview {
        item_id: String,
    },
    /// Executed signed copies and their reviews for one item.
    ExecutedCopies {
        item_id: String,
    },
    /// Public register shell: the retained `GET /legal` merge of the
    /// private register rows with enabled/permissions/workContext/people
    /// and purchases. Raw transport values stay unvalidated here; the
    /// application applies the retained register bounds before any port.
    Register {
        kind: Option<String>,
        search: String,
        state: String,
        page: Option<String>,
        mine: Option<String>,
    },
    /// Public detail merge: the retained `GET /legal/{id}` native detail
    /// plus purchases. The raw transport id stays unvalidated here; the
    /// application applies `parse_identifier` before the port call.
    Detail {
        item_id: String,
    },
}

/// Register kind to its compile-owned fact table, exactly as the retained
/// access contract mapped them. No request value selects a relation outside
/// this list.
pub const LEGAL_REGISTER_TABLES: [(&str, &str); 12] = [
    ("request", "legal_requests"),
    ("matter", "legal_matters"),
    ("contract", "legal_contracts"),
    ("obligation", "legal_obligations"),
    ("compliance", "legal_compliance"),
    ("license", "legal_licenses"),
    ("corporate", "legal_corporate"),
    ("ip", "legal_ip_assets"),
    ("privacy", "legal_privacy"),
    ("counsel", "legal_counsel"),
    ("template", "legal_templates"),
    ("rule", "legal_rules"),
];

/// Fact table for one register kind, or `None` for an unknown kind.
pub fn register_table(kind: &str) -> Option<&'static str> {
    LEGAL_REGISTER_TABLES
        .iter()
        .find(|(name, _)| *name == kind)
        .map(|(_, table)| *table)
}

/// Feature category, its compile-owned table and the Legal kinds it applies
/// to, exactly as the retained feature specs defined them.
pub const FEATURE_SPECS: [(&str, &str, &[&str]); 10] = [
    ("case_event", "legal_case_events", &["matter"]),
    (
        "compliance_action",
        "legal_compliance_actions",
        &["compliance"],
    ),
    ("privacy_case", "legal_privacy_cases", &["privacy"]),
    (
        "corporate_action",
        "legal_corporate_actions",
        &["corporate", "license"],
    ),
    ("ip_action", "legal_ip_actions", &["ip"]),
    ("counsel_entry", "legal_counsel_entries", &["counsel"]),
    (
        "schedule",
        "legal_obligation_schedule",
        &["contract", "obligation", "license", "ip", "matter"],
    ),
    (
        "custody",
        "legal_custody_events",
        &[
            "request",
            "matter",
            "contract",
            "compliance",
            "privacy",
            "corporate",
            "license",
            "ip",
            "counsel",
            "obligation",
        ],
    ),
    (
        "policy_ack",
        "legal_policy_acknowledgements",
        &["compliance", "privacy", "corporate"],
    ),
    ("intake", "legal_intake_questions", &["request"]),
];

/// Maximum feature-detail page and search length, as in the retained read.
pub const FEATURE_PAGE_MAX: i64 = 10_000;
pub const FEATURE_SEARCH_MAX: usize = 200;
/// Rows per feature group page, as in the retained read.
pub const FEATURE_PAGE_SIZE: i64 = 50;
/// Maximum register-export and evidence access-history rows, as retained.
pub const EXPORT_ROW_MAX: usize = 10_000;

/// One validated feature-detail query. Bounds mirror the retained zod
/// schema: category is one of the feature kinds when present, page defaults
/// to 1 within 1..=10000 and search is at most 200 characters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalFeatureQuery {
    pub item_id: String,
    pub category: Option<String>,
    pub page: i64,
    pub search: String,
}

pub fn parse_feature_query(
    item_id: &str,
    category: Option<&str>,
    page: Option<&str>,
    search: &str,
) -> Result<LegalFeatureQuery, BusinessError> {
    let item_id = parse_identifier(item_id)?;
    if let Some(category) = category
        && !FEATURE_SPECS.iter().any(|(name, _, _)| *name == category) {
            return Err(invalid(
                "LEGAL_REQUEST_INVALID",
                "Choose a current Legal feature category.",
            ));
        }
    let page = match page {
        None => 1,
        Some(raw) => {
            let page: i64 = raw.parse().map_err(|_| {
                invalid(
                    "LEGAL_REQUEST_INVALID",
                    "Choose a current Legal feature page.",
                )
            })?;
            if !(1..=FEATURE_PAGE_MAX).contains(&page) {
                return Err(invalid(
                    "LEGAL_REQUEST_INVALID",
                    "Choose a current Legal feature page.",
                ));
            }
            page
        }
    };
    if search.chars().count() > FEATURE_SEARCH_MAX {
        return Err(invalid(
            "LEGAL_REQUEST_INVALID",
            "Use a search term of at most 200 characters.",
        ));
    }
    Ok(LegalFeatureQuery {
        item_id,
        category: category.map(str::to_owned),
        page,
        search: search.to_owned(),
    })
}

/// Feature groups applicable to one item kind, optionally narrowed to one
/// category, in retained spec order.
pub fn feature_groups(
    item_kind: &str,
    category: Option<&str>,
) -> Vec<(&'static str, &'static str)> {
    FEATURE_SPECS
        .iter()
        .filter(|(name, _, kinds)| {
            kinds.contains(&item_kind) && category.is_none_or(|value| value == *name)
        })
        .map(|(name, table, _)| (*name, *table))
        .collect()
}

/// UTC ISO-8601 text for one millisecond instant, in the retained
/// `Date.toISOString()` shape (millisecond precision, `Z` suffix).
pub fn iso8601_from_millis(now_millis: i64) -> String {
    let days = now_millis.div_euclid(86_400_000);
    let millis = now_millis.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        millis / 3_600_000,
        millis / 60_000 % 60,
        millis / 1_000 % 60,
        millis % 1_000
    )
}

/// Package-enforcement mode for the owner-derived AI-history purchase check.
/// Mirrors the TypeScript `legalPackageEnforcementMode` rollout: disabled
/// unless explicitly configured, and never enabled outside local.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AiHistoryPurchaseMode {
    Disabled,
    Shadow,
    Enforced,
}

/// Resolve the purchase mode from the trusted runtime environment values,
/// never a request claim. As in TypeScript, disabled and invalid modes do
/// not consult the environment.
pub fn resolve_ai_history_purchase_mode(
    raw: Option<&str>,
    environment: Option<&str>,
) -> Result<AiHistoryPurchaseMode, BusinessError> {
    let mode = match raw.unwrap_or("disabled") {
        "disabled" => return Ok(AiHistoryPurchaseMode::Disabled),
        "shadow" => AiHistoryPurchaseMode::Shadow,
        "enforced" => AiHistoryPurchaseMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if environment != Some("local") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

/// Composition-supplied facts for one AI history read. The booleans assert
/// current, same-transaction purchase and Company-enabled decisions; they are
/// never granted by the stored actor JSON, a query parameter or a broad role.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AiHistoryAuthority {
    /// Legal is enabled for the selected Company.
    pub company_enabled: bool,
    /// The item's purchased capability retains history admission.
    pub item_purchased_history: bool,
}

/// Why the caller is picking people. Only the reviewer purpose narrows the
/// eligible set, to holders of `legal.approve`, exactly as the retained route.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegalPeoplePurpose {
    Owner,
    Reviewer,
    Member,
    Signer,
}

impl LegalPeoplePurpose {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Reviewer => "reviewer",
            Self::Member => "member",
            Self::Signer => "signer",
        }
    }

    pub const fn permission(self) -> Option<&'static str> {
        match self {
            Self::Reviewer => Some("legal.approve"),
            _ => None,
        }
    }
}

/// One validated people-picker query. Bounds mirror the retained zod schema:
/// the purpose defaults to `owner`, the search term is trimmed to at most
/// 100 characters, and every identifier is a bounded current id.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalPeopleQuery {
    pub purpose: LegalPeoplePurpose,
    pub item_id: Option<String>,
    pub search: String,
    pub role: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

pub fn parse_people_query(
    purpose: Option<&str>,
    item_id: Option<&str>,
    search: &str,
    role: Option<&str>,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<LegalPeopleQuery, BusinessError> {
    let purpose = match purpose.unwrap_or("owner") {
        "owner" => LegalPeoplePurpose::Owner,
        "reviewer" => LegalPeoplePurpose::Reviewer,
        "member" => LegalPeoplePurpose::Member,
        "signer" => LegalPeoplePurpose::Signer,
        _ => {
            return Err(invalid(
                "LEGAL_REQUEST_INVALID",
                "Choose a current Legal people purpose.",
            ));
        }
    };
    let search = search.trim();
    if search.chars().count() > PEOPLE_SEARCH_MAX {
        return Err(invalid(
            "LEGAL_REQUEST_INVALID",
            "Use a search term of at most 100 characters.",
        ));
    }
    if role.is_some_and(|value| value.chars().count() > PEOPLE_SEARCH_MAX) {
        return Err(invalid(
            "LEGAL_REQUEST_INVALID",
            "Use a role filter of at most 100 characters.",
        ));
    }
    Ok(LegalPeopleQuery {
        purpose,
        item_id: item_id.map(parse_identifier).transpose()?,
        search: search.to_owned(),
        role: role.map(str::to_owned),
        branch_id: branch_id.map(parse_identifier).transpose()?,
        department_id: department_id.map(parse_identifier).transpose()?,
    })
}

/// Resolve the effective branch/department scope for one people read. A
/// visible item supplies both dimensions exactly (including nulls); otherwise
/// the requested unit falls back to the actor's selected unit. A scoped actor
/// may only pick people inside that exact scope.
pub fn people_scope(
    actor: &LegalAuxiliaryActor,
    query: &LegalPeopleQuery,
    item: Option<(Option<String>, Option<String>)>,
) -> Result<(Option<String>, Option<String>), BusinessError> {
    let (branch, department) = match item {
        Some((branch, department)) => (branch, department),
        None => (
            query.branch_id.clone().or_else(|| {
                actor
                    .branch_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned())
            }),
            query.department_id.clone().or_else(|| {
                actor
                    .department_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned())
            }),
        ),
    };
    let outside_branch = actor
        .branch_id
        .as_ref()
        .is_some_and(|value| branch.as_deref() != Some(value.as_str()));
    let outside_department = actor
        .department_id
        .as_ref()
        .is_some_and(|value| department.as_deref() != Some(value.as_str()));
    if outside_branch || outside_department {
        return Err(forbidden(
            "LEGAL_SCOPE",
            "Choose people in your current organization scope.",
        ));
    }
    Ok((branch, department))
}

/// Whether one runtime-health heartbeat is stale at `now`, using the exact
/// retained comparison with no grace window.
pub fn runtime_task_stale(heartbeat_at: i64, now: i64) -> bool {
    now.saturating_sub(heartbeat_at) > STALE_AFTER_MILLIS
}

/// The scheduled-feature predicate is a trusted, code-owned fragment supplied
/// by composition, never read from a request. Reject placeholders, statement
/// separators and comments so the capability probe keeps exactly one Company
/// bind and cannot become a second statement.
pub fn valid_runtime_health_feature_predicate(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > FEATURE_PREDICATE_MAX {
        return false;
    }
    if value.contains(';')
        || value.contains('?')
        || value.contains('$')
        || value.contains("--")
        || value.contains("/*")
        || value.contains("*/")
    {
        return false;
    }
    value == "TRUE" || value.contains("company_feature_rollouts")
}

/// Company-scope and permission gate of the retained release-acceptance
/// read. The selected branch/department must be empty (the Company
/// workspace) and the actor must hold at least one Legal release-criterion
/// permission; the owner adapter re-checks the holding assignment itself
/// in its own transaction. This read never required `legal.read`.
pub fn release_acceptance_authority(actor: &LegalAuxiliaryActor) -> Result<(), BusinessError> {
    if !actor.company_scoped() {
        return Err(forbidden(
            "RELEASE_REVIEW_AUTHORITY_REQUIRED",
            "Open the Company workspace.",
        ));
    }
    if !RELEASE_ACCEPTANCE_PERMISSIONS
        .iter()
        .any(|permission| actor.can(permission))
    {
        return Err(forbidden(
            "RELEASE_REVIEW_AUTHORITY_REQUIRED",
            "A release review assignment is required.",
        ));
    }
    Ok(())
}

/// Input blockers of one submitted Legal release against the current
/// release inputs, in the retained order and wording. The Legal scope
/// never carries the production-only establishment or currency blockers:
/// its currency is always compatible by definition.
pub struct ReleaseInputs<'a> {
    pub revoked_at: Option<i64>,
    pub row_scope_version: &'a str,
    pub row_software_version: &'a str,
    pub row_configuration_revision: i64,
    pub row_setup_version: i64,
    pub software_version: &'a str,
    pub configuration_revision: i64,
    pub setup_version: i64,
    pub setup_accepted: bool,
}

pub fn legal_release_input_blockers(req: ReleaseInputs<'_>) -> Vec<&'static str> {
    let ReleaseInputs {
        revoked_at,
        row_scope_version,
        row_software_version,
        row_configuration_revision,
        row_setup_version,
        software_version,
        configuration_revision,
        setup_version,
        setup_accepted,
    } = req;
    let mut blockers = Vec::new();
    if revoked_at.is_some_and(|value| value != 0) {
        blockers.push("Release acceptance was revoked.");
    }
    if software_version == "unbuilt" {
        blockers.push("Use an isolated production release build for release acceptance.");
    }
    if row_scope_version != LEGAL_RELEASE_SCOPE_VERSION {
        blockers.push("The release scope changed.");
    }
    if row_software_version != software_version {
        blockers.push("The software build changed.");
    }
    if row_configuration_revision != configuration_revision {
        blockers.push("Material Company configuration changed.");
    }
    if !setup_accepted || row_setup_version != setup_version {
        blockers.push("Company setup needs current independent acceptance.");
    }
    blockers
}

impl LegalAuxiliaryRead {
    /// Authoritative constructor for the AI history read. Composition binds
    /// the purchase/enabled witness; callers that only hold a request path use
    /// `parse_auxiliary_path`, which fails closed.
    pub fn ai_history(item_id: impl Into<String>, authority: AiHistoryAuthority) -> Self {
        Self::AiHistory {
            item_id: item_id.into(),
            authority: Some(authority),
        }
    }

    pub const fn operation(&self) -> &'static str {
        match self {
            Self::Workspace => "legal.workspace.read",
            Self::Reports => "legal.reports.read",
            Self::Retention { .. } => "legal.retention.read",
            Self::Governance { .. } => "legal.governance.read",
            Self::LawCorpus { .. } => "legal.law-corpus.read",
            Self::Knowledge { .. } => "legal.knowledge.read",
            Self::LawCitation { .. } => "legal.law-citation.read",
            Self::Citation { .. } => "legal.citation.read",
            Self::References { .. } => "legal.references.read",
            Self::InspectionSource { .. } => "legal.inspection-source.read",
            Self::Trust => "legal.trust.read",
            Self::RuntimeHealth => "legal.runtime-health.read",
            Self::ReleaseAcceptance => "legal.release-acceptance.read",
            Self::SavedViews => "legal.views.read",
            Self::People { .. } => "legal.people.read",
            Self::AiHistory { .. } => "legal.ai-history.read",
            Self::Approval { .. } => "legal.approval.read",
            Self::FeatureDetail { .. } => "legal.feature-detail.read",
            Self::RegisterExport { .. } => "legal.register-export.read",
            Self::EvidenceBundle { .. } => "legal.evidence.read",
            Self::HoldPreview { .. } => "legal.hold-preview.read",
            Self::ExecutedCopies { .. } => "legal.executed-copies.read",
            Self::Register { .. } => "legal.register.read",
            Self::Detail { .. } => "legal.detail.read",
        }
    }
}

/// Roles that may read the auxiliary Legal surface. The exact permission is
/// still required; this constant only documents the current gate.
pub const READ_PERMISSION: &str = "legal.read";
/// AI history is its own authority, not the general auxiliary read permission.
pub const AI_HISTORY_PERMISSION: &str = "legal.ai";
pub const TRUST_VIEW_PERMISSION: &str = "legal.manage";
/// The retained register-export and evidence branches require exactly this.
pub const EXPORT_PERMISSION: &str = "legal.export";
/// The retained hold-preview branch requires exactly this via item access.
pub const HOLD_PERMISSION: &str = "legal.hold";
/// The retained runtime-health branch requires exactly `legal.manage`.
pub const RUNTIME_HEALTH_PERMISSION: &str = "legal.manage";
pub const RETENTION_POLICY_PERMISSION: &str = "legal.manage";
pub const RETENTION_RECORD_PERMISSION: &str = "legal.destroy";

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

/// Empty identifiers never resolve to a different row; they fail closed.
pub fn parse_identifier(value: &str) -> Result<String, BusinessError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > AUXILIARY_ID_MAX {
        return Err(invalid(
            "LEGAL_REQUEST_INVALID",
            "Choose a current Legal resource.",
        ));
    }
    Ok(value.to_owned())
}

pub fn parse_search(value: &str) -> Result<String, BusinessError> {
    let value = value.trim();
    if value.chars().count() < SEARCH_MIN || value.chars().count() > SEARCH_MAX {
        return Err(invalid(
            "LEGAL_REQUEST_INVALID",
            "Use a search term between 2 and 200 characters.",
        ));
    }
    Ok(value.to_owned())
}

/// The route accepts an explicit Gregorian date or omits it for today. Any
/// other value is rejected instead of being passed to PostgreSQL as text.
pub fn parse_as_of(value: Option<&str>) -> Result<Option<String>, BusinessError> {
    let Some(value) = value else { return Ok(None) };
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if !valid_date(value) {
        return Err(invalid(
            "LEGAL_REQUEST_INVALID",
            "Use a Gregorian date in YYYY-MM-DD form.",
        ));
    }
    Ok(Some(value.to_owned()))
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| -> Option<i64> {
        let mut value = 0_i64;
        for byte in &bytes[range] {
            if !byte.is_ascii_digit() {
                return None;
            }
            value = value * 10 + i64::from(*byte - b'0');
        }
        Some(value)
    };
    let (Some(year), Some(month), Some(day)) = (digits(0..4), digits(5..7), digits(8..10)) else {
        return false;
    };
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    day <= days_in_month(year, month)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// The retained route selects the current date in Bangkok (UTC+7), not the
/// server's local zone. Kept deterministic for replay and tests.
pub fn bangkok_date(now_millis: i64) -> String {
    let days = (now_millis + 7 * 3_600_000).div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Howard Hinnant's civil-from-days, valid for the retained millisecond range.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Exact retained visibility: Company, selected branch/department, and either
/// an internal classification or explicit membership. A Legal requester only
/// sees their own request aggregates.
pub const VISIBILITY_PREDICATE: &str = "i.company_id=$1 \
 AND ($2::text IS NULL OR i.branch_id=$2) \
 AND ($3::text IS NULL OR i.department_id=$3) \
 AND (i.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=i.id AND lm.user_id=$4))";
pub const REQUESTER_PREDICATE: &str = " AND i.kind='request' AND i.created_by=$4";

pub fn visibility_predicate(actor: &LegalAuxiliaryActor) -> String {
    visibility_for(actor, "i")
}

/// Same predicate for a compile-owned relation alias. Callers pass only string
/// literals written in this crate; no request text is ever interpolated.
pub fn visibility_for(actor: &LegalAuxiliaryActor, alias: &str) -> String {
    let predicate = VISIBILITY_PREDICATE.replace("i.", &format!("{alias}."));
    if actor.is_requester() {
        format!(
            "{predicate}{}",
            REQUESTER_PREDICATE.replace("i.", &format!("{alias}."))
        )
    } else {
        predicate
    }
}

pub fn authorize_read(
    actor: &LegalAuxiliaryActor,
    read: &LegalAuxiliaryRead,
) -> Result<(), BusinessError> {
    if matches!(read, LegalAuxiliaryRead::ReleaseAcceptance) {
        release_acceptance_authority(actor)?;
    } else {
        let permission = match read {
            LegalAuxiliaryRead::Trust => TRUST_VIEW_PERMISSION,
            LegalAuxiliaryRead::RuntimeHealth => RUNTIME_HEALTH_PERMISSION,
            LegalAuxiliaryRead::AiHistory { .. } => AI_HISTORY_PERMISSION,
            LegalAuxiliaryRead::RegisterExport { .. }
            | LegalAuxiliaryRead::EvidenceBundle { .. } => EXPORT_PERMISSION,
            LegalAuxiliaryRead::HoldPreview { .. } => HOLD_PERMISSION,
            _ => READ_PERMISSION,
        };
        if !actor.can(permission) {
            return Err(forbidden(
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ));
        }
    }
    if actor.company_id.as_str().is_empty() || actor.holding_id.as_str().is_empty() {
        return Err(forbidden(
            "LEGAL_SCOPE_REQUIRED",
            "Select a current Company before reading Legal.",
        ));
    }
    if let LegalAuxiliaryRead::Knowledge { query, .. } = read {
        parse_search(query)?;
    }
    if let LegalAuxiliaryRead::LawCitation { id, .. } = read {
        parse_identifier(id)?;
    }
    Ok(())
}

/// Enforce a composition-supplied AI-history purchase/enabled witness. The
/// adapter re-checks `company_enabled` against its own legal_settings in the
/// same transaction before releasing any proposal row; a `None` witness is
/// derived by the adapter from the same authoritative sources instead.
pub fn authorize_ai_history(
    authority: Option<AiHistoryAuthority>,
) -> Result<AiHistoryAuthority, BusinessError> {
    let authority = authority.ok_or_else(|| {
        forbidden(
            "LEGAL_AI_AUTHORITY_REQUIRED",
            "Current Legal AI purchase and Company authority are required.",
        )
    })?;
    if !authority.company_enabled {
        return Err(forbidden(
            "LEGAL_DISABLED",
            "Legal is not enabled for this Company.",
        ));
    }
    if !authority.item_purchased_history {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "This Legal source requires its purchased capability or retained history.",
        ));
    }
    Ok(authority)
}

/// Validated retention command that owns the whole policy/destruction lifecycle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegalRetentionAction {
    Policy,
    ApprovePolicy,
    RetirePolicy,
    Assign,
    Request,
    Approve,
    Cancel,
    Retry,
}

impl LegalRetentionAction {
    pub const fn operation(self) -> &'static str {
        match self {
            Self::Policy => "retention.policy",
            Self::ApprovePolicy => "retention.approve-policy",
            Self::RetirePolicy => "retention.retire-policy",
            Self::Assign => "retention.assign",
            Self::Request => "retention.request",
            Self::Approve => "retention.approve",
            Self::Cancel => "retention.cancel",
            Self::Retry => "retention.retry",
        }
    }
    pub fn parse(action: &str) -> Option<Self> {
        Some(match action {
            "retention.policy" => Self::Policy,
            "retention.approve-policy" => Self::ApprovePolicy,
            "retention.retire-policy" => Self::RetirePolicy,
            "retention.assign" => Self::Assign,
            "retention.request" => Self::Request,
            "retention.approve" => Self::Approve,
            "retention.cancel" => Self::Cancel,
            "retention.retry" => Self::Retry,
            _ => return None,
        })
    }
    pub const fn policy_lifecycle(self) -> bool {
        matches!(
            self,
            Self::Policy | Self::ApprovePolicy | Self::RetirePolicy
        )
    }
}

/// Actions whose business rules are native but whose provider credentials are
/// deferred to A1. Composition must keep these fail-closed; they never fall
/// back to a TypeScript business implementation.
pub const PROVIDER_GATED_ACTIONS: [&str; 6] = [
    "ai.generate",
    "ai.apply",
    "signing.send",
    "signing.action",
    "signing.cancel",
    "document.render",
];

pub fn provider_gated(action: &str) -> bool {
    PROVIDER_GATED_ACTIONS.contains(&action) || action.starts_with("signing.")
}

pub fn provider_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PROVIDER_UNAVAILABLE",
        "This Legal action needs a configured provider and stays unavailable.",
    )
}

/// True when this action belongs to the native auxiliary command slice. The
/// TypeScript transport uses the same set to stop selecting its retained
/// dispatcher once composition mounts the native port.
pub fn auxiliary_command_selected(action: &str) -> bool {
    LegalRetentionAction::parse(action).is_some()
}

pub fn validate_reason(value: &str) -> Result<String, BusinessError> {
    let value = value.trim();
    if value.chars().count() < REASON_MIN || value.chars().count() > REASON_MAX {
        return Err(invalid(
            "LEGAL_REASON_REQUIRED",
            "Explain the decision in 3 to 4,000 characters.",
        ));
    }
    Ok(value.to_owned())
}

pub fn positive_version(value: Option<i64>) -> Result<i64, BusinessError> {
    value.filter(|value| *value > 0).ok_or_else(|| {
        invalid(
            "LEGAL_VERSION_CONFLICT",
            "Refresh the Legal record before saving.",
        )
    })
}

pub fn close_states(state: &str) -> bool {
    matches!(
        state,
        "archived" | "closed" | "completed" | "expired" | "terminated"
    )
}

/// Retention assignment is only meaningful on a closed/archived record.
pub fn retention_assignable(state: &str) -> Result<(), BusinessError> {
    if close_states(state) {
        Ok(())
    } else {
        Err(invalid(
            "LEGAL_RETENTION_STATE",
            "Close or archive the record before assigning retention.",
        ))
    }
}

pub fn retention_requestable(state: &str, eligible: bool) -> Result<(), BusinessError> {
    if !eligible {
        return Err(invalid(
            "LEGAL_RETENTION_NOT_ELAPSED",
            "Retention has not elapsed under the currently approved policy.",
        ));
    }
    if close_states(state) {
        Ok(())
    } else {
        Err(invalid(
            "LEGAL_RETENTION_STATE",
            "This record is still active.",
        ))
    }
}

/// Independent-review rule shared by policy, destruction, form and authority.
pub fn require_independent_review(
    same_person: bool,
    state_ok: bool,
    message: &'static str,
) -> Result<(), BusinessError> {
    if !state_ok {
        return Err(invalid(
            "LEGAL_VERSION_CONFLICT",
            "This Legal decision changed. Refresh before saving.",
        ));
    }
    if same_person {
        return Err(forbidden("LEGAL_INDEPENDENT_REVIEW", message));
    }
    Ok(())
}

pub fn destruction_transition(
    action: LegalRetentionAction,
    state: &str,
) -> Result<&'static str, BusinessError> {
    match action {
        LegalRetentionAction::Approve => {
            if state != "requested" {
                return Err(invalid(
                    "LEGAL_VERSION_CONFLICT",
                    "This destruction request changed. Refresh before saving.",
                ));
            }
            Ok("approved")
        }
        LegalRetentionAction::Retry => match state {
            "failed" | "blocked" => Ok("requested"),
            "executing" => Ok("executing"),
            _ => Err(invalid(
                "LEGAL_RETENTION_STATE",
                "Only blocked or failed work can be retried.",
            )),
        },
        LegalRetentionAction::Cancel => match state {
            "completed" | "executing" => Err(invalid(
                "LEGAL_RETENTION_STATE",
                "This destruction cannot be cancelled.",
            )),
            _ => Ok("cancelled"),
        },
        _ => Err(invalid(
            "LEGAL_RETENTION_STATE",
            "Choose a current retention decision.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(role: &str, permissions: &[&str]) -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user-one").unwrap(),
            assignment_id: AssignmentId::new("assignment-one").unwrap(),
            holding_id: HoldingId::new("holding-one").unwrap(),
            company_id: CompanyId::new("company-one").unwrap(),
            branch_id: None,
            department_id: None,
            role: role.into(),
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    #[test]
    fn dates_are_gregorian_and_reject_overflow() {
        assert!(valid_date("2024-02-29"));
        assert!(!valid_date("2023-02-29"));
        assert!(!valid_date("2024-13-01"));
        assert!(!valid_date("2024-1-01"));
        assert!(parse_as_of(Some("2024-02-29")).unwrap().is_some());
        assert!(parse_as_of(Some("2024-02-30")).is_err());
        assert!(parse_as_of(Some("  ")).unwrap().is_none());
        assert!(parse_as_of(None).unwrap().is_none());
    }

    #[test]
    fn bangkok_date_uses_utc_plus_seven() {
        // 2026-11-11T00:00:00+07:00 is the next Bangkok day.
        assert_eq!(bangkok_date(1_794_330_000_000), "2026-11-11");
        // One second earlier remains the previous day.
        assert_eq!(bangkok_date(1_794_329_999_000), "2026-11-10");
    }

    #[test]
    fn reads_require_the_exact_permission_and_current_company() {
        assert!(
            authorize_read(
                &actor("legal_manager", &["legal.read"]),
                &LegalAuxiliaryRead::Workspace
            )
            .is_ok()
        );
        assert!(
            authorize_read(
                &actor("legal_manager", &["legal.view"]),
                &LegalAuxiliaryRead::Workspace
            )
            .is_err()
        );
        assert!(
            authorize_read(
                &actor("legal_manager", &["legal.read"]),
                &LegalAuxiliaryRead::Trust
            )
            .is_err()
        );
        assert!(
            authorize_read(
                &actor("legal_manager", &["legal.manage"]),
                &LegalAuxiliaryRead::Trust
            )
            .is_ok()
        );
        let mut scoped = actor("legal_manager", &["legal.read"]);
        scoped.branch_id = Some(RecordId::new("branch-one").unwrap());
        assert!(!scoped.company_scoped());
        assert!(authorize_read(&scoped, &LegalAuxiliaryRead::Workspace).is_ok());
    }

    #[test]
    fn searches_are_bounded_and_trimmed() {
        assert_eq!(parse_search("  contract ").unwrap(), "contract");
        assert!(parse_search("a").is_err());
        assert!(parse_search(&"x".repeat(SEARCH_MAX + 1)).is_err());
    }

    #[test]
    fn requester_visibility_is_narrowed_to_own_requests() {
        let requester = actor("legal_requester", &["legal.read"]);
        assert!(visibility_predicate(&requester).ends_with(REQUESTER_PREDICATE));
        assert_eq!(
            visibility_predicate(&actor("legal_manager", &["legal.read"])),
            VISIBILITY_PREDICATE
        );
    }

    #[test]
    fn retention_lifecycle_is_parseable_and_bounded() {
        assert_eq!(
            LegalRetentionAction::parse("retention.policy")
                .unwrap()
                .operation(),
            "retention.policy"
        );
        assert!(
            LegalRetentionAction::parse("retention.assign")
                .unwrap()
                .policy_lifecycle()
                == false
        );
        assert!(
            LegalRetentionAction::parse("retention.policy")
                .unwrap()
                .policy_lifecycle()
        );
        assert!(LegalRetentionAction::parse("retention.other").is_none());
        assert!(retention_assignable("open").is_err());
        assert!(retention_assignable("archived").is_ok());
        assert!(retention_requestable("closed", false).is_err());
        assert!(retention_requestable("open", true).is_err());
        assert!(retention_requestable("closed", true).is_ok());
        assert_eq!(
            destruction_transition(LegalRetentionAction::Approve, "requested").unwrap(),
            "approved"
        );
        assert!(destruction_transition(LegalRetentionAction::Approve, "approved").is_err());
        assert_eq!(
            destruction_transition(LegalRetentionAction::Retry, "blocked").unwrap(),
            "requested"
        );
        assert!(destruction_transition(LegalRetentionAction::Retry, "approved").is_err());
        assert_eq!(
            destruction_transition(LegalRetentionAction::Cancel, "requested").unwrap(),
            "cancelled"
        );
        assert!(destruction_transition(LegalRetentionAction::Cancel, "executing").is_err());
    }

    #[test]
    fn independent_review_requires_a_different_person() {
        assert!(require_independent_review(false, true, "Independent review.").is_ok());
        assert_eq!(
            require_independent_review(true, true, "Independent review.")
                .unwrap_err()
                .kind,
            FailureKind::Forbidden
        );
        assert_eq!(
            require_independent_review(false, false, "Independent review.")
                .unwrap_err()
                .kind,
            FailureKind::InvalidInput
        );
    }

    #[test]
    fn provider_paths_stay_fail_closed() {
        assert!(provider_gated("ai.generate"));
        assert!(provider_gated("signing.action"));
        assert!(!provider_gated("retention.assign"));
        assert_eq!(provider_unavailable().kind, FailureKind::Unavailable);
    }

    #[test]
    fn ai_history_purchase_mode_mirrors_ts_rollout() {
        // Disabled (the default) never consults the environment.
        assert_eq!(
            resolve_ai_history_purchase_mode(None, None).unwrap(),
            AiHistoryPurchaseMode::Disabled
        );
        assert_eq!(
            resolve_ai_history_purchase_mode(Some("disabled"), Some("production")).unwrap(),
            AiHistoryPurchaseMode::Disabled
        );
        assert_eq!(
            resolve_ai_history_purchase_mode(Some("shadow"), Some("local")).unwrap(),
            AiHistoryPurchaseMode::Shadow
        );
        assert_eq!(
            resolve_ai_history_purchase_mode(Some("enforced"), Some("local")).unwrap(),
            AiHistoryPurchaseMode::Enforced
        );
        let invalid = resolve_ai_history_purchase_mode(Some("on"), Some("production")).unwrap_err();
        assert_eq!(invalid.code, "PACKAGE_ENFORCEMENT_CONFIGURATION");
        assert_eq!(invalid.kind, FailureKind::Unavailable);
        let nonlocal =
            resolve_ai_history_purchase_mode(Some("enforced"), Some("production")).unwrap_err();
        assert_eq!(nonlocal.code, "PACKAGE_ENFORCEMENT_ENVIRONMENT");
        assert_eq!(nonlocal.kind, FailureKind::Unavailable);
        assert!(resolve_ai_history_purchase_mode(Some("shadow"), None).is_err());
    }

    #[test]
    fn positive_versions_and_reasons_are_enforced() {
        assert_eq!(positive_version(Some(2)).unwrap(), 2);
        assert!(positive_version(Some(0)).is_err());
        assert!(positive_version(None).is_err());
        assert!(validate_reason("  ok ").is_err());
        assert_eq!(validate_reason("  justified ").unwrap(), "justified");
    }

    fn people_query(
        purpose: Option<&str>,
        item_id: Option<&str>,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> LegalPeopleQuery {
        parse_people_query(purpose, item_id, "  ann ", None, branch_id, department_id).unwrap()
    }

    #[test]
    fn people_query_defaults_to_owner_and_trims_the_search() {
        let query = people_query(None, None, None, None);
        assert_eq!(query.purpose, LegalPeoplePurpose::Owner);
        assert_eq!(query.purpose.permission(), None);
        assert_eq!(query.search, "ann");
        let reviewer = people_query(Some("reviewer"), Some("matter-1"), None, None);
        assert_eq!(reviewer.purpose.permission(), Some("legal.approve"));
        assert_eq!(reviewer.item_id.as_deref(), Some("matter-1"));
        assert!(parse_people_query(Some("boss"), None, "", None, None, None).is_err());
        assert!(parse_people_query(None, None, &"x".repeat(101), None, None, None).is_err());
        assert!(parse_people_query(None, None, "", Some(&"x".repeat(101)), None, None).is_err());
        assert!(parse_people_query(None, None, "", None, Some("  "), None).is_err());
        assert!(parse_people_query(None, Some(""), "", None, None, None).is_err());
    }

    #[test]
    fn people_scope_prefers_the_item_then_the_query_then_the_actor() {
        let mut scoped = actor("legal_manager", &["legal.read"]);
        scoped.branch_id = Some(RecordId::new("branch-actor").unwrap());
        scoped.department_id = Some(RecordId::new("dept-actor").unwrap());
        let requested = people_query(None, None, Some("branch-actor"), Some("dept-actor"));
        assert_eq!(
            people_scope(&scoped, &requested, None).unwrap(),
            (Some("branch-actor".into()), Some("dept-actor".into()))
        );
        // A visible item supplies both dimensions exactly, even nulls.
        let other = people_query(None, Some("matter-1"), Some("branch-x"), Some("dept-x"));
        assert_eq!(
            people_scope(
                &actor("legal_manager", &["legal.read"]),
                &other,
                Some((Some("branch-item".into()), None)),
            )
            .unwrap(),
            (Some("branch-item".into()), None)
        );
        // A scoped actor cannot widen or switch scope.
        let wrong = people_query(None, None, Some("branch-other"), Some("dept-actor"));
        let failure = people_scope(&scoped, &wrong, None).unwrap_err();
        assert_eq!(failure.code, "LEGAL_SCOPE");
        assert_eq!(failure.kind, FailureKind::Forbidden);
        let narrowed = people_query(None, Some("matter-1"), None, None);
        assert!(people_scope(&scoped, &narrowed, Some((None, None))).is_err());
    }

    #[test]
    fn runtime_health_requires_legal_manage_and_marks_only_old_heartbeats_stale() {
        assert!(
            authorize_read(
                &actor("legal_manager", &[RUNTIME_HEALTH_PERMISSION]),
                &LegalAuxiliaryRead::RuntimeHealth
            )
            .is_ok()
        );
        let failure = authorize_read(
            &actor("legal_manager", &[READ_PERMISSION]),
            &LegalAuxiliaryRead::RuntimeHealth,
        )
        .unwrap_err();
        assert_eq!(failure.code, "PERMISSION_REQUIRED");
        assert_eq!(failure.kind, FailureKind::Forbidden);
        assert_eq!(
            LegalAuxiliaryRead::RuntimeHealth.operation(),
            "legal.runtime-health.read"
        );
        let heartbeat = 1_000_000;
        assert!(!runtime_task_stale(heartbeat, heartbeat));
        assert!(!runtime_task_stale(
            heartbeat,
            heartbeat + STALE_AFTER_MILLIS
        ));
        assert!(runtime_task_stale(
            heartbeat,
            heartbeat + STALE_AFTER_MILLIS + 1
        ));
        assert!(!runtime_task_stale(heartbeat + 1, heartbeat));
    }

    #[test]
    fn runtime_health_feature_predicate_is_code_owned_and_single_bind() {
        assert!(valid_runtime_health_feature_predicate("TRUE"));
        assert!(valid_runtime_health_feature_predicate(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id='x')"
        ));
        for bad in [
            "",
            "TRUE; DROP TABLE legal_items",
            "TRUE -- x",
            "TRUE /* x */",
            "company_id=$1",
            "company_id=?",
            "TRUE OR 1=1",
            &"x".repeat(FEATURE_PREDICATE_MAX + 1),
        ] {
            assert!(
                !valid_runtime_health_feature_predicate(bad),
                "accepted {bad}"
            );
        }
    }

    #[test]
    fn release_acceptance_requires_company_scope_and_a_criterion_permission() {
        assert_eq!(LEGAL_RELEASE_SCOPE_VERSION, "legal-th-operations-v1");
        assert_eq!(LEGAL_RELEASE_CRITERIA.len(), 7);
        let permissions: Vec<&str> = LEGAL_RELEASE_CRITERIA
            .iter()
            .map(|(_, _, _, permission)| *permission)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        assert_eq!(permissions, vec!["legal.manage", "organization.manage"]);
        for permission in RELEASE_ACCEPTANCE_PERMISSIONS {
            assert!(
                authorize_read(
                    &actor("legal_manager", &[permission]),
                    &LegalAuxiliaryRead::ReleaseAcceptance,
                )
                .is_ok()
            );
        }
        // The retained read never required the general Legal read permission.
        let denied = authorize_read(
            &actor("legal_manager", &[READ_PERMISSION]),
            &LegalAuxiliaryRead::ReleaseAcceptance,
        )
        .unwrap_err();
        assert_eq!(denied.code, "RELEASE_REVIEW_AUTHORITY_REQUIRED");
        assert_eq!(denied.message, "A release review assignment is required.");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        let mut scoped = actor("legal_manager", &["legal.manage"]);
        scoped.branch_id = Some(RecordId::new("branch-one").unwrap());
        let denied = authorize_read(&scoped, &LegalAuxiliaryRead::ReleaseAcceptance).unwrap_err();
        assert_eq!(denied.code, "RELEASE_REVIEW_AUTHORITY_REQUIRED");
        assert_eq!(denied.message, "Open the Company workspace.");
        assert_eq!(
            LegalAuxiliaryRead::ReleaseAcceptance.operation(),
            "legal.release-acceptance.read"
        );
    }

    #[test]
    fn legal_release_input_blockers_mirror_the_retained_order() {
        let matching = legal_release_input_blockers(ReleaseInputs {
            revoked_at: None,
            row_scope_version: LEGAL_RELEASE_SCOPE_VERSION,
            row_software_version: "release-1",
            row_configuration_revision: 3,
            row_setup_version: 2,
            software_version: "release-1",
            configuration_revision: 3,
            setup_version: 2,
            setup_accepted: true,
        });
        assert!(matching.is_empty());
        // A zero revocation stamp was falsy in the retained truthiness check.
        assert!(
            legal_release_input_blockers(ReleaseInputs {
                revoked_at: Some(0),
                row_scope_version: LEGAL_RELEASE_SCOPE_VERSION,
                row_software_version: "release-1",
                row_configuration_revision: 3,
                row_setup_version: 2,
                software_version: "release-1",
                configuration_revision: 3,
                setup_version: 2,
                setup_accepted: true,
            })
            .is_empty()
        );
        assert_eq!(
            legal_release_input_blockers(ReleaseInputs {
                revoked_at: Some(7),
                row_scope_version: "other-scope",
                row_software_version: "release-0",
                row_configuration_revision: 1,
                row_setup_version: 1,
                software_version: "unbuilt",
                configuration_revision: 3,
                setup_version: 2,
                setup_accepted: false,
            }),
            vec![
                "Release acceptance was revoked.",
                "Use an isolated production release build for release acceptance.",
                "The release scope changed.",
                "The software build changed.",
                "Material Company configuration changed.",
                "Company setup needs current independent acceptance.",
            ]
        );
    }

    #[test]
    fn register_tables_cover_every_legal_kind_once() {
        assert_eq!(LEGAL_REGISTER_TABLES.len(), 12);
        for (kind, table) in LEGAL_REGISTER_TABLES {
            assert_eq!(register_table(kind), Some(table));
            assert!(table.starts_with("legal_"));
        }
        assert_eq!(register_table("unknown"), None);
        assert_eq!(register_table(""), None);
    }

    #[test]
    fn feature_groups_match_item_kind_and_optional_category() {
        let matter: Vec<&str> = feature_groups("matter", None)
            .iter()
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(matter, vec!["case_event", "schedule", "custody"]);
        assert_eq!(
            feature_groups("matter", Some("schedule")),
            vec![("schedule", "legal_obligation_schedule")]
        );
        assert!(feature_groups("matter", Some("intake")).is_empty());
        assert!(feature_groups("template", None).is_empty());
        assert_eq!(FEATURE_SPECS.len(), 10);
    }

    #[test]
    fn feature_query_applies_retained_bounds() {
        let query = parse_feature_query("item-one", None, None, "").unwrap();
        assert_eq!(query.page, 1);
        let query =
            parse_feature_query("item-one", Some("custody"), Some("10000"), &"x".repeat(200))
                .unwrap();
        assert_eq!(query.page, 10_000);
        for page in ["0", "10001", "1.5", "abc", ""] {
            assert!(
                parse_feature_query("item-one", None, Some(page), "").is_err(),
                "{page}"
            );
        }
        assert!(parse_feature_query("item-one", Some("nope"), None, "").is_err());
        assert!(parse_feature_query("item-one", None, None, &"x".repeat(201)).is_err());
        assert!(parse_feature_query("", None, None, "").is_err());
    }

    #[test]
    fn catchall_reads_carry_retained_permissions_and_operations() {
        let export = LegalAuxiliaryRead::RegisterExport {
            kind: "contract".into(),
        };
        assert!(authorize_read(&actor("legal_manager", &["legal.export"]), &export).is_ok());
        assert!(authorize_read(&actor("legal_manager", &[READ_PERMISSION]), &export).is_err());
        assert_eq!(export.operation(), "legal.register-export.read");
        let hold = LegalAuxiliaryRead::HoldPreview {
            item_id: "item-one".into(),
        };
        assert!(authorize_read(&actor("legal_manager", &["legal.hold"]), &hold).is_ok());
        assert!(authorize_read(&actor("legal_manager", &["legal.export"]), &hold).is_err());
        assert_eq!(hold.operation(), "legal.hold-preview.read");
        for read in [
            LegalAuxiliaryRead::Approval {
                item_id: "i".into(),
            },
            LegalAuxiliaryRead::FeatureDetail {
                item_id: "i".into(),
                category: None,
                page: None,
                search: String::new(),
            },
            LegalAuxiliaryRead::ExecutedCopies {
                item_id: "i".into(),
            },
        ] {
            assert!(
                authorize_read(&actor("legal_manager", &[READ_PERMISSION]), &read).is_ok(),
                "{}",
                read.operation()
            );
        }
        let evidence = LegalAuxiliaryRead::EvidenceBundle {
            item_id: "i".into(),
        };
        assert_eq!(evidence.operation(), "legal.evidence.read");
        assert!(authorize_read(&actor("legal_manager", &["legal.export"]), &evidence).is_ok());
    }

    #[test]
    fn iso8601_matches_date_to_isostring_shape() {
        assert_eq!(iso8601_from_millis(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            iso8601_from_millis(1_794_330_000_000),
            "2026-11-10T17:00:00.000Z"
        );
        assert_eq!(
            iso8601_from_millis(1_794_330_000_123),
            "2026-11-10T17:00:00.123Z"
        );
        assert_eq!(iso8601_from_millis(-1), "1969-12-31T23:59:59.999Z");
    }

    #[test]
    fn search_and_reason_bounds_count_unicode_scalars() {
        assert!(parse_search(&"\u{00e9}".repeat(SEARCH_MAX)).is_ok());
        assert!(parse_search(&"\u{00e9}".repeat(SEARCH_MAX + 1)).is_err());
        assert!(parse_search("\u{00e9}").is_err());
        assert!(validate_reason(&"\u{00e9}".repeat(REASON_MIN)).is_ok());
        assert!(validate_reason(&"\u{00e9}".repeat(REASON_MAX + 1)).is_err());
    }
}
