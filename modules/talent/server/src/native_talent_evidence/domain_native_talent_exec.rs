//! Pure domain for the native Talent executive evidence-search and metric
//! row reads.
//!
//! The statements below are the Postgres-positional successors of the
//! retired TypeScript `talent_rd_exec_*` plan reads (and the
//! `talent_rd_metric_*` gate reads) in `native_talent_read_sql.rs`: same
//! predicates, same bind order, with `?` placeholders renumbered
//! sequentially to `$1`..`$n`. They are executed only by the Postgres
//! adapter; no caller SQL is ever accepted. The retained registry kinds
//! stay registered for the caller-unit plan consumers; this owner route
//! returns rows directly instead of another statement.

use crate::native_talent_evidence::domain_native_talent_evidence::{EvidenceMetric, invalid};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Parity with the retired TypeScript metric gate: enforced mode without
/// module access, reviewer permissions, current authority or purchased
/// history refuses the source.
pub fn metric_source_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "METRIC_SOURCE_UNAVAILABLE",
        "Recruitment history and current reviewer authority are required.",
    )
}

/// Metric row breakdown discriminator carried on the wire.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MetricBreakdown {
    Default,
    Status,
    Branch,
    Department,
}

impl MetricBreakdown {
    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        match value {
            "default" => Ok(Self::Default),
            "status" => Ok(Self::Status),
            "branch" => Ok(Self::Branch),
            "department" => Ok(Self::Department),
            _ => Err(invalid()),
        }
    }
}

/// Registry kind and owner statement for one evidence-search variant.
/// Enforced variants carry the two assignment witnesses and the
/// purchased-history predicate; open variants carry neither, exactly as
/// the retired plan kinds did.
pub fn evidence_variant(
    metric: EvidenceMetric,
    enforced: bool,
    has_query: bool,
    has_cursor: bool,
) -> (&'static str, &'static str) {
    match (metric, enforced, has_query, has_cursor) {
        (EvidenceMetric::OpenRequisitions, false, false, false) => (
            "talent_rd_exec_evidence_open_requisitions_open_default",
            RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_DEFAULT_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, false, false, true) => (
            "talent_rd_exec_evidence_open_requisitions_open_cursor",
            RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_CURSOR_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, false, true, false) => (
            "talent_rd_exec_evidence_open_requisitions_open_query",
            RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, false, true, true) => (
            "talent_rd_exec_evidence_open_requisitions_open_query_cursor",
            RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_CURSOR_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, true, false, false) => (
            "talent_rd_exec_evidence_open_requisitions_enforced_default",
            RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_DEFAULT_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, true, false, true) => (
            "talent_rd_exec_evidence_open_requisitions_enforced_cursor",
            RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_CURSOR_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, true, true, false) => (
            "talent_rd_exec_evidence_open_requisitions_enforced_query",
            RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, true, true, true) => (
            "talent_rd_exec_evidence_open_requisitions_enforced_query_cursor",
            RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_CURSOR_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, false, false, false) => (
            "talent_rd_exec_evidence_application_stage_counts_open_default",
            RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, false, false, true) => (
            "talent_rd_exec_evidence_application_stage_counts_open_cursor",
            RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_CURSOR_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, false, true, false) => (
            "talent_rd_exec_evidence_application_stage_counts_open_query",
            RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, false, true, true) => (
            "talent_rd_exec_evidence_application_stage_counts_open_query_cursor",
            RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_CURSOR_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, true, false, false) => (
            "talent_rd_exec_evidence_application_stage_counts_enforced_default",
            RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, true, false, true) => (
            "talent_rd_exec_evidence_application_stage_counts_enforced_cursor",
            RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_CURSOR_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, true, true, false) => (
            "talent_rd_exec_evidence_application_stage_counts_enforced_query",
            RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, true, true, true) => (
            "talent_rd_exec_evidence_application_stage_counts_enforced_query_cursor",
            RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_CURSOR_SQL,
        ),
    }
}

/// Registry kind and owner statement for one metric-row variant. The
/// application-stage metric has no status breakdown; it resolves to the
/// default grouping exactly as the retired TypeScript selection did.
pub fn metric_variant(
    metric: EvidenceMetric,
    enforced: bool,
    breakdown: MetricBreakdown,
) -> (&'static str, &'static str) {
    let breakdown = if metric == EvidenceMetric::ApplicationStageCounts
        && breakdown == MetricBreakdown::Status
    {
        MetricBreakdown::Default
    } else {
        breakdown
    };
    match (metric, enforced, breakdown) {
        (EvidenceMetric::OpenRequisitions, false, MetricBreakdown::Default) => (
            "talent_rd_exec_metric_open_requisitions_open_default",
            RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEFAULT_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, false, MetricBreakdown::Status) => (
            "talent_rd_exec_metric_open_requisitions_open_status",
            RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_STATUS_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, false, MetricBreakdown::Branch) => (
            "talent_rd_exec_metric_open_requisitions_open_branch",
            RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_BRANCH_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, false, MetricBreakdown::Department) => (
            "talent_rd_exec_metric_open_requisitions_open_department",
            RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEPARTMENT_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, true, MetricBreakdown::Default) => (
            "talent_rd_exec_metric_open_requisitions_enforced_default",
            RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEFAULT_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, true, MetricBreakdown::Status) => (
            "talent_rd_exec_metric_open_requisitions_enforced_status",
            RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_STATUS_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, true, MetricBreakdown::Branch) => (
            "talent_rd_exec_metric_open_requisitions_enforced_branch",
            RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_BRANCH_SQL,
        ),
        (EvidenceMetric::OpenRequisitions, true, MetricBreakdown::Department) => (
            "talent_rd_exec_metric_open_requisitions_enforced_department",
            RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEPARTMENT_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, false, MetricBreakdown::Default) => (
            "talent_rd_exec_metric_application_stage_counts_open_default",
            RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, false, MetricBreakdown::Branch) => (
            "talent_rd_exec_metric_application_stage_counts_open_branch",
            RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_BRANCH_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, false, MetricBreakdown::Department) => (
            "talent_rd_exec_metric_application_stage_counts_open_department",
            RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEPARTMENT_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, true, MetricBreakdown::Default) => (
            "talent_rd_exec_metric_application_stage_counts_enforced_default",
            RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, true, MetricBreakdown::Branch) => (
            "talent_rd_exec_metric_application_stage_counts_enforced_branch",
            RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_BRANCH_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, true, MetricBreakdown::Department) => (
            "talent_rd_exec_metric_application_stage_counts_enforced_department",
            RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEPARTMENT_SQL,
        ),
        (EvidenceMetric::ApplicationStageCounts, _, MetricBreakdown::Status) => {
            unreachable!("status breakdown normalized to default above")
        }
    }
}

pub const RD_METRIC_AUTHORITY_SQL: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_scope.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_scope.department_id)) allowed FROM (SELECT $7::text company_id,$8::text branch_id,$9::text department_id) talent_metric_scope"#;
pub const EVIDENCE_ACTOR_AUTHORITY_SQL: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=$4
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=$5::text OR g.scope_kind='department' AND g.scope_node_id=$6::text)) allowed"#;
pub const RD_METRIC_HISTORY_SQL: &str = r#"SELECT EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_history_scope.company_id AND starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND state<>'inactive'
    UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_history_scope.company_id AND retained_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1) positions_history, EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_history_scope.company_id AND starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND state<>'inactive'
    UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_history_scope.company_id AND retained_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1) applications_history FROM (SELECT $1::text company_id) talent_metric_history_scope"#;
pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEFAULT_SQL: &str = r#"SELECT r.job_title label,count(*)::text value FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_STATUS_SQL: &str = r#"SELECT r.status label,count(*)::text value FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_BRANCH_SQL: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.branch_id AND n.company_id=r.company_id),'Branch') label,count(*)::text value FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEPARTMENT_SQL: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.department_id AND n.company_id=r.company_id),'Unassigned') label,count(*)::text value FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEFAULT_SQL: &str = r#"SELECT r.job_title label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_STATUS_SQL: &str = r#"SELECT r.status label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_BRANCH_SQL: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.branch_id AND n.company_id=r.company_id),'Branch') label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEPARTMENT_SQL: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.department_id AND n.company_id=r.company_id),'Unassigned') label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND r.status='open' GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT_SQL: &str = r#"SELECT a.status label,count(*)::text value FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND a.updated_at>=$6 AND a.updated_at<$7 GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_BRANCH_SQL: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.branch_id AND n.company_id=r.company_id),'Branch') label,count(*)::text value FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND a.updated_at>=$6 AND a.updated_at<$7 GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEPARTMENT_SQL: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.department_id AND n.company_id=r.company_id),'Unassigned') label,count(*)::text value FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND a.updated_at>=$6 AND a.updated_at<$7 GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT_SQL: &str = r#"SELECT a.status label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND a.updated_at>=$12 AND a.updated_at<$13 GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_BRANCH_SQL: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.branch_id AND n.company_id=r.company_id),'Branch') label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND a.updated_at>=$12 AND a.updated_at<$13 GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEPARTMENT_SQL: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n WHERE n.id=r.department_id AND n.company_id=r.company_id),'Unassigned') label,count(*)::text value FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND a.updated_at>=$12 AND a.updated_at<$13 GROUP BY 1 ORDER BY 1"#;
pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_DEFAULT_SQL: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND r.status='open'
      ORDER BY r.job_title,r.id LIMIT $6"#;
pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_CURSOR_SQL: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND r.status='open' AND (r.job_title>$6 OR (r.job_title=$7 AND r.id>$8))
      ORDER BY r.job_title,r.id LIMIT $9"#;
pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_SQL: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND r.status='open' AND (position(lower($6) in lower(r.job_title))>0 OR position(lower($7) in lower(r.status))>0
        OR position(lower($8) in r.target_start_date)>0)
      ORDER BY r.job_title,r.id LIMIT $9"#;
pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_CURSOR_SQL: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (SELECT * FROM talent_requisitions) r WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND r.status='open' AND (position(lower($6) in lower(r.job_title))>0 OR position(lower($7) in lower(r.status))>0
        OR position(lower($8) in r.target_start_date)>0) AND (r.job_title>$9 OR (r.job_title=$10 AND r.id>$11))
      ORDER BY r.job_title,r.id LIMIT $12"#;
pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_DEFAULT_SQL: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND r.status='open'
      ORDER BY r.job_title,r.id LIMIT $12"#;
pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_CURSOR_SQL: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND r.status='open' AND (r.job_title>$12 OR (r.job_title=$13 AND r.id>$14))
      ORDER BY r.job_title,r.id LIMIT $15"#;
pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_SQL: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND r.status='open' AND (position(lower($12) in lower(r.job_title))>0 OR position(lower($13) in lower(r.status))>0
        OR position(lower($14) in r.target_start_date)>0)
      ORDER BY r.job_title,r.id LIMIT $15"#;
pub const RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_CURSOR_SQL: &str = r#"SELECT r.id,r.job_title,r.target_start_date,r.status,r.version,r.updated_at,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT * FROM talent_requisitions) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) r WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND r.status='open' AND (position(lower($12) in lower(r.job_title))>0 OR position(lower($13) in lower(r.status))>0
        OR position(lower($14) in r.target_start_date)>0) AND (r.job_title>$15 OR (r.job_title=$16 AND r.id>$17))
      ORDER BY r.job_title,r.id LIMIT $18"#;
pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT_SQL: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND a.updated_at>=$6 AND a.updated_at<$7
      ORDER BY a.updated_at DESC,a.id DESC LIMIT $8"#;
pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_CURSOR_SQL: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND a.updated_at>=$6 AND a.updated_at<$7 AND (a.updated_at<$8 OR (a.updated_at=$9 AND a.id<$10))
      ORDER BY a.updated_at DESC,a.id DESC LIMIT $11"#;
pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_SQL: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND a.updated_at>=$6 AND a.updated_at<$7 AND (position(lower($8) in lower(r.job_title))>0 OR position(lower($9) in lower(a.status))>0
        OR position(lower($10) in to_char(to_timestamp(a.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)
      ORDER BY a.updated_at DESC,a.id DESC LIMIT $11"#;
pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_CURSOR_SQL: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=$1 AND ($2::text IS NULL OR r.branch_id=$3) AND ($4::text IS NULL OR r.department_id=$5) AND a.updated_at>=$6 AND a.updated_at<$7 AND (position(lower($8) in lower(r.job_title))>0 OR position(lower($9) in lower(a.status))>0
        OR position(lower($10) in to_char(to_timestamp(a.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0) AND (a.updated_at<$11 OR (a.updated_at=$12 AND a.id<$13))
      ORDER BY a.updated_at DESC,a.id DESC LIMIT $14"#;
pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT_SQL: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND a.updated_at>=$12 AND a.updated_at<$13
      ORDER BY a.updated_at DESC,a.id DESC LIMIT $14"#;
pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_CURSOR_SQL: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND a.updated_at>=$12 AND a.updated_at<$13 AND (a.updated_at<$14 OR (a.updated_at=$15 AND a.id<$16))
      ORDER BY a.updated_at DESC,a.id DESC LIMIT $17"#;
pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_SQL: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND a.updated_at>=$12 AND a.updated_at<$13 AND (position(lower($14) in lower(r.job_title))>0 OR position(lower($15) in lower(a.status))>0
        OR position(lower($16) in to_char(to_timestamp(a.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0)
      ORDER BY a.updated_at DESC,a.id DESC LIMIT $17"#;
pub const RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_CURSOR_SQL: &str = r#"SELECT a.id,a.requisition_id,a.status,a.version,a.updated_at,r.job_title,r.branch_id,r.department_id
      FROM (WITH talent_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT talent_metric_owned.* FROM (SELECT a.*,r.branch_id,r.department_id FROM talent_applications a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id JOIN talent_candidates c ON c.id=a.candidate_id AND c.company_id=a.company_id) talent_metric_owned CROSS JOIN talent_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=$4 AND g.user_id=$5 AND g.role=$6 AND g.company_id=talent_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.review')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=talent_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=talent_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=talent_metric_owned.company_id AND starts_at<=talent_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=talent_metric_owned.company_id AND retained_at<=talent_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='recruit' AND purchase.package_version=1)))) a JOIN talent_requisitions r ON r.id=a.requisition_id AND r.company_id=a.company_id
      WHERE r.company_id=$7 AND ($8::text IS NULL OR r.branch_id=$9) AND ($10::text IS NULL OR r.department_id=$11) AND a.updated_at>=$12 AND a.updated_at<$13 AND (position(lower($14) in lower(r.job_title))>0 OR position(lower($15) in lower(a.status))>0
        OR position(lower($16) in to_char(to_timestamp(a.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM-DD'))>0) AND (a.updated_at<$17 OR (a.updated_at=$18 AND a.id<$19))
      ORDER BY a.updated_at DESC,a.id DESC LIMIT $20"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const ALL_SQL: &[&str] = &[
        RD_METRIC_AUTHORITY_SQL,
        RD_METRIC_HISTORY_SQL,
        RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEFAULT_SQL,
        RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_STATUS_SQL,
        RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_BRANCH_SQL,
        RD_EXEC_METRIC_OPEN_REQUISITIONS_OPEN_DEPARTMENT_SQL,
        RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEFAULT_SQL,
        RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_STATUS_SQL,
        RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_BRANCH_SQL,
        RD_EXEC_METRIC_OPEN_REQUISITIONS_ENFORCED_DEPARTMENT_SQL,
        RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT_SQL,
        RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_BRANCH_SQL,
        RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_OPEN_DEPARTMENT_SQL,
        RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT_SQL,
        RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_BRANCH_SQL,
        RD_EXEC_METRIC_APPLICATION_STAGE_COUNTS_ENFORCED_DEPARTMENT_SQL,
        RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_DEFAULT_SQL,
        RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_CURSOR_SQL,
        RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_SQL,
        RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_OPEN_QUERY_CURSOR_SQL,
        RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_DEFAULT_SQL,
        RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_CURSOR_SQL,
        RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_SQL,
        RD_EXEC_EVIDENCE_OPEN_REQUISITIONS_ENFORCED_QUERY_CURSOR_SQL,
        RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_DEFAULT_SQL,
        RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_CURSOR_SQL,
        RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_SQL,
        RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_OPEN_QUERY_CURSOR_SQL,
        RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_DEFAULT_SQL,
        RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_CURSOR_SQL,
        RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_SQL,
        RD_EXEC_EVIDENCE_APPLICATION_STAGE_COUNTS_ENFORCED_QUERY_CURSOR_SQL,
    ];

    fn bind_numbers(sql: &str) -> BTreeSet<usize> {
        let mut found = BTreeSet::new();
        let bytes = sql.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'$' {
                let mut j = i + 1;
                let mut value = 0usize;
                let mut digits = false;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    value = value * 10 + usize::from(bytes[j] - b'0');
                    j += 1;
                    digits = true;
                }
                if digits {
                    found.insert(value);
                    i = j;
                    continue;
                }
            }
            i += 1;
        }
        found
    }

    #[test]
    fn every_projection_is_owner_local_select_only_with_sequential_binds() {
        assert_eq!(ALL_SQL.len(), 32);
        for sql in ALL_SQL {
            assert!(sql.starts_with("SELECT "), "exec read must be SELECT-only");
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
            ] {
                assert!(
                    !sql.contains(forbidden),
                    "exec read must not mutate: {forbidden}"
                );
            }
            assert!(
                sql.contains("talent_"),
                "exec read must stay on owner tables"
            );
            assert!(
                !sql.contains('?'),
                "bind markers must be Postgres positional"
            );
            let numbers = bind_numbers(sql);
            let max = *numbers.iter().max().expect("at least one bind");
            assert_eq!(numbers.len(), max, "binds must be sequential $1..=${max}");
            for expected in 1..=max {
                assert!(numbers.contains(&expected), "missing bind ${expected}");
            }
        }
    }

    #[test]
    fn variant_selection_covers_every_registered_kind() {
        let mut evidence = BTreeSet::new();
        for metric in [
            EvidenceMetric::OpenRequisitions,
            EvidenceMetric::ApplicationStageCounts,
        ] {
            for enforced in [false, true] {
                for query in [false, true] {
                    for cursor in [false, true] {
                        let (kind, sql) = evidence_variant(metric, enforced, query, cursor);
                        assert!(kind.starts_with("talent_rd_exec_evidence_"));
                        assert!(ALL_SQL.contains(&sql));
                        evidence.insert(kind);
                    }
                }
            }
        }
        assert_eq!(evidence.len(), 16);
        let mut metric_kinds = BTreeSet::new();
        for enforced in [false, true] {
            for breakdown in [
                MetricBreakdown::Default,
                MetricBreakdown::Status,
                MetricBreakdown::Branch,
                MetricBreakdown::Department,
            ] {
                let (kind, sql) =
                    metric_variant(EvidenceMetric::OpenRequisitions, enforced, breakdown);
                assert!(kind.starts_with("talent_rd_exec_metric_open_requisitions_"));
                assert!(ALL_SQL.contains(&sql));
                metric_kinds.insert(kind);
            }
        }
        assert_eq!(metric_kinds.len(), 8);
        // Application-stage status resolves to the default grouping.
        assert_eq!(
            metric_variant(
                EvidenceMetric::ApplicationStageCounts,
                false,
                MetricBreakdown::Status,
            ),
            metric_variant(
                EvidenceMetric::ApplicationStageCounts,
                false,
                MetricBreakdown::Default,
            )
        );
        assert_eq!(
            MetricBreakdown::parse("branch").unwrap(),
            MetricBreakdown::Branch
        );
        assert!(MetricBreakdown::parse("other").is_err());
    }
}
