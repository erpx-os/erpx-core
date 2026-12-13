//! Owner-local native read plans for the Marketing SELECT point-read tail
//! (`G4 / migrate.marketing.read-ports`).
//!
//! A plan carries the byte-exact SQL of a retained TypeScript point read, its
//! ordered binds and the authority facts inlined by that read. This is a
//! registry, not a consumer cutover: no route is mounted, no connection is
//! opened and no TypeScript reader is changed here. The caller runs a bound
//! plan on its own transaction, so the live TypeScript read stays authoritative
//! until G4 retires it. Candidate row locks, Files/Finance/Cross-owner purchase
//! witnesses and composition HTTP mounts are separate retained-authority
//! concerns and are deliberately not recreated.
use erpx_platform_shared_server::public::BusinessError;

/// Operation id a future native owner-read transport will advertise.
pub const OWNER_READ_OPERATION: &str = "marketing.owner-read.v1";

// marketing_assets point reads.
pub const RD_ASSET_POINT: &str = "marketing-asset-point";
pub const RD_ASSET_LIST: &str = "marketing-asset-list";
pub const RD_FORM_SOURCE: &str = "active-form-source";
pub const RD_FORM_PUBLIC: &str = "active-form-public";
pub const RD_FORM_CONTENT_EXISTS: &str = "form-content-exists";
pub const RD_FORM_CONTENT_ROW: &str = "form-content-row";
pub const RD_FORM_LOCK: &str = "form-asset-lock";
pub const RD_FORM_LOCK_VERSIONED: &str = "form-asset-lock-versioned";

// marketing_campaigns / marketing_campaign_costs fact reads.
pub const RD_CAMPAIGN_EXISTS: &str = "campaign-exists";
pub const RD_CAMPAIGN_WITNESS: &str = "campaign-witness";
pub const RD_CAMPAIGN_COST_WITNESS: &str = "campaign-cost-witness";

// sales-marketing settlement package-obligations cross-owner read.
pub const RD_PACKAGE_OBLIGATIONS: &str = "marketing-package-obligations";

// purchase-command prior-receipt point read on the shared command ledger.
pub const RD_COMMAND_RECEIPT_PRIOR: &str = "command-receipt-prior";

// Retired public-submission form row, workspace candidate head and attachment
// source-witness reads.
pub const RD_FORM_ASSET_ROW: &str = "form-asset-row";
pub const RD_CANDIDATE_POINT: &str = "marketing-candidate-point";
pub const RD_ATTACHMENT_SOURCE_ASSET: &str = "marketing-attachment-source-asset";
pub const RD_ATTACHMENT_SOURCE_CAMPAIGN: &str = "marketing-attachment-source-campaign";
pub const RD_SOURCE_EXISTS: &str = "marketing-source-exists";
pub const RD_PUBLIC_SUBMISSION_RECEIPT_WITNESS: &str = "marketing-public-submission-receipt-witness";

// Retired public-form image snapshot reads.
pub const RD_FORM_IMAGE_FORM: &str = "public-form-image-form";
pub const RD_FORM_IMAGE_CONTENT: &str = "public-form-image-content";
pub const RD_FORM_IMAGE_RECEIPT: &str = "public-form-image-receipt";

// Retired attachment image, attachment fact and selected-module point reads.
pub const RD_ATTACHMENT_IMAGE_ASSET: &str = "marketing-attachment-image-asset";
pub const RD_ATTACHMENT_IMAGE_CAMPAIGN: &str = "marketing-attachment-image-campaign";
pub const RD_ATTACHMENT_FACT_ASSET: &str = "marketing-attachment-fact-asset";
pub const RD_ATTACHMENT_FACT_CAMPAIGN: &str = "marketing-attachment-fact-campaign";
pub const RD_MODULE_MEMBER_ALLOWED: &str = "marketing-module-member-allowed";

// Retired purchase-source, record-kind, branch and attachment-reviewer reads.
pub const RD_BRANCHES: &str = "marketing-branches";
pub const RD_PURCHASE_SOURCE_ASSET: &str = "marketing-purchase-source-asset";
pub const RD_PURCHASE_SOURCE_CANDIDATE: &str = "marketing-purchase-source-candidate";
pub const RD_PURCHASE_SOURCE_CAMPAIGN: &str = "marketing-purchase-source-campaign";
pub const RD_PURCHASE_SOURCE_CAMPAIGN_COST: &str = "marketing-purchase-source-campaign-cost";
pub const RD_RECORD_POINT: &str = "marketing-record-point";
pub const RD_ATTACHMENT_REVIEWER: &str = "marketing-attachment-reviewer";
pub const RD_METRIC_SCOPE: &str = "marketing-metric-scope";
pub const RD_SCOPE_RECORDS_READ: &str = "marketing-scope-records-read";
pub const RD_SCOPE_RECORDS_WRITE: &str = "marketing-scope-records-write";
pub const RD_SCOPE_FINANCE_READ: &str = "marketing-scope-finance-read";
pub const RD_SCOPE_HANDOFF_COMMERCE_READ: &str = "marketing-scope-handoff-commerce-read";
pub const RD_SCOPE_HANDOFF_COMMERCE_SALES: &str = "marketing-scope-handoff-commerce-sales";

// Retired workspace pending-candidates list and executive evidence reads.
pub const RD_WORK_PENDING: &str = "marketing-work-pending";
pub const RD_WORK_PENDING_PURCHASED: &str = "marketing-work-pending-purchased";
pub const RD_EVIDENCE_CANDIDATE: &str = "marketing-evidence-candidate";
pub const RD_EVIDENCE_EVENT: &str = "marketing-evidence-event";

// Executive evidence searchRows0 reads (metric x purchased mode x query x cursor).
// Scope channels ride the closed slots in bind order: query on AssetId, event range and
// cursor epoch on CommandId/Operation/ActorId as decimal text, cursor name on
// CampaignId, cursor id on RecordId, and limit+1 on the integer Version channel.
pub const RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_DEFAULT: &str = "marketing-evidence-search-candidate-open-default";
pub const RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_CURSOR: &str = "marketing-evidence-search-candidate-open-cursor";
pub const RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY: &str = "marketing-evidence-search-candidate-open-query";
pub const RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY_CURSOR: &str = "marketing-evidence-search-candidate-open-query-cursor";
pub const RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_DEFAULT: &str = "marketing-evidence-search-candidate-enforced-default";
pub const RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_CURSOR: &str = "marketing-evidence-search-candidate-enforced-cursor";
pub const RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY: &str = "marketing-evidence-search-candidate-enforced-query";
pub const RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY_CURSOR: &str = "marketing-evidence-search-candidate-enforced-query-cursor";
pub const RD_EVIDENCE_SEARCH_EVENT_OPEN_DEFAULT: &str = "marketing-evidence-search-event-open-default";
pub const RD_EVIDENCE_SEARCH_EVENT_OPEN_CURSOR: &str = "marketing-evidence-search-event-open-cursor";
pub const RD_EVIDENCE_SEARCH_EVENT_OPEN_QUERY: &str = "marketing-evidence-search-event-open-query";
pub const RD_EVIDENCE_SEARCH_EVENT_OPEN_QUERY_CURSOR: &str = "marketing-evidence-search-event-open-query-cursor";
pub const RD_EVIDENCE_SEARCH_EVENT_ENFORCED_DEFAULT: &str = "marketing-evidence-search-event-enforced-default";
pub const RD_EVIDENCE_SEARCH_EVENT_ENFORCED_CURSOR: &str = "marketing-evidence-search-event-enforced-cursor";
pub const RD_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY: &str = "marketing-evidence-search-event-enforced-query";
pub const RD_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY_CURSOR: &str = "marketing-evidence-search-event-enforced-query-cursor";
// Retired purchased-work filter read (misc12 census: head permission x visible scope; variable IN list rides WorkIds as a JSON text array, empty list guarded by the caller).
pub const RD_WORK_FILTER_TRUE_TRUE: &str = "marketing-work-filter-true-true";
pub const RD_WORK_FILTER_TRUE_FALSE: &str = "marketing-work-filter-true-false";
pub const RD_WORK_FILTER_FALSE_TRUE: &str = "marketing-work-filter-false-true";
pub const RD_WORK_FILTER_FALSE_FALSE: &str = "marketing-work-filter-false-false";

// Executive metric breakdown reads (misc12 census: mode x metric x collapsed label).
// Open variants serve the plain candidate source; enforced variants inline the
// purchased-history source. Engagement range bounds ride the honest FromMs/ToMs
// epoch-millisecond channels, in bind order after the scope binds.
pub const RD_EXEC_METRIC_CANDIDATE_OPEN_STATUS: &str = "marketing-exec-metric-candidate-open-status";
pub const RD_EXEC_METRIC_CANDIDATE_OPEN_MONTH: &str = "marketing-exec-metric-candidate-open-month";
pub const RD_EXEC_METRIC_CANDIDATE_OPEN_BRANCH: &str = "marketing-exec-metric-candidate-open-branch";
pub const RD_EXEC_METRIC_CANDIDATE_OPEN_DEPARTMENT: &str = "marketing-exec-metric-candidate-open-department";
pub const RD_EXEC_METRIC_ENGAGEMENT_OPEN_STATUS: &str = "marketing-exec-metric-engagement-open-status";
pub const RD_EXEC_METRIC_ENGAGEMENT_OPEN_MONTH: &str = "marketing-exec-metric-engagement-open-month";
pub const RD_EXEC_METRIC_ENGAGEMENT_OPEN_BRANCH: &str = "marketing-exec-metric-engagement-open-branch";
pub const RD_EXEC_METRIC_ENGAGEMENT_OPEN_DEPARTMENT: &str = "marketing-exec-metric-engagement-open-department";
pub const RD_EXEC_METRIC_CANDIDATE_ENFORCED_STATUS: &str = "marketing-exec-metric-candidate-enforced-status";
pub const RD_EXEC_METRIC_CANDIDATE_ENFORCED_MONTH: &str = "marketing-exec-metric-candidate-enforced-month";
pub const RD_EXEC_METRIC_CANDIDATE_ENFORCED_BRANCH: &str = "marketing-exec-metric-candidate-enforced-branch";
pub const RD_EXEC_METRIC_CANDIDATE_ENFORCED_DEPARTMENT: &str = "marketing-exec-metric-candidate-enforced-department";
pub const RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_STATUS: &str = "marketing-exec-metric-engagement-enforced-status";
pub const RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_MONTH: &str = "marketing-exec-metric-engagement-enforced-month";
pub const RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_BRANCH: &str = "marketing-exec-metric-engagement-enforced-branch";
pub const RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_DEPARTMENT: &str = "marketing-exec-metric-engagement-enforced-department";

/// Fixed caller-unit locks retired from TypeScript `LOCK TABLE`/`FOR SHARE`.
pub const LK_ATTACHMENT_READ: &str = "marketing-lock-attachment-read";
pub const LK_PACKAGE_OBLIGATION: &str = "marketing-lock-package-obligation";
pub const LK_PUBLIC_FORM_READ: &str = "marketing-lock-public-form-read";
pub const LK_PURCHASE: &str = "marketing-lock-purchase";
pub const LK_FORM_CONTENT: &str = "marketing-lock-form-content";
pub const LK_FORM_VERSIONED: &str = "marketing-lock-form-versioned";
pub const LK_CRM_PURCHASE_SOURCE_READ: &str = "marketing-lock-crm-purchase-source-read";

/// A bind position in a planned statement, in wire order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindField {
    AssetId,
    CompanyId,
    /// Active-form / form-content version; bound as a PG integer.
    Version,
    CampaignId,
    CommandId,
    Operation,
    RecordId,
    ActorId,
    /// Public form submission key for the receipt image snapshot.
    SubmissionKey,
    /// Work assignment id for the selected Marketing module probe.
    AssignmentId,
    UserId,
    Role,
    /// Nullable scope node; absent binds SQL `NULL`.
    BranchId,
    /// Nullable scope node; absent binds SQL `NULL`.
    DepartmentId,
    /// Purchased-work candidate ids as a JSON text array (`workIds` channel);
    /// the caller guarantees a non-empty deduplicated list.
    WorkIds,
    /// Executive engagement range lower bound, epoch milliseconds; bound as a PG integer.
    FromMs,
    /// Executive engagement range upper bound (exclusive), epoch milliseconds; bound as a PG integer.
    ToMs,
}

/// Scope facts a kind needs from its caller before its plan can be bound.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScopeRequirement {
    pub asset: bool,
    pub company: bool,
    pub version: bool,
    pub campaign: bool,
    pub command: bool,
    pub operation: bool,
    pub record: bool,
    pub actor: bool,
    pub submission: bool,
    pub assignment: bool,
}

/// One caller-unit read plan: exact SQL, ordered binds and the retained
/// authority facts that must survive a later cutover.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReadPlan {
    pub kind: &'static str,
    pub caller: &'static str,
    pub sql: &'static str,
    pub binds: &'static [BindField],
    pub scope: ScopeRequirement,
    /// Cross-owner fragments inlined verbatim by the TypeScript authority.
    /// These point reads are owner-local, so every plan has an empty set.
    pub cross_owner: &'static [&'static str],
    /// Source tables the retained TypeScript caller still reads.
    pub authority: &'static str,
}

// Verbatim statements emitted by the retained TypeScript helpers. Keeping them
// as literals lets a parity test check them against the live source and run
// both sides on one transaction.
const PLAN_ASSET_POINT: &str = "SELECT * FROM marketing_assets WHERE id=? AND company_id=?";
const PLAN_ASSET_LIST: &str =
    "SELECT * FROM marketing_assets WHERE company_id=? ORDER BY updated_at DESC";
const PLAN_FORM_SOURCE: &str = "SELECT configuration_json FROM marketing_assets WHERE id=? AND company_id=? AND version=? AND kind='form' AND status='active'";
const PLAN_FORM_PUBLIC: &str = "SELECT id,company_id,name,version,preview_json,configuration_json FROM marketing_assets WHERE id=? AND kind='form' AND status='active'";
const PLAN_FORM_CONTENT_EXISTS: &str = "SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?";
const PLAN_FORM_CONTENT_ROW: &str = "SELECT id,version,preview_json FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?";
// Lock heads owned by the native registry; the FOR SHARE tail stays in the
// caller so the row lock is acquired on the caller's own transaction.
const PLAN_FORM_LOCK: &str = "SELECT id FROM marketing_assets WHERE id=? AND company_id=?";
const PLAN_FORM_LOCK_VERSIONED: &str = "SELECT id FROM marketing_assets WHERE id=? AND company_id=? AND version=? AND status='active'";
const PLAN_CAMPAIGN_EXISTS: &str = "SELECT 1 FROM marketing_campaigns WHERE id=? AND company_id=?";
const PLAN_CAMPAIGN_WITNESS: &str = "SELECT campaign.id,campaign.company_id,NULL::text branch_id,NULL::text department_id,to_jsonb(campaign) witness FROM marketing_campaigns campaign";
const PLAN_CAMPAIGN_COST_WITNESS: &str = "SELECT cost.id,cost.company_id,NULL::text branch_id,NULL::text department_id,to_jsonb(cost) witness FROM marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id";
const PLAN_COMMAND_RECEIPT_PRIOR: &str = "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?";
const PLAN_FORM_ASSET_ROW: &str =
    "SELECT id,company_id,version,status,configuration_json FROM marketing_assets WHERE id=? AND company_id=? AND kind='form'";
// The trailing space is the unlocked tail bytes of the retained caller; the
// candidate handoff caller appends `FOR UPDATE` to this head on its own unit.
const PLAN_CANDIDATE_POINT: &str =
    "SELECT * FROM marketing_lead_candidates WHERE id=? AND company_id=? ";
const PLAN_ATTACHMENT_SOURCE_ASSET: &str = "SELECT (to_jsonb(source)-'version'-'updated_at')::text witness FROM marketing_assets source WHERE source.id=? AND source.company_id=?";
const PLAN_ATTACHMENT_SOURCE_CAMPAIGN: &str = "SELECT (to_jsonb(source)-'version'-'updated_at')::text witness FROM marketing_campaigns source WHERE source.id=? AND source.company_id=?";
const PLAN_SOURCE_EXISTS: &str = "SELECT 1 FROM (SELECT id FROM marketing_assets UNION ALL SELECT id FROM marketing_lead_candidates UNION ALL SELECT id FROM marketing_campaigns UNION ALL SELECT id FROM marketing_campaign_costs) actual WHERE id=?";
const PLAN_FORM_IMAGE_FORM: &str = "SELECT company_id,status,configuration_json,to_jsonb(form)::text image FROM marketing_assets form WHERE id=? AND kind='form'";
const PLAN_FORM_IMAGE_CONTENT: &str = "SELECT to_jsonb(content)::text image FROM marketing_assets content WHERE id=? AND company_id=? AND kind='content'";
const PLAN_FORM_IMAGE_RECEIPT: &str = concat!(
    "SELECT jsonb_build_array(to_jsonb(receipt),to_jsonb(candidate),to_jsonb(activated),to_jsonb(submission))::text image FROM marketing_public_receipts receipt\n",
    " JOIN marketing_lead_candidates candidate ON candidate.id=receipt.candidate_id AND candidate.company_id=? AND candidate.form_id=?\n",
    " JOIN marketing_asset_events activated ON activated.asset_id=candidate.form_id AND activated.version=candidate.form_version AND activated.action='activate' AND activated.status='active'\n",
    " JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'\n",
    " WHERE receipt.key=?"
);
const PLAN_ATTACHMENT_IMAGE_ASSET: &str = "SELECT to_jsonb(source)::text image FROM marketing_assets source WHERE source.id=? AND source.company_id=?";
const PLAN_ATTACHMENT_IMAGE_CAMPAIGN: &str = "SELECT to_jsonb(source)::text image FROM marketing_campaigns source WHERE source.id=? AND source.company_id=?";
const PLAN_ATTACHMENT_FACT_ASSET: &str = "SELECT company_id,NULL::text branch_id,NULL::text department_id,version,kind FROM marketing_assets WHERE id=? AND company_id=?";
const PLAN_ATTACHMENT_FACT_CAMPAIGN: &str = "SELECT company_id,version FROM marketing_campaigns WHERE id=? AND company_id=?";
const PLAN_MODULE_MEMBER_ALLOWED: &str =
    "SELECT (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text)) allowed FROM assignments WHERE id=?";

// Verbatim cross-owner fragments from `crm-purchase-sources.ts` and
// `package-obligations.ts`. Macros (not named consts) let `concat!` compose the
// byte-exact statement the TypeScript authority executed before retirement.
macro_rules! crm_candidates {
    () => {
        concat!(
            "SELECT candidate.* FROM marketing_lead_candidates candidate\n JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version\n JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'\n JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'\n WHERE length(trim(candidate.consent_evidence))>=3"
        )
    };
}
macro_rules! candidate_sources {
    () => {
        concat!(
            "SELECT c.*,valid.id IS NOT NULL AND EXISTS(SELECT 1 FROM marketing_assets form JOIN marketing_asset_events activated ON activated.asset_id=form.id AND activated.version=c.form_version AND activated.action='activate' AND activated.actor_id<>form.created_by JOIN command_receipts command ON activated.id='marketing-asset-event-'||command.command_id AND command.operation='marketing.asset.activate' AND command.record_id=form.id AND command.actor_id=activated.actor_id AND command.authority_json::jsonb->>'companyId'=c.company_id WHERE form.id=c.form_id AND form.company_id=c.company_id) source_valid FROM marketing_lead_candidates c LEFT JOIN (",
            crm_candidates!(),
            ") valid ON valid.id=c.id AND valid.company_id=c.company_id"
        )
    };
}
macro_rules! package_obligations {
    () => {
        concat!(
            "WITH scope AS(SELECT ?::text company_id)\n SELECT 'asset' kind,a.id,to_jsonb(a) fact,a.status IN ('draft','active') OR NOT EXISTS(SELECT 1 FROM marketing_asset_events event WHERE event.asset_id=a.id AND event.version<=a.version AND event.status=a.status AND event.action=CASE a.status WHEN 'retired' THEN 'retire' WHEN 'rejected' THEN 'reject' END AND event.actor_id=a.reviewed_by AND (a.status<>'rejected' OR event.actor_id<>a.created_by) AND EXISTS(SELECT 1 FROM command_receipts command WHERE event.id='marketing-asset-event-'||command.command_id AND command.record_id=a.id AND command.operation='marketing.asset.'||event.action AND command.actor_id=event.actor_id AND command.authority_json::jsonb->>'companyId'=a.company_id AND command.result_json::jsonb->>'status'=a.status AND command.result_json::jsonb->>'version'=event.version::text)) pending FROM marketing_assets a,scope WHERE a.company_id=scope.company_id\n UNION ALL SELECT 'provider-callback-unresolved',a.id,to_jsonb(a),true FROM marketing_assets a,scope WHERE a.company_id=scope.company_id AND a.kind IN ('provider','domain') AND EXISTS(SELECT 1 FROM marketing_asset_events event WHERE event.asset_id=a.id AND event.action='activate')\n UNION ALL SELECT 'candidate',c.id,to_jsonb(c),NOT c.source_valid OR c.status<>'handed_off' FROM (",
            candidate_sources!(),
            ") c,scope WHERE c.company_id=scope.company_id\n UNION ALL SELECT 'campaign',c.id,to_jsonb(c),false FROM marketing_campaigns c,scope WHERE c.company_id=scope.company_id\n UNION ALL SELECT 'campaign-cost-source',c.id,to_jsonb(c),NOT EXISTS(SELECT 1 FROM marketing_campaigns campaign WHERE campaign.id=c.campaign_id AND campaign.company_id=c.company_id) FROM marketing_campaign_costs c,scope WHERE c.company_id=scope.company_id\n UNION ALL SELECT 'public-receipt',receipt.key,to_jsonb(receipt),NOT c.source_valid OR receipt.request_hash!~'^[a-f0-9]{64}$' OR receipt.created_at<>c.created_at FROM marketing_public_receipts receipt JOIN (",
            candidate_sources!(),
            ") c ON c.id=receipt.candidate_id CROSS JOIN scope WHERE c.company_id=scope.company_id ORDER BY kind,id"
        )
    };
}
const PLAN_PACKAGE_OBLIGATIONS: &str = package_obligations!();
const PLAN_PUBLIC_SUBMISSION_RECEIPT_WITNESS: &str = concat!(
    "SELECT 1 FROM marketing_public_receipts receipt JOIN (",
    crm_candidates!(),
    ") candidate ON candidate.id=receipt.candidate_id WHERE receipt.key=? AND candidate.company_id=? AND candidate.form_id=? AND candidate.form_version=?"
);

// Verbatim purchase-source projections from `marketingPurchaseRowsSql`. The
// candidate arm reuses `crm_candidates!` so its captured consent witness stays
// byte-identical to the retired TypeScript renderer.
macro_rules! purchase_asset_rows {
    () => {
        "SELECT asset.id,asset.company_id,NULL::text branch_id,NULL::text department_id,(to_jsonb(asset)-'status'-'reviewed_by'-'version'-'updated_at') witness FROM marketing_assets asset"
    };
}
macro_rules! purchase_candidate_rows {
    () => {
        concat!(
            "SELECT candidate.id,candidate.company_id,candidate.branch_id,candidate.department_id,(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at') witness FROM (",
            crm_candidates!(),
            ") candidate"
        )
    };
}
macro_rules! purchase_campaign_rows {
    () => {
        "SELECT campaign.id,campaign.company_id,NULL::text branch_id,NULL::text department_id,to_jsonb(campaign) witness FROM marketing_campaigns campaign"
    };
}
macro_rules! purchase_campaign_cost_rows {
    () => {
        "SELECT cost.id,cost.company_id,NULL::text branch_id,NULL::text department_id,to_jsonb(cost) witness FROM marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id"
    };
}
macro_rules! purchase_source {
    ($rows:expr) => {
        concat!(
            "SELECT id,company_id,branch_id,department_id,witness::text witness FROM (",
            $rows,
            ") actual WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id IS NULL OR department_id=?)"
        )
    };
}
const PLAN_PURCHASE_SOURCE_ASSET: &str = purchase_source!(purchase_asset_rows!());
const PLAN_PURCHASE_SOURCE_CANDIDATE: &str = purchase_source!(purchase_candidate_rows!());
const PLAN_PURCHASE_SOURCE_CAMPAIGN: &str = purchase_source!(purchase_campaign_rows!());
const PLAN_PURCHASE_SOURCE_CAMPAIGN_COST: &str = purchase_source!(purchase_campaign_cost_rows!());
const PLAN_RECORD_POINT: &str = concat!(
    "SELECT kind FROM (SELECT asset.id,'asset' kind,asset.company_id,asset.branch_id,asset.department_id FROM (",
    purchase_asset_rows!(),
    ") asset UNION ALL SELECT candidate.id,'candidate',candidate.company_id,candidate.branch_id,candidate.department_id FROM (",
    purchase_candidate_rows!(),
    ") candidate UNION ALL SELECT id,'campaign',company_id,NULL,NULL FROM marketing_campaigns UNION ALL SELECT cost.id,'campaign-cost',cost.company_id,NULL,NULL FROM marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id) actual WHERE id=? AND company_id=?"
);
macro_rules! organization_nodes {
    () => {
        "SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes"
    };
}
const ORG_NODES: &str = organization_nodes!();
const PLAN_BRANCHES: &str = concat!(
    "SELECT id,display_name name FROM (",
    organization_nodes!(),
    ") organization_nodes WHERE company_id=? AND kind IN ('branch','headquarters') AND status='active' AND (?::text IS NULL OR id=?) ORDER BY display_name"
);

// Verbatim identity-access assignment predicates inlined by the retired actor
// scope guard. The alias and permission are closed owner variants.
macro_rules! assignment_read {
    ($alias:literal, $permission:literal) => {
        concat!(
            "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=", $alias, ".company_id\n",
            "    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
            "    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n",
            "    AND iam_role_allows(g.role,g.company_id,'", $permission, "')\n",
            "    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=", $alias, ".branch_id OR g.scope_kind='department' AND g.scope_node_id=", $alias, ".department_id))"
        )
    };
}
macro_rules! actor_scope {
    () => {
        "(SELECT ?::text company_id,?::text branch_id,?::text department_id)"
    };
}
const PLAN_ATTACHMENT_REVIEWER: &str = concat!(
    "SELECT (",
    assignment_read!("marketing_file_review", "records.review"),
    " OR ",
    assignment_read!("marketing_file_review", "commerce.approve"),
    ") allowed FROM ",
    actor_scope!(),
    " marketing_file_review"
);
pub(crate) const PLAN_ATTACHMENT_REVIEWER_GUARD: &str = concat!(
    "(SELECT (",
    assignment_read!("marketing_file_review", "records.review"),
    " OR ",
    assignment_read!("marketing_file_review", "commerce.approve"),
    ") FROM ",
    actor_scope!(),
    " marketing_file_review)"
);
pub(crate) const PLAN_FILE_AUTHORITY_GUARD: &str = concat!(
    "(SELECT ",
    assignment_read!("marketing_file_scope", "records.write"),
    " FROM ",
    actor_scope!(),
    " marketing_file_scope)"
);
const PLAN_METRIC_SCOPE: &str = concat!(
    "SELECT ",
    assignment_read!("marketing_metric_scope", "records.read"),
    " AND EXISTS(SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text))) allowed FROM ",
    actor_scope!(),
    " marketing_metric_scope"
);
const PLAN_SCOPE_RECORDS_READ: &str = concat!(
    "SELECT ", assignment_read!("marketing_scope", "records.read"), " allowed FROM ", actor_scope!(), " marketing_scope"
);
const PLAN_SCOPE_RECORDS_WRITE: &str = concat!(
    "SELECT ", assignment_read!("marketing_scope", "records.write"), " allowed FROM ", actor_scope!(), " marketing_scope"
);
const PLAN_SCOPE_FINANCE_READ: &str = concat!(
    "SELECT ", assignment_read!("marketing_scope", "finance.read"), " allowed FROM ", actor_scope!(), " marketing_scope"
);
const PLAN_SCOPE_HANDOFF_COMMERCE_READ: &str = concat!(
    "SELECT ", assignment_read!("marketing_handoff", "commerce.read"), " allowed FROM ", actor_scope!(), " marketing_handoff"
);
const PLAN_SCOPE_HANDOFF_COMMERCE_SALES: &str = concat!(
    "SELECT ", assignment_read!("marketing_handoff", "commerce.sales"), " allowed FROM ", actor_scope!(), " marketing_handoff"
);
const PLAN_WORK_PENDING: &str =
    "SELECT * FROM marketing_lead_candidates WHERE company_id=? AND true AND status='pending' AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) ORDER BY updated_at DESC";
const PLAN_WORK_PENDING_PURCHASED: &str = concat!(
    "SELECT * FROM marketing_lead_candidates WHERE company_id=? AND EXISTS(SELECT 1 FROM (",
    purchase_candidate_rows!(),
    ") native_candidate WHERE native_candidate.id=marketing_lead_candidates.id AND native_candidate.company_id=marketing_lead_candidates.company_id) AND status='pending' AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) ORDER BY updated_at DESC"
);
const PLAN_EVIDENCE_CANDIDATE: &str = concat!(
    "SELECT c.id,c.contact_name,c.status,c.form_version,c.version,c.created_at,c.updated_at,c.branch_id,c.department_id,f.name form_name\n",
    "      FROM marketing_lead_candidates c JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n",
    "      WHERE c.id=? AND c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) LIMIT 1"
);
const PLAN_EVIDENCE_EVENT: &str = concat!(
    "SELECT e.id,e.candidate_id,e.event_type,e.channel,e.version event_version,e.created_at,c.contact_name,c.status candidate_status,c.version candidate_version,c.branch_id,c.department_id,f.name form_name\n",
    "      FROM marketing_engagement_events e JOIN marketing_lead_candidates c ON c.id=e.candidate_id JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n",
    "    WHERE e.id=? AND c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)\n",
    "      AND e.created_at>=? AND e.created_at<? LIMIT 1"
);

// Verbatim purchased-history source of the enforced evidence-search variants:
// the metric clock frame wraps the CRM candidate witness, the records.read
// assignment guard and the sales.marketing history predicate.
macro_rules! sales_marketing_history_predicate {
    ($company:literal, $now:literal) => {
        concat!(
            "((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=", $company, " AND starts_at<=", $now, " AND state<>'inactive'\n",
            "      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=", $company, " AND retained_at<=", $now, "\n",
            "        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=", $company, " AND starts_at<=", $now, " AND state<>'inactive'\n",
            "      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=", $company, " AND retained_at<=", $now, "\n",
            "        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1))))",
        )
    };
}
macro_rules! evidence_search_purchased_predicate {
    () => {
        sales_marketing_history_predicate!(
            "marketing_metric_owned.company_id",
            "marketing_metric_clock.now_ms"
        )
    };
}
macro_rules! evidence_search_candidate_source_open {
    () => { "(SELECT * FROM marketing_lead_candidates)" };
}
macro_rules! evidence_search_candidate_source_enforced {
    () => {
        concat!(
            "(WITH marketing_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT marketing_metric_owned.* FROM (",
            crm_candidates!(),
            ") marketing_metric_owned CROSS JOIN marketing_metric_clock WHERE ",
            assignment_read!("marketing_metric_owned", "records.read"),
            " AND ",
            evidence_search_purchased_predicate!(),
            " AND ",
            "EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text))))"
        )
    };
}
const PLAN_EVIDENCE_SEARCH_CANDIDATE_OPEN_DEFAULT: &str = concat!(
    "SELECT c.id,c.contact_name,c.status,c.form_version,c.version,c.created_at,c.updated_at,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    evidence_search_candidate_source_open!(),
    " c JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)",
    " ORDER BY c.contact_name,c.id LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_CANDIDATE_OPEN_CURSOR: &str = concat!(
    "SELECT c.id,c.contact_name,c.status,c.form_version,c.version,c.created_at,c.updated_at,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    evidence_search_candidate_source_open!(),
    " c JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)",
    " AND (c.contact_name>? OR (c.contact_name=? AND c.id>?))",
    " ORDER BY c.contact_name,c.id LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY: &str = concat!(
    "SELECT c.id,c.contact_name,c.status,c.form_version,c.version,c.created_at,c.updated_at,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    evidence_search_candidate_source_open!(),
    " c JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)",
    " AND (position(lower(?) in lower(c.contact_name))>0 OR position(lower(?) in lower(f.name))>0\n        OR position(lower(?) in lower(c.status))>0 OR position(lower(?) in to_char(to_timestamp(c.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)",
    " ORDER BY c.contact_name,c.id LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY_CURSOR: &str = concat!(
    "SELECT c.id,c.contact_name,c.status,c.form_version,c.version,c.created_at,c.updated_at,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    evidence_search_candidate_source_open!(),
    " c JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)",
    " AND (position(lower(?) in lower(c.contact_name))>0 OR position(lower(?) in lower(f.name))>0\n        OR position(lower(?) in lower(c.status))>0 OR position(lower(?) in to_char(to_timestamp(c.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)",
    " AND (c.contact_name>? OR (c.contact_name=? AND c.id>?))",
    " ORDER BY c.contact_name,c.id LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_DEFAULT: &str = concat!(
    "SELECT c.id,c.contact_name,c.status,c.form_version,c.version,c.created_at,c.updated_at,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    evidence_search_candidate_source_enforced!(),
    " c JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)",
    " ORDER BY c.contact_name,c.id LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_CURSOR: &str = concat!(
    "SELECT c.id,c.contact_name,c.status,c.form_version,c.version,c.created_at,c.updated_at,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    evidence_search_candidate_source_enforced!(),
    " c JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)",
    " AND (c.contact_name>? OR (c.contact_name=? AND c.id>?))",
    " ORDER BY c.contact_name,c.id LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY: &str = concat!(
    "SELECT c.id,c.contact_name,c.status,c.form_version,c.version,c.created_at,c.updated_at,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    evidence_search_candidate_source_enforced!(),
    " c JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)",
    " AND (position(lower(?) in lower(c.contact_name))>0 OR position(lower(?) in lower(f.name))>0\n        OR position(lower(?) in lower(c.status))>0 OR position(lower(?) in to_char(to_timestamp(c.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)",
    " ORDER BY c.contact_name,c.id LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY_CURSOR: &str = concat!(
    "SELECT c.id,c.contact_name,c.status,c.form_version,c.version,c.created_at,c.updated_at,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    evidence_search_candidate_source_enforced!(),
    " c JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)",
    " AND (position(lower(?) in lower(c.contact_name))>0 OR position(lower(?) in lower(f.name))>0\n        OR position(lower(?) in lower(c.status))>0 OR position(lower(?) in to_char(to_timestamp(c.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)",
    " AND (c.contact_name>? OR (c.contact_name=? AND c.id>?))",
    " ORDER BY c.contact_name,c.id LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_EVENT_OPEN_DEFAULT: &str = concat!(
    "SELECT e.id,e.candidate_id,e.event_type,e.channel,e.version event_version,e.created_at,c.contact_name,c.status candidate_status,c.version candidate_version,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    "marketing_engagement_events e JOIN ",
    evidence_search_candidate_source_open!(),
    " c ON c.id=e.candidate_id JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<?",
    " ORDER BY e.created_at DESC,e.id DESC LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_EVENT_OPEN_CURSOR: &str = concat!(
    "SELECT e.id,e.candidate_id,e.event_type,e.channel,e.version event_version,e.created_at,c.contact_name,c.status candidate_status,c.version candidate_version,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    "marketing_engagement_events e JOIN ",
    evidence_search_candidate_source_open!(),
    " c ON c.id=e.candidate_id JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<?",
    " AND (e.created_at<? OR (e.created_at=? AND e.id<?))",
    " ORDER BY e.created_at DESC,e.id DESC LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_EVENT_OPEN_QUERY: &str = concat!(
    "SELECT e.id,e.candidate_id,e.event_type,e.channel,e.version event_version,e.created_at,c.contact_name,c.status candidate_status,c.version candidate_version,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    "marketing_engagement_events e JOIN ",
    evidence_search_candidate_source_open!(),
    " c ON c.id=e.candidate_id JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<?",
    " AND (position(lower(?) in lower(c.contact_name))>0 OR position(lower(?) in lower(f.name))>0\n        OR position(lower(?) in lower(e.event_type))>0 OR position(lower(?) in lower(e.channel))>0\n        OR position(lower(?) in to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)",
    " ORDER BY e.created_at DESC,e.id DESC LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_EVENT_OPEN_QUERY_CURSOR: &str = concat!(
    "SELECT e.id,e.candidate_id,e.event_type,e.channel,e.version event_version,e.created_at,c.contact_name,c.status candidate_status,c.version candidate_version,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    "marketing_engagement_events e JOIN ",
    evidence_search_candidate_source_open!(),
    " c ON c.id=e.candidate_id JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<?",
    " AND (position(lower(?) in lower(c.contact_name))>0 OR position(lower(?) in lower(f.name))>0\n        OR position(lower(?) in lower(e.event_type))>0 OR position(lower(?) in lower(e.channel))>0\n        OR position(lower(?) in to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)",
    " AND (e.created_at<? OR (e.created_at=? AND e.id<?))",
    " ORDER BY e.created_at DESC,e.id DESC LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_EVENT_ENFORCED_DEFAULT: &str = concat!(
    "SELECT e.id,e.candidate_id,e.event_type,e.channel,e.version event_version,e.created_at,c.contact_name,c.status candidate_status,c.version candidate_version,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    "marketing_engagement_events e JOIN ",
    evidence_search_candidate_source_enforced!(),
    " c ON c.id=e.candidate_id JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<?",
    " ORDER BY e.created_at DESC,e.id DESC LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_EVENT_ENFORCED_CURSOR: &str = concat!(
    "SELECT e.id,e.candidate_id,e.event_type,e.channel,e.version event_version,e.created_at,c.contact_name,c.status candidate_status,c.version candidate_version,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    "marketing_engagement_events e JOIN ",
    evidence_search_candidate_source_enforced!(),
    " c ON c.id=e.candidate_id JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<?",
    " AND (e.created_at<? OR (e.created_at=? AND e.id<?))",
    " ORDER BY e.created_at DESC,e.id DESC LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY: &str = concat!(
    "SELECT e.id,e.candidate_id,e.event_type,e.channel,e.version event_version,e.created_at,c.contact_name,c.status candidate_status,c.version candidate_version,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    "marketing_engagement_events e JOIN ",
    evidence_search_candidate_source_enforced!(),
    " c ON c.id=e.candidate_id JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<?",
    " AND (position(lower(?) in lower(c.contact_name))>0 OR position(lower(?) in lower(f.name))>0\n        OR position(lower(?) in lower(e.event_type))>0 OR position(lower(?) in lower(e.channel))>0\n        OR position(lower(?) in to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)",
    " ORDER BY e.created_at DESC,e.id DESC LIMIT ?"
);
const PLAN_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY_CURSOR: &str = concat!(
    "SELECT e.id,e.candidate_id,e.event_type,e.channel,e.version event_version,e.created_at,c.contact_name,c.status candidate_status,c.version candidate_version,c.branch_id,c.department_id,f.name form_name\n      FROM ",
    "marketing_engagement_events e JOIN ",
    evidence_search_candidate_source_enforced!(),
    " c ON c.id=e.candidate_id JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<?",
    " AND (position(lower(?) in lower(c.contact_name))>0 OR position(lower(?) in lower(f.name))>0\n        OR position(lower(?) in lower(e.event_type))>0 OR position(lower(?) in lower(e.channel))>0\n        OR position(lower(?) in to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)",
    " AND (e.created_at<? OR (e.created_at=? AND e.id<?))",
    " ORDER BY e.created_at DESC,e.id DESC LIMIT ?"
);

// Verbatim executive-metric breakdown statements rendered by the retired
// TypeScript composition from the plain/purchased candidate sources, the
// closed label variants and the company/branch/department scope predicate.
const PLAN_RD_EXEC_METRIC_CANDIDATE_OPEN_STATUS: &str = r#"SELECT c.status label,count(*)::text value FROM (SELECT * FROM marketing_lead_candidates) c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_CANDIDATE_OPEN_MONTH: &str = r#"SELECT to_char(to_timestamp(c.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM (SELECT * FROM marketing_lead_candidates) c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_CANDIDATE_OPEN_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=c.branch_id AND n.company_id=c.company_id),'Branch') label,count(*)::text value FROM (SELECT * FROM marketing_lead_candidates) c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_CANDIDATE_OPEN_DEPARTMENT: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=c.department_id AND n.company_id=c.company_id),'Unassigned') label,count(*)::text value FROM (SELECT * FROM marketing_lead_candidates) c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_ENGAGEMENT_OPEN_STATUS: &str = r#"SELECT e.event_type label,count(*)::text value FROM marketing_engagement_events e JOIN (SELECT * FROM marketing_lead_candidates) c ON c.id=e.candidate_id WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_ENGAGEMENT_OPEN_MONTH: &str = r#"SELECT to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM marketing_engagement_events e JOIN (SELECT * FROM marketing_lead_candidates) c ON c.id=e.candidate_id WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_ENGAGEMENT_OPEN_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=c.branch_id AND n.company_id=c.company_id),'Branch') label,count(*)::text value FROM marketing_engagement_events e JOIN (SELECT * FROM marketing_lead_candidates) c ON c.id=e.candidate_id WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_ENGAGEMENT_OPEN_DEPARTMENT: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=c.department_id AND n.company_id=c.company_id),'Unassigned') label,count(*)::text value FROM marketing_engagement_events e JOIN (SELECT * FROM marketing_lead_candidates) c ON c.id=e.candidate_id WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_CANDIDATE_ENFORCED_STATUS: &str = r#"SELECT c.status label,count(*)::text value FROM (WITH marketing_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT marketing_metric_owned.* FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) marketing_metric_owned CROSS JOIN marketing_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1)))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text)))) c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_CANDIDATE_ENFORCED_MONTH: &str = r#"SELECT to_char(to_timestamp(c.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM (WITH marketing_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT marketing_metric_owned.* FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) marketing_metric_owned CROSS JOIN marketing_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1)))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text)))) c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_CANDIDATE_ENFORCED_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=c.branch_id AND n.company_id=c.company_id),'Branch') label,count(*)::text value FROM (WITH marketing_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT marketing_metric_owned.* FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) marketing_metric_owned CROSS JOIN marketing_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1)))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text)))) c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_CANDIDATE_ENFORCED_DEPARTMENT: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=c.department_id AND n.company_id=c.company_id),'Unassigned') label,count(*)::text value FROM (WITH marketing_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT marketing_metric_owned.* FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) marketing_metric_owned CROSS JOIN marketing_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1)))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text)))) c WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_STATUS: &str = r#"SELECT e.event_type label,count(*)::text value FROM marketing_engagement_events e JOIN (WITH marketing_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT marketing_metric_owned.* FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) marketing_metric_owned CROSS JOIN marketing_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1)))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text)))) c ON c.id=e.candidate_id WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_MONTH: &str = r#"SELECT to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM marketing_engagement_events e JOIN (WITH marketing_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT marketing_metric_owned.* FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) marketing_metric_owned CROSS JOIN marketing_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1)))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text)))) c ON c.id=e.candidate_id WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=c.branch_id AND n.company_id=c.company_id),'Branch') label,count(*)::text value FROM marketing_engagement_events e JOIN (WITH marketing_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT marketing_metric_owned.* FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) marketing_metric_owned CROSS JOIN marketing_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1)))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text)))) c ON c.id=e.candidate_id WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_DEPARTMENT: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=c.department_id AND n.company_id=c.company_id),'Unassigned') label,count(*)::text value FROM marketing_engagement_events e JOIN (WITH marketing_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT marketing_metric_owned.* FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) marketing_metric_owned CROSS JOIN marketing_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_metric_owned.company_id AND starts_at<=marketing_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_metric_owned.company_id AND retained_at<=marketing_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1)))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text)))) c ON c.id=e.candidate_id WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1"#;
const NO_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: false,
    company: false,
    version: false,
    campaign: false,
    command: false,
    operation: false,
    record: false,
    actor: false,
    submission: false,
    assignment: false,
};
const COMPANY_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: false,
    company: true,
    version: false,
    campaign: false,
    command: false,
    operation: false,
    record: false,
    actor: false,
    submission: false,
    assignment: false,
};
const ASSET_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: true,
    company: true,
    version: false,
    campaign: false,
    command: false,
    operation: false,
    record: false,
    actor: false,
    submission: false,
    assignment: false,
};
const FORM_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: true,
    company: true,
    version: true,
    campaign: false,
    command: false,
    operation: false,
    record: false,
    actor: false,
    submission: false,
    assignment: false,
};
const PUBLIC_FORM_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: true,
    company: false,
    version: false,
    campaign: false,
    command: false,
    operation: false,
    record: false,
    actor: false,
    submission: false,
    assignment: false,
};
const CAMPAIGN_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: false,
    company: true,
    version: false,
    campaign: true,
    command: false,
    operation: false,
    record: false,
    actor: false,
    submission: false,
    assignment: false,
};
const RECEIPT_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: false,
    company: true,
    version: false,
    campaign: false,
    command: true,
    operation: true,
    record: true,
    actor: true,
    submission: false,
    assignment: false,
};
const RECORD_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: false,
    company: true,
    version: false,
    campaign: false,
    command: false,
    operation: false,
    record: true,
    actor: false,
    submission: false,
    assignment: false,
};
const RECORD_ONLY_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: false,
    company: false,
    version: false,
    campaign: false,
    command: false,
    operation: false,
    record: true,
    actor: false,
    submission: false,
    assignment: false,
};
const ASSIGNMENT_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: false,
    company: false,
    version: false,
    campaign: false,
    command: false,
    operation: false,
    record: false,
    actor: false,
    submission: false,
    assignment: true,
};
const WORK_FILTER_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: false,
    company: true,
    version: false,
    campaign: false,
    command: false,
    operation: false,
    record: false,
    actor: false,
    submission: false,
    assignment: true,
};
const FORM_IMAGE_RECEIPT_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: true,
    company: true,
    version: false,
    campaign: false,
    command: false,
    operation: false,
    record: false,
    actor: false,
    submission: true,
    assignment: false,
};
const PUBLIC_SUBMISSION_RECEIPT_WITNESS_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: true,
    company: true,
    version: true,
    campaign: false,
    command: false,
    operation: false,
    record: false,
    actor: false,
    submission: true,
    assignment: false,
};

const ASSET_TABLES: &str = "marketing_assets";
const CAMPAIGN_TABLES: &str = "marketing_campaigns,marketing_campaign_costs";
const PKG_TABLES: &str = "marketing_assets,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_campaigns,marketing_campaign_costs,marketing_touches,marketing_public_receipts,marketing_public_limits,command_receipts";
const PKG_CROSS: &[&str] = &["command_receipts", crm_candidates!()];

/// Exact live read of `marketingLocalPointReadSql('asset')`.
pub const ASSET_POINT_READ: ReadPlan = ReadPlan {
    kind: RD_ASSET_POINT,
    caller: "marketing.workspace.asset",
    sql: PLAN_ASSET_POINT,
    binds: &[BindField::AssetId, BindField::CompanyId],
    scope: ASSET_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
/// Exact live read of the Marketing workspace asset list.
pub const ASSET_LIST_READ: ReadPlan = ReadPlan {
    kind: RD_ASSET_LIST,
    caller: "marketing.workspace.assets",
    sql: PLAN_ASSET_LIST,
    binds: &[BindField::CompanyId],
    scope: COMPANY_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
/// Exact live read of `activeFormSql('source', true, true)`.
pub const FORM_SOURCE_READ: ReadPlan = ReadPlan {
    kind: RD_FORM_SOURCE,
    caller: "marketing.workspace.sourceForm",
    sql: PLAN_FORM_SOURCE,
    binds: &[BindField::AssetId, BindField::CompanyId, BindField::Version],
    scope: FORM_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
/// Exact live read of `activeFormSql('public')`.
pub const FORM_PUBLIC_READ: ReadPlan = ReadPlan {
    kind: RD_FORM_PUBLIC,
    caller: "public-form.form",
    sql: PLAN_FORM_PUBLIC,
    binds: &[BindField::AssetId],
    scope: PUBLIC_FORM_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
/// Exact live read of `marketingFormContentSql('1')`.
pub const FORM_CONTENT_EXISTS_READ: ReadPlan = ReadPlan {
    kind: RD_FORM_CONTENT_EXISTS,
    caller: "public-form.content-predicate",
    sql: PLAN_FORM_CONTENT_EXISTS,
    binds: &[BindField::AssetId, BindField::CompanyId, BindField::Version],
    scope: FORM_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
/// Exact live read of `marketingFormContentSql('id,version,preview_json')`.
pub const FORM_CONTENT_ROW_READ: ReadPlan = ReadPlan {
    kind: RD_FORM_CONTENT_ROW,
    caller: "public-form.content",
    sql: PLAN_FORM_CONTENT_ROW,
    binds: &[BindField::AssetId, BindField::CompanyId, BindField::Version],
    scope: FORM_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
/// Exact former select head of `formAssetLockSql(false)`; the caller appends the
/// FOR SHARE tail and executes the locked statement on its own transaction.
pub const FORM_LOCK_READ: ReadPlan = ReadPlan {
    kind: RD_FORM_LOCK,
    caller: "public-form.content-lock",
    sql: PLAN_FORM_LOCK,
    binds: &[BindField::AssetId, BindField::CompanyId],
    scope: ASSET_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
/// Exact former select head of `formAssetLockSql(true)`.
pub const FORM_LOCK_VERSIONED_READ: ReadPlan = ReadPlan {
    kind: RD_FORM_LOCK_VERSIONED,
    caller: "public-submission.form-lock",
    sql: PLAN_FORM_LOCK_VERSIONED,
    binds: &[BindField::AssetId, BindField::CompanyId, BindField::Version],
    scope: FORM_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
/// Exact former live read of `marketingCampaignExistsSql`; the TS wrapper was
/// retired in r56 and both callers now plan this statement on the owner port.
pub const CAMPAIGN_EXISTS_READ: ReadPlan = ReadPlan {
    kind: RD_CAMPAIGN_EXISTS,
    caller: "campaigns.assertion,public-submission.campaign",
    sql: PLAN_CAMPAIGN_EXISTS,
    binds: &[BindField::CampaignId, BindField::CompanyId],
    scope: CAMPAIGN_SCOPE,
    cross_owner: &[],
    authority: CAMPAIGN_TABLES,
};
/// Exact live read of `marketingPurchaseRowsSql('campaign')`.
pub const CAMPAIGN_WITNESS_READ: ReadPlan = ReadPlan {
    kind: RD_CAMPAIGN_WITNESS,
    caller: "marketing.purchase-witness.campaign",
    sql: PLAN_CAMPAIGN_WITNESS,
    binds: &[],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: CAMPAIGN_TABLES,
};
/// Exact live read of `marketingPurchaseRowsSql('campaign-cost')`.
pub const CAMPAIGN_COST_WITNESS_READ: ReadPlan = ReadPlan {
    kind: RD_CAMPAIGN_COST_WITNESS,
    caller: "marketing.purchase-witness.campaign-cost",
    sql: PLAN_CAMPAIGN_COST_WITNESS,
    binds: &[],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: CAMPAIGN_TABLES,
};
/// Exact former live read of `marketingPackageObligations`; the TypeScript
/// statement was retired but its LOCK TABLE and source assertion remain in the
/// caller. The plan inlines the command-receipt and CRM candidate fragments.
pub const PACKAGE_OBLIGATIONS_READ: ReadPlan = ReadPlan {
    kind: RD_PACKAGE_OBLIGATIONS,
    caller: "marketing.package-obligations",
    sql: PLAN_PACKAGE_OBLIGATIONS,
    binds: &[BindField::CompanyId],
    scope: COMPANY_SCOPE,
    cross_owner: PKG_CROSS,
    authority: PKG_TABLES,
};
/// Exact former live read of the purchase-command prior-receipt guard. The TS
/// inline statement was retired in r57; the owner now returns the byte-identical
/// statement and the caller executes it on its own locked transaction.
pub const COMMAND_RECEIPT_READ: ReadPlan = ReadPlan {
    kind: RD_COMMAND_RECEIPT_PRIOR,
    caller: "marketing.purchase.prior-receipt",
    sql: PLAN_COMMAND_RECEIPT_PRIOR,
    binds: &[
        BindField::CommandId,
        BindField::Operation,
        BindField::RecordId,
        BindField::ActorId,
        BindField::CompanyId,
    ],
    scope: RECEIPT_SCOPE,
    cross_owner: &[],
    authority: "command_receipts",
};
/// Exact former live read of `formAssetReadHead({kind:'form-row'})`; the
/// public-submission before/after witness now plans this statement on the owner
/// port and executes it on the caller's locked unit.
pub const FORM_ASSET_ROW_READ: ReadPlan = ReadPlan {
    kind: RD_FORM_ASSET_ROW,
    caller: "marketing.purchase.public-submission-form",
    sql: PLAN_FORM_ASSET_ROW,
    binds: &[BindField::AssetId, BindField::CompanyId],
    scope: ASSET_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
/// Exact former live head of `marketingLocalPointReadSql('candidate',lock)`.
/// The handoff caller appends `FOR UPDATE` to this unlocked head so the row lock
/// stays on the caller's own transaction.
pub const CANDIDATE_POINT_READ: ReadPlan = ReadPlan {
    kind: RD_CANDIDATE_POINT,
    caller: "marketing.workspace.candidate",
    sql: PLAN_CANDIDATE_POINT,
    binds: &[BindField::RecordId, BindField::CompanyId],
    scope: RECORD_SCOPE,
    cross_owner: &[],
    authority: "marketing_lead_candidates",
};
/// Exact former live reads of the attachment source-witness projection. Both
/// admission and the staged before/after assertion share these statements.
pub const ATTACHMENT_SOURCE_ASSET_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_SOURCE_ASSET,
    caller: "marketing.attachment-purchase.source",
    sql: PLAN_ATTACHMENT_SOURCE_ASSET,
    binds: &[BindField::RecordId, BindField::CompanyId],
    scope: RECORD_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
pub const ATTACHMENT_SOURCE_CAMPAIGN_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_SOURCE_CAMPAIGN,
    caller: "marketing.attachment-purchase.source",
    sql: PLAN_ATTACHMENT_SOURCE_CAMPAIGN,
    binds: &[BindField::RecordId, BindField::CompanyId],
    scope: RECORD_SCOPE,
    cross_owner: &[],
    authority: "marketing_campaigns",
};
/// Exact former live read of the Marketing source-id existence probe. The
/// four owner tables stay in one fixed union; the caller keeps the 404 rule.
pub const SOURCE_EXISTS_READ: ReadPlan = ReadPlan {
    kind: RD_SOURCE_EXISTS,
    caller: "marketing.record-purchases.source-exists",
    sql: PLAN_SOURCE_EXISTS,
    binds: &[BindField::RecordId],
    scope: RECORD_ONLY_SCOPE,
    cross_owner: &[],
    authority: "marketing_assets,marketing_lead_candidates,marketing_campaigns,marketing_campaign_costs",
};
/// Exact former live read of the public-submission receipt witness
/// (`publicSubmissionReceiptWitness`). The purchase path and the public-form
/// load plan it on this port and still execute it on their own transaction;
/// binds ride SubmissionKey, CompanyId, AssetId (form id) and Version.
pub const PUBLIC_SUBMISSION_RECEIPT_WITNESS_READ: ReadPlan = ReadPlan {
    kind: RD_PUBLIC_SUBMISSION_RECEIPT_WITNESS,
    caller: "marketing.public-submission.receipt-witness",
    sql: PLAN_PUBLIC_SUBMISSION_RECEIPT_WITNESS,
    binds: &[
        BindField::SubmissionKey,
        BindField::CompanyId,
        BindField::AssetId,
        BindField::Version,
    ],
    scope: PUBLIC_SUBMISSION_RECEIPT_WITNESS_SCOPE,
    cross_owner: &[],
    authority: "marketing_public_receipts,marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events",
};
/// Exact former live reads of `publicFormImageSql`; the public reader plans
/// each snapshot on the owner port and still executes it inside its fresh
/// owned read transaction.
pub const FORM_IMAGE_FORM_READ: ReadPlan = ReadPlan {
    kind: RD_FORM_IMAGE_FORM,
    caller: "public-form.image.form",
    sql: PLAN_FORM_IMAGE_FORM,
    binds: &[BindField::AssetId],
    scope: PUBLIC_FORM_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
pub const FORM_IMAGE_CONTENT_READ: ReadPlan = ReadPlan {
    kind: RD_FORM_IMAGE_CONTENT,
    caller: "public-form.image.content",
    sql: PLAN_FORM_IMAGE_CONTENT,
    binds: &[BindField::AssetId, BindField::CompanyId],
    scope: ASSET_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
pub const FORM_IMAGE_RECEIPT_READ: ReadPlan = ReadPlan {
    kind: RD_FORM_IMAGE_RECEIPT,
    caller: "public-form.image.receipt",
    sql: PLAN_FORM_IMAGE_RECEIPT,
    binds: &[
        BindField::CompanyId,
        BindField::AssetId,
        BindField::SubmissionKey,
    ],
    scope: FORM_IMAGE_RECEIPT_SCOPE,
    cross_owner: &[],
    authority: "marketing_public_receipts,marketing_lead_candidates,marketing_asset_events,marketing_engagement_events",
};
/// Exact former live read of the attachment image snapshot. Both admitted
/// targets share one projection through distinct owner tables.
pub const ATTACHMENT_IMAGE_ASSET_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_IMAGE_ASSET,
    caller: "marketing.attachment-read.image",
    sql: PLAN_ATTACHMENT_IMAGE_ASSET,
    binds: &[BindField::RecordId, BindField::CompanyId],
    scope: RECORD_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
pub const ATTACHMENT_IMAGE_CAMPAIGN_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_IMAGE_CAMPAIGN,
    caller: "marketing.attachment-read.image",
    sql: PLAN_ATTACHMENT_IMAGE_CAMPAIGN,
    binds: &[BindField::RecordId, BindField::CompanyId],
    scope: RECORD_SCOPE,
    cross_owner: &[],
    authority: "marketing_campaigns",
};
/// Exact former live reads of `attachmentOwnerFactReadSql`. The attachment
/// operational and policy facts now plan these statements on the owner port.
pub const ATTACHMENT_FACT_ASSET_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_FACT_ASSET,
    caller: "marketing.attachment-facts.asset",
    sql: PLAN_ATTACHMENT_FACT_ASSET,
    binds: &[BindField::RecordId, BindField::CompanyId],
    scope: RECORD_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
pub const ATTACHMENT_FACT_CAMPAIGN_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_FACT_CAMPAIGN,
    caller: "marketing.attachment-facts.campaign",
    sql: PLAN_ATTACHMENT_FACT_CAMPAIGN,
    binds: &[BindField::RecordId, BindField::CompanyId],
    scope: RECORD_SCOPE,
    cross_owner: &[],
    authority: "marketing_campaigns",
};
/// Exact former live read of `marketingModuleMemberSql("", "allowed")`; the
/// current-authority check plans this statement on the owner port.
pub const MODULE_MEMBER_ALLOWED_READ: ReadPlan = ReadPlan {
    kind: RD_MODULE_MEMBER_ALLOWED,
    caller: "marketing.purchase.module-member",
    sql: PLAN_MODULE_MEMBER_ALLOWED,
    binds: &[BindField::AssignmentId],
    scope: ASSIGNMENT_SCOPE,
    cross_owner: &[],
    authority: "assignments",
};

/// Exact former live reads of `marketingPurchaseRowsSql` and the workspace
/// source-kind point probe. Branch/department scope nodes bind SQL `NULL`.
pub const BRANCHES_READ: ReadPlan = ReadPlan {
    kind: RD_BRANCHES,
    caller: "marketing.workspace.branches",
    sql: PLAN_BRANCHES,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId],
    scope: COMPANY_SCOPE,
    cross_owner: &[ORG_NODES],
    authority: "organization_nodes",
};
pub const PURCHASE_SOURCE_ASSET_READ: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_SOURCE_ASSET,
    caller: "marketing.purchase.source.asset",
    sql: PLAN_PURCHASE_SOURCE_ASSET,
    binds: &[
        BindField::RecordId,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
    ],
    scope: RECORD_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
pub const PURCHASE_SOURCE_CANDIDATE_READ: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_SOURCE_CANDIDATE,
    caller: "marketing.purchase.source.candidate",
    sql: PLAN_PURCHASE_SOURCE_CANDIDATE,
    binds: &[
        BindField::RecordId,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
    ],
    scope: RECORD_SCOPE,
    cross_owner: &[crm_candidates!()],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events",
};
pub const PURCHASE_SOURCE_CAMPAIGN_READ: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_SOURCE_CAMPAIGN,
    caller: "marketing.purchase.source.campaign",
    sql: PLAN_PURCHASE_SOURCE_CAMPAIGN,
    binds: &[
        BindField::RecordId,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
    ],
    scope: RECORD_SCOPE,
    cross_owner: &[],
    authority: "marketing_campaigns",
};
pub const PURCHASE_SOURCE_CAMPAIGN_COST_READ: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_SOURCE_CAMPAIGN_COST,
    caller: "marketing.purchase.source.campaign-cost",
    sql: PLAN_PURCHASE_SOURCE_CAMPAIGN_COST,
    binds: &[
        BindField::RecordId,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
    ],
    scope: RECORD_SCOPE,
    cross_owner: &[],
    authority: CAMPAIGN_TABLES,
};
pub const RECORD_POINT_READ: ReadPlan = ReadPlan {
    kind: RD_RECORD_POINT,
    caller: "marketing.record-purchases.point",
    sql: PLAN_RECORD_POINT,
    binds: &[BindField::RecordId, BindField::CompanyId],
    scope: RECORD_SCOPE,
    cross_owner: &[crm_candidates!()],
    authority: "marketing_assets,marketing_lead_candidates,marketing_campaigns,marketing_campaign_costs",
};
const ASSIGNMENT_COMPANY_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: false,
    company: true,
    version: false,
    campaign: false,
    command: false,
    operation: false,
    record: false,
    actor: false,
    submission: false,
    assignment: true,
};
pub const ATTACHMENT_REVIEWER_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_REVIEWER,
    caller: "marketing.attachment.reviewer",
    sql: PLAN_ATTACHMENT_REVIEWER,
    binds: &[
        BindField::AssignmentId,
        BindField::UserId,
        BindField::Role,
        BindField::AssignmentId,
        BindField::UserId,
        BindField::Role,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::DepartmentId,
    ],
    scope: ASSIGNMENT_COMPANY_SCOPE,
    cross_owner: &[],
    authority: "assignments",
};
pub const METRIC_SCOPE_READ: ReadPlan = ReadPlan {
    kind: RD_METRIC_SCOPE,
    caller: "marketing.metric.scope",
    sql: PLAN_METRIC_SCOPE,
    binds: &[
        BindField::AssignmentId,
        BindField::UserId,
        BindField::Role,
        BindField::AssignmentId,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::DepartmentId,
    ],
    scope: ASSIGNMENT_COMPANY_SCOPE,
    cross_owner: &[],
    authority: "assignments",
};
const fn scope_read(kind: &'static str, caller: &'static str, sql: &'static str) -> ReadPlan {
    ReadPlan {
        kind,
        caller,
        sql,
        binds: &[
            BindField::AssignmentId,
            BindField::UserId,
            BindField::Role,
            BindField::CompanyId,
            BindField::BranchId,
            BindField::DepartmentId,
        ],
        scope: ASSIGNMENT_COMPANY_SCOPE,
        cross_owner: &[],
        authority: "assignments",
    }
}
pub const SCOPE_RECORDS_READ_READ: ReadPlan = scope_read(
    RD_SCOPE_RECORDS_READ,
    "marketing.purchase.scope.records-read",
    PLAN_SCOPE_RECORDS_READ,
);
pub const SCOPE_RECORDS_WRITE_READ: ReadPlan = scope_read(
    RD_SCOPE_RECORDS_WRITE,
    "marketing.purchase.scope.records-write",
    PLAN_SCOPE_RECORDS_WRITE,
);
pub const SCOPE_FINANCE_READ_READ: ReadPlan = scope_read(
    RD_SCOPE_FINANCE_READ,
    "marketing.purchase.scope.finance-read",
    PLAN_SCOPE_FINANCE_READ,
);
pub const SCOPE_HANDOFF_COMMERCE_READ_READ: ReadPlan = scope_read(
    RD_SCOPE_HANDOFF_COMMERCE_READ,
    "marketing.handoff.scope.commerce-read",
    PLAN_SCOPE_HANDOFF_COMMERCE_READ,
);
pub const SCOPE_HANDOFF_COMMERCE_SALES_READ: ReadPlan = scope_read(
    RD_SCOPE_HANDOFF_COMMERCE_SALES,
    "marketing.handoff.scope.commerce-sales",
    PLAN_SCOPE_HANDOFF_COMMERCE_SALES,
);
/// Exact former live read of the workspace pending-candidates work list with
/// package enforcement disabled (`marketingCandidateReadFilter` = `true`).
pub const WORK_PENDING_READ: ReadPlan = ReadPlan {
    kind: RD_WORK_PENDING,
    caller: "marketing.workspace.workRows",
    sql: PLAN_WORK_PENDING,
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
    ],
    scope: COMPANY_SCOPE,
    cross_owner: &[],
    authority: "marketing_lead_candidates",
};
/// Exact former live read of the workspace pending-candidates work list under
/// shadow/enforced package enforcement; the purchased-candidate EXISTS guard
/// is inlined verbatim from `marketingCandidateReadFilter`.
pub const WORK_PENDING_PURCHASED_READ: ReadPlan = ReadPlan {
    kind: RD_WORK_PENDING_PURCHASED,
    caller: "marketing.workspace.workRows",
    sql: PLAN_WORK_PENDING_PURCHASED,
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
    ],
    scope: COMPANY_SCOPE,
    cross_owner: &[purchase_candidate_rows!()],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events",
};
/// Exact former live read of the executive candidate evidence row.
pub const EVIDENCE_CANDIDATE_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_CANDIDATE,
    caller: "marketing.workspace.evidence.candidate",
    sql: PLAN_EVIDENCE_CANDIDATE,
    binds: &[
        BindField::RecordId,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
    ],
    scope: RECORD_SCOPE,
    cross_owner: &[],
    authority: "marketing_lead_candidates,marketing_assets",
};
/// Exact former live read of the executive engagement-event evidence row.
/// The range bounds ride the closed `UserId`/`Role` string channels as decimal
/// epoch-millisecond text, preserving the retired bind order.
pub const EVIDENCE_EVENT_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_EVENT,
    caller: "marketing.workspace.evidence.event",
    sql: PLAN_EVIDENCE_EVENT,
    binds: &[
        BindField::RecordId,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
        BindField::UserId,
        BindField::Role,
    ],
    scope: RECORD_SCOPE,
    cross_owner: &[],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets",
};

/// Exact former live read of executive `searchRows0`
/// (marketing-lead-candidates, open, query=false, cursor=false).
pub const EVIDENCE_SEARCH_CANDIDATE_OPEN_DEFAULT_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_DEFAULT,
    caller: "marketing.workspace.evidence.search-candidate",
    sql: PLAN_EVIDENCE_SEARCH_CANDIDATE_OPEN_DEFAULT,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::Version],
    scope: ScopeRequirement {
        asset: false,
        company: true,
        version: true,
        campaign: false,
        command: false,
        operation: false,
        record: false,
        actor: false,
        submission: false,
        assignment: false,
    },
    cross_owner: &[],
    authority: "marketing_lead_candidates,marketing_assets",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-lead-candidates, open, query=false, cursor=true).
pub const EVIDENCE_SEARCH_CANDIDATE_OPEN_CURSOR_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_CURSOR,
    caller: "marketing.workspace.evidence.search-candidate",
    sql: PLAN_EVIDENCE_SEARCH_CANDIDATE_OPEN_CURSOR,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CampaignId, BindField::CampaignId, BindField::RecordId, BindField::Version],
    scope: ScopeRequirement {
        asset: false,
        company: true,
        version: true,
        campaign: true,
        command: false,
        operation: false,
        record: true,
        actor: false,
        submission: false,
        assignment: false,
    },
    cross_owner: &[],
    authority: "marketing_lead_candidates,marketing_assets",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-lead-candidates, open, query=true, cursor=false).
pub const EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY,
    caller: "marketing.workspace.evidence.search-candidate",
    sql: PLAN_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::Version],
    scope: ScopeRequirement {
        asset: true,
        company: true,
        version: true,
        campaign: false,
        command: false,
        operation: false,
        record: false,
        actor: false,
        submission: false,
        assignment: false,
    },
    cross_owner: &[],
    authority: "marketing_lead_candidates,marketing_assets",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-lead-candidates, open, query=true, cursor=true).
pub const EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY_CURSOR_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY_CURSOR,
    caller: "marketing.workspace.evidence.search-candidate",
    sql: PLAN_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY_CURSOR,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::CampaignId, BindField::CampaignId, BindField::RecordId, BindField::Version],
    scope: ScopeRequirement {
        asset: true,
        company: true,
        version: true,
        campaign: true,
        command: false,
        operation: false,
        record: true,
        actor: false,
        submission: false,
        assignment: false,
    },
    cross_owner: &[],
    authority: "marketing_lead_candidates,marketing_assets",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-lead-candidates, enforced, query=false, cursor=false).
pub const EVIDENCE_SEARCH_CANDIDATE_ENFORCED_DEFAULT_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_DEFAULT,
    caller: "marketing.workspace.evidence.search-candidate",
    sql: PLAN_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_DEFAULT,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::Version],
    scope: ScopeRequirement {
        asset: false,
        company: true,
        version: true,
        campaign: false,
        command: false,
        operation: false,
        record: false,
        actor: false,
        submission: false,
        assignment: true,
    },
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!()],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events,company_package_grants,company_package_history_rights,assignments",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-lead-candidates, enforced, query=false, cursor=true).
pub const EVIDENCE_SEARCH_CANDIDATE_ENFORCED_CURSOR_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_CURSOR,
    caller: "marketing.workspace.evidence.search-candidate",
    sql: PLAN_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_CURSOR,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CampaignId, BindField::CampaignId, BindField::RecordId, BindField::Version],
    scope: ScopeRequirement {
        asset: false,
        company: true,
        version: true,
        campaign: true,
        command: false,
        operation: false,
        record: true,
        actor: false,
        submission: false,
        assignment: true,
    },
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!()],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events,company_package_grants,company_package_history_rights,assignments",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-lead-candidates, enforced, query=true, cursor=false).
pub const EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY,
    caller: "marketing.workspace.evidence.search-candidate",
    sql: PLAN_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::Version],
    scope: ScopeRequirement {
        asset: true,
        company: true,
        version: true,
        campaign: false,
        command: false,
        operation: false,
        record: false,
        actor: false,
        submission: false,
        assignment: true,
    },
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!()],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events,company_package_grants,company_package_history_rights,assignments",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-lead-candidates, enforced, query=true, cursor=true).
pub const EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY_CURSOR_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY_CURSOR,
    caller: "marketing.workspace.evidence.search-candidate",
    sql: PLAN_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY_CURSOR,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::CampaignId, BindField::CampaignId, BindField::RecordId, BindField::Version],
    scope: ScopeRequirement {
        asset: true,
        company: true,
        version: true,
        campaign: true,
        command: false,
        operation: false,
        record: true,
        actor: false,
        submission: false,
        assignment: true,
    },
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!()],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events,company_package_grants,company_package_history_rights,assignments",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-engagement-events, open, query=false, cursor=false).
pub const EVIDENCE_SEARCH_EVENT_OPEN_DEFAULT_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_EVENT_OPEN_DEFAULT,
    caller: "marketing.workspace.evidence.search-event",
    sql: PLAN_EVIDENCE_SEARCH_EVENT_OPEN_DEFAULT,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::Version],
    scope: ScopeRequirement {
        asset: false,
        company: true,
        version: true,
        campaign: false,
        command: true,
        operation: true,
        record: false,
        actor: false,
        submission: false,
        assignment: false,
    },
    cross_owner: &[],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-engagement-events, open, query=false, cursor=true).
pub const EVIDENCE_SEARCH_EVENT_OPEN_CURSOR_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_EVENT_OPEN_CURSOR,
    caller: "marketing.workspace.evidence.search-event",
    sql: PLAN_EVIDENCE_SEARCH_EVENT_OPEN_CURSOR,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::ActorId, BindField::ActorId, BindField::RecordId, BindField::Version],
    scope: ScopeRequirement {
        asset: false,
        company: true,
        version: true,
        campaign: false,
        command: true,
        operation: true,
        record: true,
        actor: true,
        submission: false,
        assignment: false,
    },
    cross_owner: &[],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-engagement-events, open, query=true, cursor=false).
pub const EVIDENCE_SEARCH_EVENT_OPEN_QUERY_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_EVENT_OPEN_QUERY,
    caller: "marketing.workspace.evidence.search-event",
    sql: PLAN_EVIDENCE_SEARCH_EVENT_OPEN_QUERY,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::Version],
    scope: ScopeRequirement {
        asset: true,
        company: true,
        version: true,
        campaign: false,
        command: true,
        operation: true,
        record: false,
        actor: false,
        submission: false,
        assignment: false,
    },
    cross_owner: &[],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-engagement-events, open, query=true, cursor=true).
pub const EVIDENCE_SEARCH_EVENT_OPEN_QUERY_CURSOR_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_EVENT_OPEN_QUERY_CURSOR,
    caller: "marketing.workspace.evidence.search-event",
    sql: PLAN_EVIDENCE_SEARCH_EVENT_OPEN_QUERY_CURSOR,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::ActorId, BindField::ActorId, BindField::RecordId, BindField::Version],
    scope: ScopeRequirement {
        asset: true,
        company: true,
        version: true,
        campaign: false,
        command: true,
        operation: true,
        record: true,
        actor: true,
        submission: false,
        assignment: false,
    },
    cross_owner: &[],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-engagement-events, enforced, query=false, cursor=false).
pub const EVIDENCE_SEARCH_EVENT_ENFORCED_DEFAULT_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_EVENT_ENFORCED_DEFAULT,
    caller: "marketing.workspace.evidence.search-event",
    sql: PLAN_EVIDENCE_SEARCH_EVENT_ENFORCED_DEFAULT,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::Version],
    scope: ScopeRequirement {
        asset: false,
        company: true,
        version: true,
        campaign: false,
        command: true,
        operation: true,
        record: false,
        actor: false,
        submission: false,
        assignment: true,
    },
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!()],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets,marketing_asset_events,company_package_grants,company_package_history_rights,assignments",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-engagement-events, enforced, query=false, cursor=true).
pub const EVIDENCE_SEARCH_EVENT_ENFORCED_CURSOR_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_EVENT_ENFORCED_CURSOR,
    caller: "marketing.workspace.evidence.search-event",
    sql: PLAN_EVIDENCE_SEARCH_EVENT_ENFORCED_CURSOR,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::ActorId, BindField::ActorId, BindField::RecordId, BindField::Version],
    scope: ScopeRequirement {
        asset: false,
        company: true,
        version: true,
        campaign: false,
        command: true,
        operation: true,
        record: true,
        actor: true,
        submission: false,
        assignment: true,
    },
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!()],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets,marketing_asset_events,company_package_grants,company_package_history_rights,assignments",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-engagement-events, enforced, query=true, cursor=false).
pub const EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY,
    caller: "marketing.workspace.evidence.search-event",
    sql: PLAN_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::Version],
    scope: ScopeRequirement {
        asset: true,
        company: true,
        version: true,
        campaign: false,
        command: true,
        operation: true,
        record: false,
        actor: false,
        submission: false,
        assignment: true,
    },
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!()],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets,marketing_asset_events,company_package_grants,company_package_history_rights,assignments",
};
/// Exact former live read of executive `searchRows0`
/// (marketing-engagement-events, enforced, query=true, cursor=true).
pub const EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY_CURSOR_READ: ReadPlan = ReadPlan {
    kind: RD_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY_CURSOR,
    caller: "marketing.workspace.evidence.search-event",
    sql: PLAN_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY_CURSOR,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::ActorId, BindField::ActorId, BindField::RecordId, BindField::Version],
    scope: ScopeRequirement {
        asset: true,
        company: true,
        version: true,
        campaign: false,
        command: true,
        operation: true,
        record: true,
        actor: true,
        submission: false,
        assignment: true,
    },
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!()],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets,marketing_asset_events,company_package_grants,company_package_history_rights,assignments",
};

const PLAN_WORK_FILTER_TRUE_TRUE: &str = r#"SELECT marketing_work.id,TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_work.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_work.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_work.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_work.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_work.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.sales')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_work.department_id)) AND EXISTS(SELECT 1 FROM marketing_lead_candidates native WHERE native.id=marketing_work.id AND native.company_id=marketing_work.company_id AND native.status='pending' AND native.created_by<>?) can_act FROM (SELECT candidate.id,candidate.company_id,candidate.branch_id,candidate.department_id,(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at') witness FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) candidate) marketing_work WHERE marketing_work.company_id=? AND marketing_work.id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND EXISTS(WITH marketing_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT asset.id,'asset' kind,asset.company_id,asset.branch_id,asset.department_id FROM (SELECT asset.id,asset.company_id,NULL::text branch_id,NULL::text department_id,(to_jsonb(asset)-'status'-'reviewed_by'-'version'-'updated_at') witness FROM marketing_assets asset) asset UNION ALL SELECT candidate.id,'candidate',candidate.company_id,candidate.branch_id,candidate.department_id FROM (SELECT candidate.id,candidate.company_id,candidate.branch_id,candidate.department_id,(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at') witness FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) candidate) candidate UNION ALL SELECT id,'campaign',company_id,NULL,NULL FROM marketing_campaigns UNION ALL SELECT cost.id,'campaign-cost',cost.company_id,NULL,NULL FROM marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id) marketing_source CROSS JOIN marketing_clock WHERE marketing_source.id=marketing_work.id AND marketing_source.company_id=marketing_work.company_id AND TRUE AND (marketing_source.branch_id IS NULL OR ?::text IS NULL OR marketing_source.branch_id=?) AND (marketing_source.department_id IS NULL OR ?::text IS NULL OR marketing_source.department_id=?) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_source.company_id AND starts_at<=marketing_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_source.company_id AND retained_at<=marketing_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_source.company_id AND starts_at<=marketing_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_source.company_id AND retained_at<=marketing_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1))))
  AND EXISTS(SELECT 1 FROM (SELECT marketing_source.company_id,COALESCE(marketing_source.branch_id,?::text) branch_id,COALESCE(marketing_source.department_id,?::text) department_id) marketing_authority WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_authority.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_authority.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_authority.department_id))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text))))"#;
const PLAN_WORK_FILTER_TRUE_FALSE: &str = r#"SELECT marketing_work.id,TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_work.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_work.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_work.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_work.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_work.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.sales')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_work.department_id)) AND EXISTS(SELECT 1 FROM marketing_lead_candidates native WHERE native.id=marketing_work.id AND native.company_id=marketing_work.company_id AND native.status='pending' AND native.created_by<>?) can_act FROM (SELECT candidate.id,candidate.company_id,candidate.branch_id,candidate.department_id,(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at') witness FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) candidate) marketing_work WHERE marketing_work.company_id=? AND marketing_work.id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND EXISTS(WITH marketing_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT asset.id,'asset' kind,asset.company_id,asset.branch_id,asset.department_id FROM (SELECT asset.id,asset.company_id,NULL::text branch_id,NULL::text department_id,(to_jsonb(asset)-'status'-'reviewed_by'-'version'-'updated_at') witness FROM marketing_assets asset) asset UNION ALL SELECT candidate.id,'candidate',candidate.company_id,candidate.branch_id,candidate.department_id FROM (SELECT candidate.id,candidate.company_id,candidate.branch_id,candidate.department_id,(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at') witness FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) candidate) candidate UNION ALL SELECT id,'campaign',company_id,NULL,NULL FROM marketing_campaigns UNION ALL SELECT cost.id,'campaign-cost',cost.company_id,NULL,NULL FROM marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id) marketing_source CROSS JOIN marketing_clock WHERE marketing_source.id=marketing_work.id AND marketing_source.company_id=marketing_work.company_id AND FALSE AND (marketing_source.branch_id IS NULL OR ?::text IS NULL OR marketing_source.branch_id=?) AND (marketing_source.department_id IS NULL OR ?::text IS NULL OR marketing_source.department_id=?) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_source.company_id AND starts_at<=marketing_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_source.company_id AND retained_at<=marketing_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_source.company_id AND starts_at<=marketing_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_source.company_id AND retained_at<=marketing_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1))))
  AND EXISTS(SELECT 1 FROM (SELECT marketing_source.company_id,COALESCE(marketing_source.branch_id,?::text) branch_id,COALESCE(marketing_source.department_id,?::text) department_id) marketing_authority WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_authority.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_authority.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_authority.department_id))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text))))"#;
const PLAN_WORK_FILTER_FALSE_TRUE: &str = r#"SELECT marketing_work.id,FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_work.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_work.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_work.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_work.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_work.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.sales')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_work.department_id)) AND EXISTS(SELECT 1 FROM marketing_lead_candidates native WHERE native.id=marketing_work.id AND native.company_id=marketing_work.company_id AND native.status='pending' AND native.created_by<>?) can_act FROM (SELECT candidate.id,candidate.company_id,candidate.branch_id,candidate.department_id,(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at') witness FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) candidate) marketing_work WHERE marketing_work.company_id=? AND marketing_work.id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND EXISTS(WITH marketing_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT asset.id,'asset' kind,asset.company_id,asset.branch_id,asset.department_id FROM (SELECT asset.id,asset.company_id,NULL::text branch_id,NULL::text department_id,(to_jsonb(asset)-'status'-'reviewed_by'-'version'-'updated_at') witness FROM marketing_assets asset) asset UNION ALL SELECT candidate.id,'candidate',candidate.company_id,candidate.branch_id,candidate.department_id FROM (SELECT candidate.id,candidate.company_id,candidate.branch_id,candidate.department_id,(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at') witness FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) candidate) candidate UNION ALL SELECT id,'campaign',company_id,NULL,NULL FROM marketing_campaigns UNION ALL SELECT cost.id,'campaign-cost',cost.company_id,NULL,NULL FROM marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id) marketing_source CROSS JOIN marketing_clock WHERE marketing_source.id=marketing_work.id AND marketing_source.company_id=marketing_work.company_id AND TRUE AND (marketing_source.branch_id IS NULL OR ?::text IS NULL OR marketing_source.branch_id=?) AND (marketing_source.department_id IS NULL OR ?::text IS NULL OR marketing_source.department_id=?) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_source.company_id AND starts_at<=marketing_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_source.company_id AND retained_at<=marketing_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_source.company_id AND starts_at<=marketing_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_source.company_id AND retained_at<=marketing_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1))))
  AND EXISTS(SELECT 1 FROM (SELECT marketing_source.company_id,COALESCE(marketing_source.branch_id,?::text) branch_id,COALESCE(marketing_source.department_id,?::text) department_id) marketing_authority WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_authority.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_authority.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_authority.department_id))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text))))"#;
const PLAN_WORK_FILTER_FALSE_FALSE: &str = r#"SELECT marketing_work.id,FALSE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_work.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_work.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_work.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_work.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_work.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'commerce.sales')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_work.department_id)) AND EXISTS(SELECT 1 FROM marketing_lead_candidates native WHERE native.id=marketing_work.id AND native.company_id=marketing_work.company_id AND native.status='pending' AND native.created_by<>?) can_act FROM (SELECT candidate.id,candidate.company_id,candidate.branch_id,candidate.department_id,(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at') witness FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) candidate) marketing_work WHERE marketing_work.company_id=? AND marketing_work.id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND EXISTS(WITH marketing_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT asset.id,'asset' kind,asset.company_id,asset.branch_id,asset.department_id FROM (SELECT asset.id,asset.company_id,NULL::text branch_id,NULL::text department_id,(to_jsonb(asset)-'status'-'reviewed_by'-'version'-'updated_at') witness FROM marketing_assets asset) asset UNION ALL SELECT candidate.id,'candidate',candidate.company_id,candidate.branch_id,candidate.department_id FROM (SELECT candidate.id,candidate.company_id,candidate.branch_id,candidate.department_id,(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at') witness FROM (SELECT candidate.* FROM marketing_lead_candidates candidate
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'
 WHERE length(trim(candidate.consent_evidence))>=3) candidate) candidate UNION ALL SELECT id,'campaign',company_id,NULL,NULL FROM marketing_campaigns UNION ALL SELECT cost.id,'campaign-cost',cost.company_id,NULL,NULL FROM marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id) marketing_source CROSS JOIN marketing_clock WHERE marketing_source.id=marketing_work.id AND marketing_source.company_id=marketing_work.company_id AND FALSE AND (marketing_source.branch_id IS NULL OR ?::text IS NULL OR marketing_source.branch_id=?) AND (marketing_source.department_id IS NULL OR ?::text IS NULL OR marketing_source.department_id=?) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_source.company_id AND starts_at<=marketing_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_source.company_id AND retained_at<=marketing_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales-marketing' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=marketing_source.company_id AND starts_at<=marketing_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=marketing_source.company_id AND retained_at<=marketing_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='sales' AND parent.package_version IN (1))))
  AND EXISTS(SELECT 1 FROM (SELECT marketing_source.company_id,COALESCE(marketing_source.branch_id,?::text) branch_id,COALESCE(marketing_source.department_id,?::text) department_id) marketing_authority WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_authority.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_authority.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_authority.department_id))) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text))))"#;
pub const WORK_FILTER_TRUE_TRUE_READ: ReadPlan = ReadPlan {
    kind: RD_WORK_FILTER_TRUE_TRUE,
    caller: "marketing.workspace.work-filter",
    sql: PLAN_WORK_FILTER_TRUE_TRUE,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::UserId, BindField::CompanyId, BindField::WorkIds, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId],
    scope: WORK_FILTER_SCOPE,
    cross_owner: &[],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events,marketing_campaigns,marketing_campaign_costs,assignments,company_package_grants,company_package_history_rights",
};
pub const WORK_FILTER_TRUE_FALSE_READ: ReadPlan = ReadPlan {
    kind: RD_WORK_FILTER_TRUE_FALSE,
    caller: "marketing.workspace.work-filter",
    sql: PLAN_WORK_FILTER_TRUE_FALSE,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::UserId, BindField::CompanyId, BindField::WorkIds, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId],
    scope: WORK_FILTER_SCOPE,
    cross_owner: &[],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events,marketing_campaigns,marketing_campaign_costs,assignments,company_package_grants,company_package_history_rights",
};
pub const WORK_FILTER_FALSE_TRUE_READ: ReadPlan = ReadPlan {
    kind: RD_WORK_FILTER_FALSE_TRUE,
    caller: "marketing.workspace.work-filter",
    sql: PLAN_WORK_FILTER_FALSE_TRUE,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::UserId, BindField::CompanyId, BindField::WorkIds, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId],
    scope: WORK_FILTER_SCOPE,
    cross_owner: &[],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events,marketing_campaigns,marketing_campaign_costs,assignments,company_package_grants,company_package_history_rights",
};
pub const WORK_FILTER_FALSE_FALSE_READ: ReadPlan = ReadPlan {
    kind: RD_WORK_FILTER_FALSE_FALSE,
    caller: "marketing.workspace.work-filter",
    sql: PLAN_WORK_FILTER_FALSE_FALSE,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::UserId, BindField::CompanyId, BindField::WorkIds, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId],
    scope: WORK_FILTER_SCOPE,
    cross_owner: &[],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events,marketing_campaigns,marketing_campaign_costs,assignments,company_package_grants,company_package_history_rights",
};
pub const RD_EXEC_METRIC_CANDIDATE_OPEN_STATUS_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_CANDIDATE_OPEN_STATUS,
    caller: "marketing.exec-metric.candidate",
    sql: PLAN_RD_EXEC_METRIC_CANDIDATE_OPEN_STATUS,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: COMPANY_SCOPE,
    cross_owner: &[],
    authority: "marketing_lead_candidates,organization_nodes",
};
pub const RD_EXEC_METRIC_CANDIDATE_OPEN_MONTH_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_CANDIDATE_OPEN_MONTH,
    caller: "marketing.exec-metric.candidate",
    sql: PLAN_RD_EXEC_METRIC_CANDIDATE_OPEN_MONTH,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: COMPANY_SCOPE,
    cross_owner: &[],
    authority: "marketing_lead_candidates,organization_nodes",
};
pub const RD_EXEC_METRIC_CANDIDATE_OPEN_BRANCH_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_CANDIDATE_OPEN_BRANCH,
    caller: "marketing.exec-metric.candidate",
    sql: PLAN_RD_EXEC_METRIC_CANDIDATE_OPEN_BRANCH,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: COMPANY_SCOPE,
    cross_owner: &[ORG_NODES],
    authority: "marketing_lead_candidates,organization_nodes",
};
pub const RD_EXEC_METRIC_CANDIDATE_OPEN_DEPARTMENT_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_CANDIDATE_OPEN_DEPARTMENT,
    caller: "marketing.exec-metric.candidate",
    sql: PLAN_RD_EXEC_METRIC_CANDIDATE_OPEN_DEPARTMENT,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: COMPANY_SCOPE,
    cross_owner: &[ORG_NODES],
    authority: "marketing_lead_candidates,organization_nodes",
};
pub const RD_EXEC_METRIC_ENGAGEMENT_OPEN_STATUS_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_ENGAGEMENT_OPEN_STATUS,
    caller: "marketing.exec-metric.engagement",
    sql: PLAN_RD_EXEC_METRIC_ENGAGEMENT_OPEN_STATUS,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: COMPANY_SCOPE,
    cross_owner: &[],
    authority: "marketing_engagement_events,marketing_lead_candidates,organization_nodes",
};
pub const RD_EXEC_METRIC_ENGAGEMENT_OPEN_MONTH_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_ENGAGEMENT_OPEN_MONTH,
    caller: "marketing.exec-metric.engagement",
    sql: PLAN_RD_EXEC_METRIC_ENGAGEMENT_OPEN_MONTH,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: COMPANY_SCOPE,
    cross_owner: &[],
    authority: "marketing_engagement_events,marketing_lead_candidates,organization_nodes",
};
pub const RD_EXEC_METRIC_ENGAGEMENT_OPEN_BRANCH_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_ENGAGEMENT_OPEN_BRANCH,
    caller: "marketing.exec-metric.engagement",
    sql: PLAN_RD_EXEC_METRIC_ENGAGEMENT_OPEN_BRANCH,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: COMPANY_SCOPE,
    cross_owner: &[ORG_NODES],
    authority: "marketing_engagement_events,marketing_lead_candidates,organization_nodes",
};
pub const RD_EXEC_METRIC_ENGAGEMENT_OPEN_DEPARTMENT_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_ENGAGEMENT_OPEN_DEPARTMENT,
    caller: "marketing.exec-metric.engagement",
    sql: PLAN_RD_EXEC_METRIC_ENGAGEMENT_OPEN_DEPARTMENT,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: COMPANY_SCOPE,
    cross_owner: &[ORG_NODES],
    authority: "marketing_engagement_events,marketing_lead_candidates,organization_nodes",
};
pub const RD_EXEC_METRIC_CANDIDATE_ENFORCED_STATUS_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_CANDIDATE_ENFORCED_STATUS,
    caller: "marketing.exec-metric.candidate",
    sql: PLAN_RD_EXEC_METRIC_CANDIDATE_ENFORCED_STATUS,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: ASSIGNMENT_COMPANY_SCOPE,
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!()],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const RD_EXEC_METRIC_CANDIDATE_ENFORCED_MONTH_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_CANDIDATE_ENFORCED_MONTH,
    caller: "marketing.exec-metric.candidate",
    sql: PLAN_RD_EXEC_METRIC_CANDIDATE_ENFORCED_MONTH,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: ASSIGNMENT_COMPANY_SCOPE,
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!()],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const RD_EXEC_METRIC_CANDIDATE_ENFORCED_BRANCH_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_CANDIDATE_ENFORCED_BRANCH,
    caller: "marketing.exec-metric.candidate",
    sql: PLAN_RD_EXEC_METRIC_CANDIDATE_ENFORCED_BRANCH,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: ASSIGNMENT_COMPANY_SCOPE,
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!(), ORG_NODES],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const RD_EXEC_METRIC_CANDIDATE_ENFORCED_DEPARTMENT_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_CANDIDATE_ENFORCED_DEPARTMENT,
    caller: "marketing.exec-metric.candidate",
    sql: PLAN_RD_EXEC_METRIC_CANDIDATE_ENFORCED_DEPARTMENT,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: ASSIGNMENT_COMPANY_SCOPE,
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!(), ORG_NODES],
    authority: "marketing_lead_candidates,marketing_assets,marketing_asset_events,marketing_engagement_events,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_STATUS_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_STATUS,
    caller: "marketing.exec-metric.engagement",
    sql: PLAN_RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_STATUS,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: ASSIGNMENT_COMPANY_SCOPE,
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!()],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets,marketing_asset_events,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_MONTH_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_MONTH,
    caller: "marketing.exec-metric.engagement",
    sql: PLAN_RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_MONTH,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: ASSIGNMENT_COMPANY_SCOPE,
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!()],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets,marketing_asset_events,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_BRANCH_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_BRANCH,
    caller: "marketing.exec-metric.engagement",
    sql: PLAN_RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_BRANCH,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: ASSIGNMENT_COMPANY_SCOPE,
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!(), ORG_NODES],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets,marketing_asset_events,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_DEPARTMENT_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_DEPARTMENT,
    caller: "marketing.exec-metric.engagement",
    sql: PLAN_RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_DEPARTMENT,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: ASSIGNMENT_COMPANY_SCOPE,
    cross_owner: &[crm_candidates!(), evidence_search_purchased_predicate!(), ORG_NODES],
    authority: "marketing_engagement_events,marketing_lead_candidates,marketing_assets,marketing_asset_events,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
/// Fixed caller-unit locks. Statements keep the exact bytes and bind order of
/// the retired TypeScript lock sites; the caller still owns the transaction.
pub const ATTACHMENT_READ_LOCK: ReadPlan = ReadPlan {
    kind: LK_ATTACHMENT_READ,
    caller: "marketing.attachment-read.lock",
    sql: "LOCK TABLE marketing_assets,marketing_campaigns IN SHARE ROW EXCLUSIVE MODE",
    binds: &[],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: "marketing_assets,marketing_campaigns",
};
pub const PACKAGE_OBLIGATION_LOCK: ReadPlan = ReadPlan {
    kind: LK_PACKAGE_OBLIGATION,
    caller: "marketing.package-obligation.lock",
    sql: "LOCK TABLE marketing_assets,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_campaigns,marketing_campaign_costs,marketing_touches,marketing_public_receipts,marketing_public_limits,command_receipts IN SHARE MODE",
    binds: &[],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: PKG_TABLES,
};
pub const PUBLIC_FORM_READ_LOCK: ReadPlan = ReadPlan {
    kind: LK_PUBLIC_FORM_READ,
    caller: "public-form.read.lock",
    sql: "LOCK TABLE marketing_assets,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_public_receipts IN SHARE MODE",
    binds: &[],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: "marketing_assets,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_public_receipts",
};
pub const PURCHASE_LOCK: ReadPlan = ReadPlan {
    kind: LK_PURCHASE,
    caller: "marketing.purchase.lock",
    sql: "LOCK TABLE marketing_campaign_costs,marketing_public_limits,marketing_public_receipts IN SHARE ROW EXCLUSIVE MODE",
    binds: &[],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: "marketing_campaign_costs,marketing_public_limits,marketing_public_receipts",
};
pub const FORM_CONTENT_LOCK: ReadPlan = ReadPlan {
    kind: LK_FORM_CONTENT,
    caller: "public-form.content-lock",
    sql: "SELECT id FROM marketing_assets WHERE id=? AND company_id=? FOR SHARE",
    binds: &[BindField::AssetId, BindField::CompanyId],
    scope: ASSET_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
pub const FORM_VERSIONED_LOCK: ReadPlan = ReadPlan {
    kind: LK_FORM_VERSIONED,
    caller: "public-submission.form-lock",
    sql: "SELECT id FROM marketing_assets WHERE id=? AND company_id=? AND version=? AND status='active' FOR SHARE",
    binds: &[
        BindField::AssetId,
        BindField::CompanyId,
        BindField::Version,
    ],
    scope: FORM_SCOPE,
    cross_owner: &[],
    authority: ASSET_TABLES,
};
pub const CRM_PURCHASE_SOURCE_READ_LOCK: ReadPlan = ReadPlan {
    kind: LK_CRM_PURCHASE_SOURCE_READ,
    caller: "marketing.crm-purchase-source.lock",
    sql: "LOCK TABLE marketing_assets,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_campaigns,marketing_touches IN SHARE ROW EXCLUSIVE MODE",
    binds: &[],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: "marketing_assets,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_campaigns,marketing_touches",
};

/// The closed registry, in stable wire order.
pub const PLANS: &[ReadPlan] = &[
    ASSET_POINT_READ,
    ASSET_LIST_READ,
    FORM_SOURCE_READ,
    FORM_PUBLIC_READ,
    FORM_CONTENT_EXISTS_READ,
    FORM_CONTENT_ROW_READ,
    FORM_LOCK_READ,
    FORM_LOCK_VERSIONED_READ,
    CAMPAIGN_EXISTS_READ,
    CAMPAIGN_WITNESS_READ,
    CAMPAIGN_COST_WITNESS_READ,
    PACKAGE_OBLIGATIONS_READ,
    COMMAND_RECEIPT_READ,
    FORM_ASSET_ROW_READ,
    CANDIDATE_POINT_READ,
    ATTACHMENT_SOURCE_ASSET_READ,
    ATTACHMENT_SOURCE_CAMPAIGN_READ,
    SOURCE_EXISTS_READ,
    PUBLIC_SUBMISSION_RECEIPT_WITNESS_READ,
    FORM_IMAGE_FORM_READ,
    FORM_IMAGE_CONTENT_READ,
    FORM_IMAGE_RECEIPT_READ,
    ATTACHMENT_IMAGE_ASSET_READ,
    ATTACHMENT_IMAGE_CAMPAIGN_READ,
    ATTACHMENT_FACT_ASSET_READ,
    ATTACHMENT_FACT_CAMPAIGN_READ,
    MODULE_MEMBER_ALLOWED_READ,
    BRANCHES_READ,
    PURCHASE_SOURCE_ASSET_READ,
    PURCHASE_SOURCE_CANDIDATE_READ,
    PURCHASE_SOURCE_CAMPAIGN_READ,
    PURCHASE_SOURCE_CAMPAIGN_COST_READ,
    RECORD_POINT_READ,
    ATTACHMENT_REVIEWER_READ,
    METRIC_SCOPE_READ,
    SCOPE_RECORDS_READ_READ,
    SCOPE_RECORDS_WRITE_READ,
    SCOPE_FINANCE_READ_READ,
    SCOPE_HANDOFF_COMMERCE_READ_READ,
    SCOPE_HANDOFF_COMMERCE_SALES_READ,
    WORK_PENDING_READ,
    WORK_PENDING_PURCHASED_READ,
    EVIDENCE_CANDIDATE_READ,
    EVIDENCE_EVENT_READ,
    EVIDENCE_SEARCH_CANDIDATE_OPEN_DEFAULT_READ,
    EVIDENCE_SEARCH_CANDIDATE_OPEN_CURSOR_READ,
    EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY_READ,
    EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY_CURSOR_READ,
    EVIDENCE_SEARCH_CANDIDATE_ENFORCED_DEFAULT_READ,
    EVIDENCE_SEARCH_CANDIDATE_ENFORCED_CURSOR_READ,
    EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY_READ,
    EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY_CURSOR_READ,
    EVIDENCE_SEARCH_EVENT_OPEN_DEFAULT_READ,
    EVIDENCE_SEARCH_EVENT_OPEN_CURSOR_READ,
    EVIDENCE_SEARCH_EVENT_OPEN_QUERY_READ,
    EVIDENCE_SEARCH_EVENT_OPEN_QUERY_CURSOR_READ,
    EVIDENCE_SEARCH_EVENT_ENFORCED_DEFAULT_READ,
    EVIDENCE_SEARCH_EVENT_ENFORCED_CURSOR_READ,
    EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY_READ,
    EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY_CURSOR_READ,
    WORK_FILTER_TRUE_TRUE_READ,
    WORK_FILTER_TRUE_FALSE_READ,
    WORK_FILTER_FALSE_TRUE_READ,
    WORK_FILTER_FALSE_FALSE_READ,
    RD_EXEC_METRIC_CANDIDATE_OPEN_STATUS_READ,
    RD_EXEC_METRIC_CANDIDATE_OPEN_MONTH_READ,
    RD_EXEC_METRIC_CANDIDATE_OPEN_BRANCH_READ,
    RD_EXEC_METRIC_CANDIDATE_OPEN_DEPARTMENT_READ,
    RD_EXEC_METRIC_ENGAGEMENT_OPEN_STATUS_READ,
    RD_EXEC_METRIC_ENGAGEMENT_OPEN_MONTH_READ,
    RD_EXEC_METRIC_ENGAGEMENT_OPEN_BRANCH_READ,
    RD_EXEC_METRIC_ENGAGEMENT_OPEN_DEPARTMENT_READ,
    RD_EXEC_METRIC_CANDIDATE_ENFORCED_STATUS_READ,
    RD_EXEC_METRIC_CANDIDATE_ENFORCED_MONTH_READ,
    RD_EXEC_METRIC_CANDIDATE_ENFORCED_BRANCH_READ,
    RD_EXEC_METRIC_CANDIDATE_ENFORCED_DEPARTMENT_READ,
    RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_STATUS_READ,
    RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_MONTH_READ,
    RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_BRANCH_READ,
    RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_DEPARTMENT_READ,
];

/// The closed caller-unit lock registry, in stable wire order.
pub const LOCKS: &[ReadPlan] = &[
    ATTACHMENT_READ_LOCK,
    PACKAGE_OBLIGATION_LOCK,
    PUBLIC_FORM_READ_LOCK,
    PURCHASE_LOCK,
    FORM_CONTENT_LOCK,
    FORM_VERSIONED_LOCK,
    CRM_PURCHASE_SOURCE_READ_LOCK,
];

pub fn plan(kind: &str) -> Option<&'static ReadPlan> {
    PLANS.iter().chain(LOCKS).find(|entry| entry.kind == kind)
}

pub fn is_owner_read(kind: &str) -> bool {
    PLANS.iter().any(|entry| entry.kind == kind)
}

pub fn is_owner_lock(kind: &str) -> bool {
    LOCKS.iter().any(|entry| entry.kind == kind)
}

pub fn kinds() -> impl Iterator<Item = &'static str> {
    PLANS.iter().map(|entry| entry.kind)
}

pub fn lock_kinds() -> impl Iterator<Item = &'static str> {
    LOCKS.iter().map(|entry| entry.kind)
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_READ_PLAN_INVALID",
        "Review the Marketing owner read plan.",
    )
}

/// Actor facts for [`marketing_source_read_scope`], resolved by the caller
/// from its WorkContext. `branch_id`/`department_id` bind SQL `NULL` when
/// absent; `company_id` is carried for parity but never bound (the scope
/// compares the `workspace_records.company_id` column, as in TS).
#[derive(Clone, Debug)]
pub struct SourceReadActor<'a> {
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub assignment_id: &'a str,
    pub user_id: &'a str,
    pub role: &'a str,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
}

/// Records-surface, enforced-mode `marketingSourceReadScope` WHERE fragment:
/// `(NOT {actual} OR {scope})`. `actual` is the source-row guard over the
/// native source-id union; `scope` is the clocked purchase frame admitting
/// only retained `sales.marketing` history rows under the actor authority.
/// Bind order matches the `?` order and the TS args: branch, branch,
/// department, department (branch/department clauses), branch, department
/// (authority COALESCEs), assignment, user, role (assignment guard),
/// assignment (module membership). Non-enforced callers keep `TRUE`/`[]`
/// and the staff/inbox surfaces stay with their TS readers.
pub fn marketing_source_read_scope(actor: &SourceReadActor<'_>) -> (String, Vec<Option<String>>) {
    const NATIVE_IDS: &str = "SELECT id FROM marketing_assets UNION ALL SELECT id FROM marketing_lead_candidates UNION ALL SELECT id FROM marketing_campaigns UNION ALL SELECT id FROM marketing_campaign_costs";
    const ROWS: &str = concat!(
        "SELECT asset.id,'asset' kind,asset.company_id,asset.branch_id,asset.department_id FROM (",
        purchase_asset_rows!(),
        ") asset UNION ALL ",
        "SELECT candidate.id,'candidate',candidate.company_id,candidate.branch_id,candidate.department_id FROM (",
        purchase_candidate_rows!(),
        ") candidate UNION ALL ",
        "SELECT id,'campaign',company_id,NULL,NULL FROM marketing_campaigns UNION ALL ",
        "SELECT cost.id,'campaign-cost',cost.company_id,NULL,NULL FROM marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id"
    );
    const AUTHORITY: &str = concat!(
        "EXISTS(SELECT 1 FROM (SELECT marketing_source.company_id,COALESCE(marketing_source.branch_id,?::text) branch_id,COALESCE(marketing_source.department_id,?::text) department_id) marketing_authority WHERE ",
        assignment_read!("marketing_authority", "records.read"),
        ")"
    );
    const HISTORY: &str =
        sales_marketing_history_predicate!("marketing_source.company_id", "marketing_clock.now_ms");
    const MEMBER: &str = "EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text)))";
    let visible = actor.permissions.iter().any(|p| p == "records.read")
        && actor.modules.iter().any(|m| m == "marketing");
    let sql = format!(
        "(NOT EXISTS(SELECT 1 FROM ({native_ids}) native_marketing WHERE native_marketing.id=workspace_records.id) OR EXISTS(WITH marketing_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM ({rows}) marketing_source CROSS JOIN marketing_clock WHERE marketing_source.id=workspace_records.id AND marketing_source.company_id=workspace_records.company_id AND {head} AND (marketing_source.branch_id IS NULL OR ?::text IS NULL OR marketing_source.branch_id=?) AND (marketing_source.department_id IS NULL OR ?::text IS NULL OR marketing_source.department_id=?) AND {history}\n AND {authority} AND {member}))",
        native_ids = NATIVE_IDS,
        rows = ROWS,
        head = if visible { "TRUE" } else { "FALSE" },
        history = HISTORY,
        authority = AUTHORITY,
        member = MEMBER,
    );
    let branch = actor.branch_id.map(str::to_owned);
    let department = actor.department_id.map(str::to_owned);
    let binds = vec![
        branch.clone(),
        branch,
        department.clone(),
        department,
        actor.branch_id.map(str::to_owned),
        actor.department_id.map(str::to_owned),
        Some(actor.assignment_id.to_owned()),
        Some(actor.user_id.to_owned()),
        Some(actor.role.to_owned()),
        Some(actor.assignment_id.to_owned()),
    ];
    (sql, binds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_registry_of_eighty_caller_unit_reads() {
        assert_eq!(PLANS.len(), 80);
        assert_eq!(kinds().count(), 80);
        assert_eq!(
            kinds().collect::<std::collections::BTreeSet<_>>().len(),
            80,
            "read kinds must be unique"
        );
        for kind in kinds() {
            assert!(plan(kind).is_some(), "{kind}");
            assert!(is_owner_read(kind), "{kind}");
            assert!(!is_owner_lock(kind), "{kind}");
        }
        assert_eq!(plan("bogus.read"), None);
        assert!(!is_owner_read("campaign-write"));
    }

    #[test]
    fn closed_registry_has_seven_caller_unit_locks() {
        assert_eq!(LOCKS.len(), 7);
        assert_eq!(lock_kinds().count(), 7);
        let all = kinds()
            .chain(lock_kinds())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(all.len(), 87, "read and lock kinds must be unique");
        for kind in lock_kinds() {
            assert!(plan(kind).is_some(), "{kind}");
            assert!(is_owner_lock(kind), "{kind}");
            assert!(!is_owner_read(kind), "{kind}");
        }
    }

    #[test]
    fn plans_are_select_only_and_bind_counts_match() {
        for entry in PLANS {
            let sql = entry.sql;
            assert!(
                sql.starts_with("SELECT ") || sql.starts_with("WITH "),
                "{}",
                entry.kind
            );
            assert!(!sql.contains(';'), "{}", entry.kind);
            for banned in ["INSERT", "UPDATE ", "DELETE", "FOR UPDATE", "503"] {
                assert!(!sql.contains(banned), "{} contains {banned}", entry.kind);
            }
            assert_eq!(
                sql.matches('?').count(),
                entry.binds.len(),
                "{} bind count",
                entry.kind
            );
            assert!(!entry.caller.is_empty(), "{}", entry.kind);
            assert!(!entry.authority.is_empty(), "{}", entry.kind);
            let scope = entry.scope;
            assert_eq!(scope.asset, entry.binds.contains(&BindField::AssetId));
            assert_eq!(scope.company, entry.binds.contains(&BindField::CompanyId));
            assert_eq!(scope.version, entry.binds.contains(&BindField::Version));
            assert_eq!(scope.campaign, entry.binds.contains(&BindField::CampaignId));
            assert_eq!(scope.command, entry.binds.contains(&BindField::CommandId));
            assert_eq!(scope.operation, entry.binds.contains(&BindField::Operation));
            assert_eq!(scope.record, entry.binds.contains(&BindField::RecordId));
            assert_eq!(scope.actor, entry.binds.contains(&BindField::ActorId));
            assert_eq!(
                scope.submission,
                entry.binds.contains(&BindField::SubmissionKey)
            );
            assert_eq!(
                scope.assignment,
                entry.binds.contains(&BindField::AssignmentId)
            );
            for fragment in entry.cross_owner {
                assert!(sql.contains(fragment), "{} missing {fragment}", entry.kind);
            }
        }
    }

    #[test]
    fn asset_and_form_plans_keep_their_owner_and_status_predicates() {
        for kind in [
            RD_FORM_SOURCE,
            RD_FORM_PUBLIC,
            RD_FORM_CONTENT_EXISTS,
            RD_FORM_CONTENT_ROW,
        ] {
            let sql = plan(kind).unwrap().sql;
            assert!(sql.contains("kind='form'") || sql.contains("kind='content'"), "{kind}");
            assert!(sql.contains("status='active'"), "{kind}");
        }
        for kind in [RD_CAMPAIGN_EXISTS, RD_CAMPAIGN_WITNESS, RD_CAMPAIGN_COST_WITNESS] {
            assert!(plan(kind).unwrap().sql.contains("marketing_campaign"), "{kind}");
        }
    }

    #[test]
    fn package_obligations_plan_binds_company_and_keeps_cross_owner_fragments() {
        let entry = plan(RD_PACKAGE_OBLIGATIONS).unwrap();
        assert_eq!(entry.binds, &[BindField::CompanyId]);
        assert!(entry.scope.company);
        assert!(!entry.scope.asset && !entry.scope.version && !entry.scope.campaign);
        assert_eq!(entry.sql.matches('?').count(), 1);
        assert_eq!(entry.sql.matches("SELECT ").count(), 17);
        for fragment in entry.cross_owner {
            assert!(entry.sql.contains(fragment), "missing {fragment}");
        }
        assert!(entry.sql.contains("command_receipts"));
        assert!(entry.sql.contains(crm_candidates!()));
        // The retired TS settlement projection is inlined verbatim by the
        // native read port: its candidate head and command-receipt witness stay
        // byte-identical after the TS SELECT family was deleted.
        assert!(entry.sql.contains(
            "SELECT c.*,valid.id IS NOT NULL AND EXISTS(SELECT 1 FROM marketing_assets form"
        ));
        assert!(entry.sql.contains(
            "marketing_lead_candidates c LEFT JOIN (SELECT candidate.* FROM marketing_lead_candidates candidate"
        ));
        assert!(entry.authority.contains("command_receipts"));
        assert_ne!(entry.sql, PLAN_CAMPAIGN_EXISTS);
    }

    #[test]
    fn form_lock_plans_are_byte_identical_and_leave_the_lock_tail_to_the_caller() {
        let plain = plan(RD_FORM_LOCK).unwrap();
        assert_eq!(
            plain.sql,
            "SELECT id FROM marketing_assets WHERE id=? AND company_id=?"
        );
        assert_eq!(plain.binds, &[BindField::AssetId, BindField::CompanyId]);
        assert!(!plain.sql.contains("FOR SHARE"));
        let versioned = plan(RD_FORM_LOCK_VERSIONED).unwrap();
        assert_eq!(
            versioned.sql,
            "SELECT id FROM marketing_assets WHERE id=? AND company_id=? AND version=? AND status='active'"
        );
        assert_eq!(
            versioned.binds,
            &[BindField::AssetId, BindField::CompanyId, BindField::Version]
        );
        assert!(!versioned.sql.contains("FOR SHARE"));
    }

    #[test]
    fn read_family_two_plans_are_byte_identical_to_their_retired_sites() {
        assert_eq!(
            plan(RD_FORM_ASSET_ROW).unwrap().sql,
            "SELECT id,company_id,version,status,configuration_json FROM marketing_assets WHERE id=? AND company_id=? AND kind='form'"
        );
        assert_eq!(
            plan(RD_CANDIDATE_POINT).unwrap().sql,
            "SELECT * FROM marketing_lead_candidates WHERE id=? AND company_id=? "
        );
        assert_eq!(
            plan(RD_CANDIDATE_POINT).unwrap().binds,
            &[BindField::RecordId, BindField::CompanyId]
        );
        assert_eq!(
            plan(RD_ATTACHMENT_SOURCE_ASSET).unwrap().sql,
            "SELECT (to_jsonb(source)-'version'-'updated_at')::text witness FROM marketing_assets source WHERE source.id=? AND source.company_id=?"
        );
        assert_eq!(
            plan(RD_ATTACHMENT_SOURCE_CAMPAIGN).unwrap().sql,
            "SELECT (to_jsonb(source)-'version'-'updated_at')::text witness FROM marketing_campaigns source WHERE source.id=? AND source.company_id=?"
        );
        assert_eq!(
            plan(RD_SOURCE_EXISTS).unwrap().sql,
            "SELECT 1 FROM (SELECT id FROM marketing_assets UNION ALL SELECT id FROM marketing_lead_candidates UNION ALL SELECT id FROM marketing_campaigns UNION ALL SELECT id FROM marketing_campaign_costs) actual WHERE id=?"
        );
        assert_eq!(
            plan(RD_SOURCE_EXISTS).unwrap().binds,
            &[BindField::RecordId]
        );
        assert_eq!(
            plan(RD_FORM_IMAGE_FORM).unwrap().sql,
            "SELECT company_id,status,configuration_json,to_jsonb(form)::text image FROM marketing_assets form WHERE id=? AND kind='form'"
        );
        assert_eq!(
            plan(RD_FORM_IMAGE_CONTENT).unwrap().sql,
            "SELECT to_jsonb(content)::text image FROM marketing_assets content WHERE id=? AND company_id=? AND kind='content'"
        );
        let receipt = plan(RD_FORM_IMAGE_RECEIPT).unwrap();
        assert_eq!(
            receipt.sql,
            concat!(
                "SELECT jsonb_build_array(to_jsonb(receipt),to_jsonb(candidate),to_jsonb(activated),to_jsonb(submission))::text image FROM marketing_public_receipts receipt\n",
                " JOIN marketing_lead_candidates candidate ON candidate.id=receipt.candidate_id AND candidate.company_id=? AND candidate.form_id=?\n",
                " JOIN marketing_asset_events activated ON activated.asset_id=candidate.form_id AND activated.version=candidate.form_version AND activated.action='activate' AND activated.status='active'\n",
                " JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'\n",
                " WHERE receipt.key=?"
            )
        );
        assert_eq!(
            receipt.binds,
            &[
                BindField::CompanyId,
                BindField::AssetId,
                BindField::SubmissionKey,
            ]
        );
        assert_eq!(receipt.sql.matches('?').count(), 3);
    }

    #[test]
    fn attachment_and_module_plans_are_byte_identical_to_their_retired_sites() {
        assert_eq!(
            plan(RD_ATTACHMENT_IMAGE_ASSET).unwrap().sql,
            "SELECT to_jsonb(source)::text image FROM marketing_assets source WHERE source.id=? AND source.company_id=?"
        );
        assert_eq!(
            plan(RD_ATTACHMENT_IMAGE_CAMPAIGN).unwrap().sql,
            "SELECT to_jsonb(source)::text image FROM marketing_campaigns source WHERE source.id=? AND source.company_id=?"
        );
        assert_eq!(
            plan(RD_ATTACHMENT_FACT_ASSET).unwrap().sql,
            "SELECT company_id,NULL::text branch_id,NULL::text department_id,version,kind FROM marketing_assets WHERE id=? AND company_id=?"
        );
        assert_eq!(
            plan(RD_ATTACHMENT_FACT_CAMPAIGN).unwrap().sql,
            "SELECT company_id,version FROM marketing_campaigns WHERE id=? AND company_id=?"
        );
        let member = plan(RD_MODULE_MEMBER_ALLOWED).unwrap();
        assert_eq!(
            member.sql,
            "SELECT (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text)) allowed FROM assignments WHERE id=?"
        );
        assert_eq!(member.binds, &[BindField::AssignmentId]);
        assert!(member.scope.assignment);
    }

    #[test]
    fn retired_purchase_source_and_record_reads_keep_their_exact_bytes() {
        assert_eq!(
            plan(RD_BRANCHES).unwrap().sql,
            "SELECT id,display_name name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) organization_nodes WHERE company_id=? AND kind IN ('branch','headquarters') AND status='active' AND (?::text IS NULL OR id=?) ORDER BY display_name"
        );
        assert_eq!(
            plan(RD_PURCHASE_SOURCE_ASSET).unwrap().sql,
            "SELECT id,company_id,branch_id,department_id,witness::text witness FROM (SELECT asset.id,asset.company_id,NULL::text branch_id,NULL::text department_id,(to_jsonb(asset)-'status'-'reviewed_by'-'version'-'updated_at') witness FROM marketing_assets asset) actual WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id IS NULL OR department_id=?)"
        );
        assert_eq!(
            plan(RD_PURCHASE_SOURCE_CAMPAIGN).unwrap().sql,
            "SELECT id,company_id,branch_id,department_id,witness::text witness FROM (SELECT campaign.id,campaign.company_id,NULL::text branch_id,NULL::text department_id,to_jsonb(campaign) witness FROM marketing_campaigns campaign) actual WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id IS NULL OR department_id=?)"
        );
        for kind in [
            RD_PURCHASE_SOURCE_ASSET,
            RD_PURCHASE_SOURCE_CANDIDATE,
            RD_PURCHASE_SOURCE_CAMPAIGN,
            RD_PURCHASE_SOURCE_CAMPAIGN_COST,
        ] {
            let entry = plan(kind).unwrap();
            assert_eq!(entry.binds.len(), 6, "{kind}");
            assert_eq!(entry.sql.matches('?').count(), 6, "{kind}");
            assert!(entry.sql.contains("(?::text IS NULL OR branch_id IS NULL OR branch_id=?)"), "{kind}");
            assert!(entry.sql.contains("(?::text IS NULL OR department_id IS NULL OR department_id=?)"), "{kind}");
        }
        assert_eq!(plan(RD_PURCHASE_SOURCE_CANDIDATE).unwrap().sql, "SELECT id,company_id,branch_id,department_id,witness::text witness FROM (SELECT candidate.id,candidate.company_id,candidate.branch_id,candidate.department_id,(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at') witness FROM (SELECT candidate.* FROM marketing_lead_candidates candidate\n JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version\n JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'\n JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'\n WHERE length(trim(candidate.consent_evidence))>=3) candidate) actual WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id IS NULL OR department_id=?)");
        assert_eq!(plan(RD_PURCHASE_SOURCE_CAMPAIGN_COST).unwrap().sql, "SELECT id,company_id,branch_id,department_id,witness::text witness FROM (SELECT cost.id,cost.company_id,NULL::text branch_id,NULL::text department_id,to_jsonb(cost) witness FROM marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id) actual WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id IS NULL OR department_id=?)");
        let record = plan(RD_RECORD_POINT).unwrap();
        assert_eq!(record.sql, "SELECT kind FROM (SELECT asset.id,'asset' kind,asset.company_id,asset.branch_id,asset.department_id FROM (SELECT asset.id,asset.company_id,NULL::text branch_id,NULL::text department_id,(to_jsonb(asset)-'status'-'reviewed_by'-'version'-'updated_at') witness FROM marketing_assets asset) asset UNION ALL SELECT candidate.id,'candidate',candidate.company_id,candidate.branch_id,candidate.department_id FROM (SELECT candidate.id,candidate.company_id,candidate.branch_id,candidate.department_id,(to_jsonb(candidate)-'status'-'crm_lead_id'-'reviewed_by'-'version'-'updated_at') witness FROM (SELECT candidate.* FROM marketing_lead_candidates candidate\n JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version\n JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'\n JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'\n WHERE length(trim(candidate.consent_evidence))>=3) candidate) candidate UNION ALL SELECT id,'campaign',company_id,NULL,NULL FROM marketing_campaigns UNION ALL SELECT cost.id,'campaign-cost',cost.company_id,NULL,NULL FROM marketing_campaign_costs cost JOIN marketing_campaigns campaign ON campaign.id=cost.campaign_id AND campaign.company_id=cost.company_id) actual WHERE id=? AND company_id=?");
        assert!(record.sql.starts_with("SELECT kind FROM (SELECT asset.id,'asset' kind"));
        assert!(record.sql.contains("UNION ALL SELECT candidate.id,'candidate'"));
        assert!(record.sql.contains(crm_candidates!()));
        assert!(record.sql.ends_with(") actual WHERE id=? AND company_id=?"));
        assert_eq!(record.binds, &[BindField::RecordId, BindField::CompanyId]);
    }

    #[test]
    fn retired_actor_scope_guards_keep_their_exact_shape_and_binds() {
        let reviewer = plan(RD_ATTACHMENT_REVIEWER).unwrap();
        assert_eq!(reviewer.sql, "SELECT (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_review.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.review')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_file_review.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_file_review.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_file_review.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.approve')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_file_review.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_file_review.department_id))) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_file_review");
        assert!(reviewer.sql.starts_with("SELECT (EXISTS(SELECT 1 FROM assignments g"));
        assert!(reviewer.sql.contains("iam_role_allows(g.role,g.company_id,'records.review')"));
        assert!(reviewer.sql.contains("iam_role_allows(g.role,g.company_id,'commerce.approve')"));
        assert!(reviewer.sql.ends_with(" marketing_file_review"));
        assert_eq!(reviewer.binds.len(), 9);
        let metric = plan(RD_METRIC_SCOPE).unwrap();
        assert_eq!(metric.sql, "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_metric_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_metric_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments WHERE id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array('marketing'::text))) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_metric_scope");
        assert!(metric.sql.starts_with("SELECT EXISTS(SELECT 1 FROM assignments g"));
        assert!(metric.sql.contains("jsonb_build_array('marketing'::text)"));
        assert!(metric.sql.ends_with(" marketing_metric_scope"));
        assert_eq!(metric.binds.len(), 7);
        assert_eq!(plan(RD_SCOPE_RECORDS_READ).unwrap().sql, "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_scope");
        assert_eq!(plan(RD_SCOPE_HANDOFF_COMMERCE_SALES).unwrap().sql, "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=marketing_handoff.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'commerce.sales')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=marketing_handoff.branch_id OR g.scope_kind='department' AND g.scope_node_id=marketing_handoff.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) marketing_handoff");
        for (kind, permission, alias) in [
            (RD_SCOPE_RECORDS_READ, "'records.read'", "marketing_scope"),
            (RD_SCOPE_RECORDS_WRITE, "'records.write'", "marketing_scope"),
            (RD_SCOPE_FINANCE_READ, "'finance.read'", "marketing_scope"),
            (RD_SCOPE_HANDOFF_COMMERCE_READ, "'commerce.read'", "marketing_handoff"),
            (RD_SCOPE_HANDOFF_COMMERCE_SALES, "'commerce.sales'", "marketing_handoff"),
        ] {
            let entry = plan(kind).unwrap();
            assert!(entry.sql.starts_with("SELECT EXISTS(SELECT 1 FROM assignments g"), "{kind}");
            assert!(entry.sql.contains(&format!("iam_role_allows(g.role,g.company_id,{permission})")), "{kind}");
            assert!(entry.sql.ends_with(&format!(" {alias}")), "{kind}");
            assert_eq!(entry.binds.len(), 6, "{kind}");
        }
    }

    #[test]
    fn retired_fixed_locks_keep_their_exact_bytes() {
        assert_eq!(
            plan(LK_ATTACHMENT_READ).unwrap().sql,
            "LOCK TABLE marketing_assets,marketing_campaigns IN SHARE ROW EXCLUSIVE MODE"
        );
        assert_eq!(
            plan(LK_PACKAGE_OBLIGATION).unwrap().sql,
            "LOCK TABLE marketing_assets,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_campaigns,marketing_campaign_costs,marketing_touches,marketing_public_receipts,marketing_public_limits,command_receipts IN SHARE MODE"
        );
        assert_eq!(
            plan(LK_PUBLIC_FORM_READ).unwrap().sql,
            "LOCK TABLE marketing_assets,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_public_receipts IN SHARE MODE"
        );
        assert_eq!(
            plan(LK_PURCHASE).unwrap().sql,
            "LOCK TABLE marketing_campaign_costs,marketing_public_limits,marketing_public_receipts IN SHARE ROW EXCLUSIVE MODE"
        );
        assert_eq!(
            plan(LK_FORM_CONTENT).unwrap().sql,
            "SELECT id FROM marketing_assets WHERE id=? AND company_id=? FOR SHARE"
        );
        assert_eq!(
            plan(LK_FORM_VERSIONED).unwrap().sql,
            "SELECT id FROM marketing_assets WHERE id=? AND company_id=? AND version=? AND status='active' FOR SHARE"
        );
        assert_eq!(
            plan(LK_CRM_PURCHASE_SOURCE_READ).unwrap().sql,
            "LOCK TABLE marketing_assets,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_campaigns,marketing_touches IN SHARE ROW EXCLUSIVE MODE"
        );
        assert!(plan(LK_CRM_PURCHASE_SOURCE_READ).unwrap().binds.is_empty());
        for entry in LOCKS {
            if entry.kind == LK_FORM_CONTENT {
                assert_eq!(entry.binds, &[BindField::AssetId, BindField::CompanyId]);
            } else if entry.kind == LK_FORM_VERSIONED {
                assert_eq!(
                    entry.binds,
                    &[BindField::AssetId, BindField::CompanyId, BindField::Version]
                );
            } else {
                assert!(entry.sql.starts_with("LOCK TABLE "), "{}", entry.kind);
                assert!(entry.binds.is_empty(), "{}", entry.kind);
            }
            assert_eq!(entry.sql.matches('?').count(), entry.binds.len(), "{}", entry.kind);
        }
    }

    #[test]
    fn command_receipt_prior_plan_is_byte_identical_to_the_retired_guard() {
        let entry = plan(RD_COMMAND_RECEIPT_PRIOR).unwrap();
        assert_eq!(
            entry.sql,
            "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"
        );
        assert_eq!(entry.binds, &[
            BindField::CommandId,
            BindField::Operation,
            BindField::RecordId,
            BindField::ActorId,
            BindField::CompanyId,
        ]);
        assert_eq!(entry.sql.matches('?').count(), 5);
        assert_eq!(entry.authority, "command_receipts");
        assert!(entry.scope.command && entry.scope.operation && entry.scope.record && entry.scope.actor && entry.scope.company);
    }

    #[test]
    fn workspace_work_and_evidence_plans_are_byte_identical_to_their_retired_sites() {
        let pending = plan(RD_WORK_PENDING).unwrap();
        assert_eq!(
            pending.sql,
            "SELECT * FROM marketing_lead_candidates WHERE company_id=? AND true AND status='pending' AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) ORDER BY updated_at DESC"
        );
        assert_eq!(
            pending.binds,
            &[
                BindField::CompanyId,
                BindField::BranchId,
                BindField::BranchId,
                BindField::DepartmentId,
                BindField::DepartmentId,
            ]
        );
        let purchased = plan(RD_WORK_PENDING_PURCHASED).unwrap();
        assert_eq!(
            purchased.sql,
            concat!(
                "SELECT * FROM marketing_lead_candidates WHERE company_id=? AND EXISTS(SELECT 1 FROM (",
                purchase_candidate_rows!(),
                ") native_candidate WHERE native_candidate.id=marketing_lead_candidates.id AND native_candidate.company_id=marketing_lead_candidates.company_id) AND status='pending' AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) ORDER BY updated_at DESC"
            )
        );
        assert_eq!(purchased.binds, pending.binds);
        assert!(purchased.sql.contains("native_candidate.id=marketing_lead_candidates.id"));
        for fragment in purchased.cross_owner {
            assert!(purchased.sql.contains(fragment), "missing {fragment}");
        }
        let candidate = plan(RD_EVIDENCE_CANDIDATE).unwrap();
        assert_eq!(
            candidate.sql,
            "SELECT c.id,c.contact_name,c.status,c.form_version,c.version,c.created_at,c.updated_at,c.branch_id,c.department_id,f.name form_name\n      FROM marketing_lead_candidates c JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.id=? AND c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) LIMIT 1"
        );
        assert_eq!(
            candidate.binds,
            &[
                BindField::RecordId,
                BindField::CompanyId,
                BindField::BranchId,
                BindField::BranchId,
                BindField::DepartmentId,
                BindField::DepartmentId,
            ]
        );
        let event = plan(RD_EVIDENCE_EVENT).unwrap();
        assert_eq!(
            event.sql,
            "SELECT e.id,e.candidate_id,e.event_type,e.channel,e.version event_version,e.created_at,c.contact_name,c.status candidate_status,c.version candidate_version,c.branch_id,c.department_id,f.name form_name\n      FROM marketing_engagement_events e JOIN marketing_lead_candidates c ON c.id=e.candidate_id JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n    WHERE e.id=? AND c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?)\n      AND e.created_at>=? AND e.created_at<? LIMIT 1"
        );
        assert_eq!(
            event.binds,
            &[
                BindField::RecordId,
                BindField::CompanyId,
                BindField::BranchId,
                BindField::BranchId,
                BindField::DepartmentId,
                BindField::DepartmentId,
                BindField::UserId,
                BindField::Role,
            ]
        );
        assert_eq!(event.sql.matches('?').count(), 8);
    }
    #[test]
    fn executive_evidence_search_plans_are_byte_identical_to_their_retired_sites() {
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_DEFAULT).unwrap().binds, &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_DEFAULT).unwrap().sql.matches('?').count(), 6);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_CURSOR).unwrap().binds, &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CampaignId, BindField::CampaignId, BindField::RecordId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_CURSOR).unwrap().sql.matches('?').count(), 9);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY).unwrap().binds, &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY).unwrap().sql.matches('?').count(), 10);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY_CURSOR).unwrap().binds, &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::CampaignId, BindField::CampaignId, BindField::RecordId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY_CURSOR).unwrap().sql.matches('?').count(), 13);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_DEFAULT).unwrap().binds, &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_DEFAULT).unwrap().sql.matches('?').count(), 10);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_CURSOR).unwrap().binds, &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CampaignId, BindField::CampaignId, BindField::RecordId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_CURSOR).unwrap().sql.matches('?').count(), 13);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY).unwrap().binds, &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY).unwrap().sql.matches('?').count(), 14);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY_CURSOR).unwrap().binds, &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::CampaignId, BindField::CampaignId, BindField::RecordId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY_CURSOR).unwrap().sql.matches('?').count(), 17);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_OPEN_DEFAULT).unwrap().binds, &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_OPEN_DEFAULT).unwrap().sql.matches('?').count(), 8);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_OPEN_CURSOR).unwrap().binds, &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::ActorId, BindField::ActorId, BindField::RecordId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_OPEN_CURSOR).unwrap().sql.matches('?').count(), 11);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_OPEN_QUERY).unwrap().binds, &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_OPEN_QUERY).unwrap().sql.matches('?').count(), 13);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_OPEN_QUERY_CURSOR).unwrap().binds, &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::ActorId, BindField::ActorId, BindField::RecordId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_OPEN_QUERY_CURSOR).unwrap().sql.matches('?').count(), 16);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_ENFORCED_DEFAULT).unwrap().binds, &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_ENFORCED_DEFAULT).unwrap().sql.matches('?').count(), 12);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_ENFORCED_CURSOR).unwrap().binds, &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::ActorId, BindField::ActorId, BindField::RecordId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_ENFORCED_CURSOR).unwrap().sql.matches('?').count(), 15);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY).unwrap().binds, &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY).unwrap().sql.matches('?').count(), 17);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY_CURSOR).unwrap().binds, &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::CommandId, BindField::Operation, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::AssetId, BindField::ActorId, BindField::ActorId, BindField::RecordId, BindField::Version]);
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY_CURSOR).unwrap().sql.matches('?').count(), 20);
        for kind in [RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_DEFAULT, RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_CURSOR, RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY, RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY_CURSOR, RD_EVIDENCE_SEARCH_EVENT_OPEN_DEFAULT, RD_EVIDENCE_SEARCH_EVENT_OPEN_CURSOR, RD_EVIDENCE_SEARCH_EVENT_OPEN_QUERY, RD_EVIDENCE_SEARCH_EVENT_OPEN_QUERY_CURSOR] {
            let sql = plan(kind).unwrap().sql;
            assert!(sql.contains("(SELECT * FROM marketing_lead_candidates)"), "{kind}");
            assert!(!sql.contains("marketing_metric_owned"), "{kind}");
        }
        for kind in [RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_DEFAULT, RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_CURSOR, RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY, RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY_CURSOR, RD_EVIDENCE_SEARCH_EVENT_ENFORCED_DEFAULT, RD_EVIDENCE_SEARCH_EVENT_ENFORCED_CURSOR, RD_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY, RD_EVIDENCE_SEARCH_EVENT_ENFORCED_QUERY_CURSOR] {
            let entry = plan(kind).unwrap();
            assert!(entry.sql.contains("marketing_metric_owned"), "{kind}");
            assert!(entry.sql.contains(crm_candidates!()), "{kind}");
            assert!(entry.sql.contains(assignment_read!("marketing_metric_owned", "records.read")), "{kind}");
            for fragment in entry.cross_owner {
                assert!(entry.sql.contains(fragment), "{kind} missing {fragment}");
            }
        }
        assert_eq!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_DEFAULT).unwrap().sql, "SELECT c.id,c.contact_name,c.status,c.form_version,c.version,c.created_at,c.updated_at,c.branch_id,c.department_id,f.name form_name\n      FROM (SELECT * FROM marketing_lead_candidates) c JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) ORDER BY c.contact_name,c.id LIMIT ?");
        assert_eq!(plan(RD_EVIDENCE_SEARCH_EVENT_OPEN_DEFAULT).unwrap().sql, "SELECT e.id,e.candidate_id,e.event_type,e.channel,e.version event_version,e.created_at,c.contact_name,c.status candidate_status,c.version candidate_version,c.branch_id,c.department_id,f.name form_name\n      FROM marketing_engagement_events e JOIN (SELECT * FROM marketing_lead_candidates) c ON c.id=e.candidate_id JOIN marketing_assets f ON f.id=c.form_id AND f.company_id=c.company_id\n      WHERE c.company_id=? AND (?::text IS NULL OR c.branch_id=?) AND (?::text IS NULL OR c.department_id=?) AND e.created_at>=? AND e.created_at<? ORDER BY e.created_at DESC,e.id DESC LIMIT ?");
        assert!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_QUERY).unwrap().sql.contains("position(lower(?) in lower(c.status))"));
        assert!(!plan(RD_EVIDENCE_SEARCH_CANDIDATE_OPEN_DEFAULT).unwrap().sql.contains("position(lower(?)"));
        assert!(plan(RD_EVIDENCE_SEARCH_EVENT_OPEN_QUERY_CURSOR).unwrap().sql.contains("(e.created_at<? OR (e.created_at=? AND e.id<?))"));
        assert!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_QUERY_CURSOR).unwrap().sql.contains("(c.contact_name>? OR (c.contact_name=? AND c.id>?))"));
        assert!(plan(RD_EVIDENCE_SEARCH_CANDIDATE_ENFORCED_DEFAULT).unwrap().sql.ends_with(" ORDER BY c.contact_name,c.id LIMIT ?"));
        assert!(plan(RD_EVIDENCE_SEARCH_EVENT_ENFORCED_DEFAULT).unwrap().sql.ends_with(" ORDER BY e.created_at DESC,e.id DESC LIMIT ?"));
    }

    #[test]
    fn executive_metric_plans_bind_scope_and_range_in_order() {
        let open_scope: &[BindField] = &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId];
        let enforced_scope: &[BindField] = &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId];
        for (kind, binds) in [
            (RD_EXEC_METRIC_CANDIDATE_OPEN_STATUS, open_scope),
            (RD_EXEC_METRIC_CANDIDATE_OPEN_MONTH, open_scope),
            (RD_EXEC_METRIC_CANDIDATE_OPEN_BRANCH, open_scope),
            (RD_EXEC_METRIC_CANDIDATE_OPEN_DEPARTMENT, open_scope),
            (RD_EXEC_METRIC_CANDIDATE_ENFORCED_STATUS, enforced_scope),
            (RD_EXEC_METRIC_CANDIDATE_ENFORCED_MONTH, enforced_scope),
            (RD_EXEC_METRIC_CANDIDATE_ENFORCED_BRANCH, enforced_scope),
            (RD_EXEC_METRIC_CANDIDATE_ENFORCED_DEPARTMENT, enforced_scope),
        ] {
            let entry = plan(kind).unwrap();
            assert_eq!(entry.binds, binds, "{kind}");
            assert_eq!(entry.sql.matches('?').count(), binds.len(), "{kind}");
            assert!(entry.sql.contains("label,count(*)::text value FROM"), "{kind}");
            assert!(entry.sql.ends_with(" GROUP BY 1 ORDER BY 1"), "{kind}");
        }
        let engagement_open: &[BindField] = &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs];
        let engagement_enforced: &[BindField] = &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs];
        for (kind, binds) in [
            (RD_EXEC_METRIC_ENGAGEMENT_OPEN_STATUS, engagement_open),
            (RD_EXEC_METRIC_ENGAGEMENT_OPEN_MONTH, engagement_open),
            (RD_EXEC_METRIC_ENGAGEMENT_OPEN_BRANCH, engagement_open),
            (RD_EXEC_METRIC_ENGAGEMENT_OPEN_DEPARTMENT, engagement_open),
            (RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_STATUS, engagement_enforced),
            (RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_MONTH, engagement_enforced),
            (RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_BRANCH, engagement_enforced),
            (RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_DEPARTMENT, engagement_enforced),
        ] {
            let entry = plan(kind).unwrap();
            assert_eq!(entry.binds, binds, "{kind}");
            assert!(entry.sql.contains("marketing_engagement_events e JOIN"), "{kind}");
            assert!(entry.sql.contains("AND e.created_at>=? AND e.created_at<?"), "{kind}");
        }
        assert!(plan(RD_EXEC_METRIC_CANDIDATE_OPEN_STATUS).unwrap().sql.contains("SELECT c.status label"));
        assert!(plan(RD_EXEC_METRIC_CANDIDATE_OPEN_MONTH).unwrap().sql.contains("to_char(to_timestamp(c.created_at/1000.0)"));
        assert!(plan(RD_EXEC_METRIC_CANDIDATE_OPEN_BRANCH).unwrap().sql.contains("'Branch')"));
        assert!(plan(RD_EXEC_METRIC_CANDIDATE_OPEN_DEPARTMENT).unwrap().sql.contains("'Unassigned')"));
        assert!(plan(RD_EXEC_METRIC_ENGAGEMENT_OPEN_MONTH).unwrap().sql.contains("to_char(to_timestamp(e.created_at/1000.0)"));
        for kind in [RD_EXEC_METRIC_CANDIDATE_OPEN_STATUS, RD_EXEC_METRIC_ENGAGEMENT_OPEN_MONTH] {
            assert!(plan(kind).unwrap().sql.contains("(SELECT * FROM marketing_lead_candidates)"), "{kind}");
            assert!(!plan(kind).unwrap().sql.contains("marketing_metric_owned"), "{kind}");
        }
        for kind in [RD_EXEC_METRIC_CANDIDATE_ENFORCED_BRANCH, RD_EXEC_METRIC_ENGAGEMENT_ENFORCED_DEPARTMENT] {
            let entry = plan(kind).unwrap();
            assert!(entry.sql.contains(crm_candidates!()), "{kind}");
            assert!(entry.sql.contains(assignment_read!("marketing_metric_owned", "records.read")), "{kind}");
            assert!(entry.sql.contains("marketing_metric_clock"), "{kind}");
            for fragment in entry.cross_owner { assert!(entry.sql.contains(fragment), "{kind} missing {fragment}"); }
        }
    }

    fn source_actor(permissions: &[&str], modules: &[&str]) -> SourceReadActor<'static> {
        SourceReadActor {
            company_id: "company-1",
            branch_id: Some("branch-1"),
            department_id: None,
            assignment_id: "assignment-1",
            user_id: "user-1",
            role: "owner",
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            modules: modules.iter().map(|m| (*m).to_owned()).collect(),
        }
    }

    #[test]
    fn records_scope_permitted_binds_match_placeholders_in_ts_order() {
        let (sql, binds) = marketing_source_read_scope(&source_actor(
            &["records.read"],
            &["marketing"],
        ));
        assert_eq!(binds.len(), 10);
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(
            binds,
            vec![
                Some("branch-1".to_owned()),
                Some("branch-1".to_owned()),
                None,
                None,
                Some("branch-1".to_owned()),
                None,
                Some("assignment-1".to_owned()),
                Some("user-1".to_owned()),
                Some("owner".to_owned()),
                Some("assignment-1".to_owned()),
            ]
        );
        assert!(sql.starts_with(
            "(NOT EXISTS(SELECT 1 FROM (SELECT id FROM marketing_assets UNION ALL SELECT id FROM marketing_lead_candidates UNION ALL SELECT id FROM marketing_campaigns UNION ALL SELECT id FROM marketing_campaign_costs) native_marketing WHERE native_marketing.id=workspace_records.id) OR EXISTS(WITH marketing_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM (SELECT asset.id,'asset' kind,"
        ));
        assert!(sql.contains(
            "marketing_source.id=workspace_records.id AND marketing_source.company_id=workspace_records.company_id AND TRUE AND (marketing_source.branch_id IS NULL OR ?::text IS NULL OR marketing_source.branch_id=?)"
        ));
        assert!(sql.contains(purchase_asset_rows!()));
        assert!(sql.contains(purchase_candidate_rows!()));
        assert!(sql.contains(crm_candidates!()));
        assert!(sql.contains(
            "purchase.package_id='sales-marketing' AND purchase.package_version=1"
        ));
        assert!(sql.contains(
            "parent.package_id='sales' AND parent.package_version IN (1)"
        ));
        assert!(sql.contains(
            "COALESCE(marketing_source.branch_id,?::text) branch_id,COALESCE(marketing_source.department_id,?::text) department_id) marketing_authority WHERE "
        ));
        assert!(sql.contains(assignment_read!("marketing_authority", "records.read")));
        assert!(sql.contains(
            "EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array('marketing'::text)))"
        ));
        assert!(sql.ends_with("jsonb_build_array('marketing'::text)))))"));
        // The purchase rows reuse the registered record-point union.
        let record_point = plan(RD_RECORD_POINT).unwrap().sql;
        let start = sql.find("(SELECT asset.id,'asset' kind,").unwrap() + 1;
        let end = sql.find(") marketing_source CROSS JOIN").unwrap();
        assert!(record_point.contains(&sql[start..end]));
    }

    #[test]
    fn records_scope_not_permitted_renders_false_with_same_binds() {
        for actor in [
            source_actor(&[], &["marketing"]),
            source_actor(&["records.read"], &["finance"]),
            source_actor(&[], &[]),
        ] {
            let (sql, binds) = marketing_source_read_scope(&actor);
            assert_eq!(sql.matches('?').count(), binds.len());
            assert!(sql.starts_with("(NOT EXISTS(SELECT 1 FROM (SELECT id FROM marketing_assets"));
            assert!(sql.contains("AND FALSE AND (marketing_source.branch_id IS NULL"));
            assert!(!sql.contains("AND TRUE AND"));
        }
    }
}
