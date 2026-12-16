//! Postgres owner backend for the native executive report reads.
//!
//! Runtime-owned tables (`executive_reports`, `executive_report_shares`,
//! `executive_report_revisions`, `executive_generation_jobs`) execute the
//! closed statements from [`crate::domain::executive_report`], which mirror
//! `read-tail-sources.json` plus the exact tails the TS adapter binds.
//! People-payroll and identity-access owner reads execute byte-identical
//! copies of the owner registry statements (`people_payroll_rd_exec_*` in
//! the people-payroll `native_read_sql` registry and `pc_exec_*` in the
//! identity-access control-read-plan registry) with `?` renumbered to `$n`
//! in order; those owners are not dependencies of this crate, so the text
//! is carried here with the kind named per statement. Cross-owner metric,
//! catalog, IAM-role and AI-context facts stay behind
//! [`ExecutiveReportPorts`]; this backend never invents them.
use crate::adapters::executive_report_http::{
    ExecutiveReportFuture, ExecutiveReportRepository, ExecutiveReportService,
};
use crate::domain::executive_report::{
    AccessSetupRow, GENERATION_HISTORY_SQL, GenerationJobRow, LibraryRow, OwnershipCandidateRow,
    PreviewAssignmentRow, REPORT_ACCESS_SQL, REPORT_LIBRARY_SQL, REPORT_OWNERSHIP_SHARES_SQL,
    REPORT_VIEW_REVISIONS_SQL, REPORT_VIEW_SHARES_SQL, RecipientRow, ReportRow, RevisionRow,
    SHARE_ACCESS_SQL, ShareRefRow, ShareRow,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row as _;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_REPORT_STORE_UNAVAILABLE",
        "The executive report could not be read.",
    )
}

type PgRow = sqlx::postgres::PgRow;

fn text(row: &PgRow, name: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(name).map_err(|_| unavailable())
}

fn opt_text(row: &PgRow, name: &str) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(name)
        .map_err(|_| unavailable())
}

fn int(row: &PgRow, name: &str) -> Result<i64, BusinessError> {
    if let Ok(value) = row.try_get::<i64, _>(name) {
        return Ok(value);
    }
    if let Ok(value) = row.try_get::<i32, _>(name) {
        return Ok(i64::from(value));
    }
    row.try_get::<i16, _>(name)
        .map(i64::from)
        .map_err(|_| unavailable())
}

fn opt_int(row: &PgRow, name: &str) -> Result<Option<i64>, BusinessError> {
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return Ok(Some(value));
    }
    if let Ok(Some(value)) = row.try_get::<Option<i32>, _>(name) {
        return Ok(Some(i64::from(value)));
    }
    match row.try_get::<Option<i64>, _>(name) {
        Ok(value) => Ok(value),
        Err(_) => Err(unavailable()),
    }
}

fn report_row(row: &PgRow) -> Result<ReportRow, BusinessError> {
    Ok(ReportRow {
        id: text(row, "id")?,
        company_id: text(row, "company_id")?,
        owner_id: text(row, "owner_id")?,
        definition_json: text(row, "definition_json")?,
        filters_json: text(row, "filters_json")?,
        version: int(row, "version")?,
        updated_at: int(row, "updated_at")?,
    })
}

fn share_row(row: &PgRow) -> Result<ShareRow, BusinessError> {
    Ok(ShareRow {
        id: text(row, "id")?,
        report_id: text(row, "report_id")?,
        company_id: text(row, "company_id")?,
        recipient_id: text(row, "recipient_id")?,
        recipient_name: text(row, "recipient_name")?,
        role: text(row, "role")?,
        mode: text(row, "mode")?,
        widget_ids_json: text(row, "widget_ids_json")?,
        definition_json: text(row, "definition_json")?,
        filters_json: text(row, "filters_json")?,
        publisher_json: text(row, "publisher_json")?,
        expires_at: opt_int(row, "expires_at")?,
        revoked_at: opt_int(row, "revoked_at")?,
        version: int(row, "version")?,
    })
}

fn preview_row(row: &PgRow) -> Result<PreviewAssignmentRow, BusinessError> {
    Ok(PreviewAssignmentRow {
        id: text(row, "id")?,
        role: text(row, "role")?,
        modules_json: text(row, "modules_json")?,
        company_id: text(row, "company_id")?,
        branch_id: opt_text(row, "branch_id")?,
        version: int(row, "version")?,
        valid_until: int(row, "valid_until")?,
        scope_kind: text(row, "scope_kind")?,
        scope_node_id: opt_text(row, "scope_node_id")?,
        scope_name: opt_text(row, "scope_name")?,
        scope_slug: opt_text(row, "scope_slug")?,
        scope_branch_id: opt_text(row, "scope_branch_id")?,
        scope_branch_name: opt_text(row, "scope_branch_name")?,
        scope_branch_slug: opt_text(row, "scope_branch_slug")?,
    })
}

/// `people_payroll_rd_exec_library_access` (binds: now, now, now, company).
pub const SQL_RD_EXEC_LIBRARY_ACCESS_PG: &str = r#"SELECT DISTINCT p.id,p.legal_name name,l.level_number level,
    EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.company_id=p.company_id AND a.user_id=p.user_id AND a.revoked_at IS NULL AND a.valid_from<=$1 AND a.valid_until>$2 AND iam_assignment_active(a.id,$3) AND iam_role_allows(a.role,a.company_id,'executive.access') AND iam_role_allows(a.role,a.company_id,'executive.report.create')) ready
    FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id
    WHERE p.company_id=$4 AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND l.active=1 AND l.level_number IN (1,2)
    AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) ORDER BY l.level_number,p.legal_name LIMIT 100"#;

/// `people_payroll_rd_exec_recipients` (binds: company, user, q, now x4).
pub const SQL_RD_EXEC_RECIPIENTS_PG: &str = r#"SELECT DISTINCT p.user_id id,p.legal_name name FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.user_id IS NOT NULL AND p.user_id<>$2 AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) AND strpos(lower(p.legal_name),lower($3))>0 AND iam_principal_active(p.user_id,p.company_id,$4) AND EXISTS(SELECT 1 FROM (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a WHERE a.company_id=p.company_id AND a.user_id=p.user_id AND a.revoked_at IS NULL AND a.valid_from<=$5 AND a.valid_until>$6 AND iam_assignment_active(a.id,$7)) ORDER BY p.legal_name LIMIT 40"#;

/// `people_payroll_rd_exec_report_access` (binds: company, user).
pub const SQL_EXEC_REPORT_ACCESS_PG: &str = r#"SELECT 1 FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.user_id=$2 AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) LIMIT 1"#;

/// `people_payroll_rd_exec_preview_assignment` (binds: company, user, now).
pub const SQL_EXEC_PREVIEW_ASSIGNMENT_PG: &str = r#"SELECT 1 FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.user_id=$2 AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) AND iam_principal_active(p.user_id,p.company_id,$3) LIMIT 1"#;

/// `people_payroll_rd_exec_ownership_candidates` (binds: company, user, now x4).
pub const SQL_RD_EXEC_OWNERSHIP_CANDIDATES_PG: &str = r#"SELECT a.id,a.role,a.modules_json,a.company_id,a.branch_id,a.version,a.valid_until,a.scope_kind,a.scope_node_id,
      p.user_id,n.display_name scope_name,n.slug scope_slug,b.id scope_branch_id,b.display_name scope_branch_name,b.slug scope_branch_slug,p.legal_name
    FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id
    JOIN (SELECT "id","company_id","code","name","rank","active","version","created_at","updated_at","level_number" FROM staff_levels) l ON l.id=e.level_id AND l.company_id=e.company_id AND l.active=1 AND l.level_number IN (1,2)
    JOIN (SELECT "id","user_id","role","modules_json","company_id","branch_id","valid_from","valid_until","revoked_at","version","scope_kind","scope_node_id","parent_id","source","source_id" FROM assignments) a ON a.company_id=p.company_id AND a.user_id=p.user_id
    JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) c ON c.id=a.company_id AND c.kind='company' AND c.status='active'
    LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n ON n.id=a.scope_node_id AND n.company_id=a.company_id
    LEFT JOIN (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) b ON b.id=CASE WHEN a.scope_kind='branch' THEN a.scope_node_id WHEN a.scope_kind='department' THEN COALESCE(a.branch_id,n.branch_id) ELSE NULL END AND b.kind='branch' AND b.company_id=a.company_id AND b.status='active'
    WHERE p.company_id=$1 AND p.user_id IS NOT NULL AND p.user_id<>$2 AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active'
      AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
      AND a.revoked_at IS NULL AND a.valid_from<=$3 AND a.valid_until>$4 AND iam_assignment_active(a.id,$5) AND iam_principal_active(a.user_id,a.company_id,$6)
      AND EXISTS(SELECT 1 FROM (SELECT "company_id","id","name","built_in","published_revision","status" FROM iam_roles) r JOIN (SELECT "company_id","role_id","revision","permissions_json","grantable_json","scopes_json","created_by","created_at" FROM iam_role_revisions) rv ON rv.company_id=r.company_id AND rv.role_id=r.id AND rv.revision=r.published_revision
        WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active'
          AND rv.permissions_json @> '["executive.access","executive.report.create","executive.report.edit","executive.report.share"]'::jsonb)
      AND (a.scope_kind='holding' OR (n.status='active' AND ((a.scope_kind='branch' AND n.kind='branch') OR (a.scope_kind='department' AND n.kind='department' AND (n.branch_id IS NULL OR n.branch_id=b.id)))))
    ORDER BY p.legal_name,a.scope_kind,a.role,a.id LIMIT 500"#;

/// `pc_exec_recipient_preview_assignments` (binds: company, recipient, now x4).
pub const SQL_EXEC_RECIPIENT_PREVIEW_ASSIGNMENTS_PG: &str = r#"SELECT a.id,a.role,a.modules_json,a.company_id,a.branch_id,a.version,a.valid_until,a.scope_kind,a.scope_node_id,
      n.display_name scope_name,n.slug scope_slug,b.id scope_branch_id,b.display_name scope_branch_name,b.slug scope_branch_slug
    FROM assignments a JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) c ON c.id=a.company_id AND c.kind='company' AND c.status='active'
    LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) n ON n.id=a.scope_node_id AND n.company_id=a.company_id
    LEFT JOIN (SELECT "id", "kind", "slug", "display_name", "parent_id", "company_id", "branch_id", "status", "hierarchy_revision" FROM organization_nodes) b ON b.id=CASE WHEN a.scope_kind='branch' THEN a.scope_node_id WHEN a.scope_kind='department' THEN COALESCE(a.branch_id,n.branch_id) ELSE NULL END AND b.kind='branch' AND b.company_id=a.company_id AND b.status='active'
    WHERE a.company_id=$1 AND a.user_id=$2 AND a.revoked_at IS NULL AND a.valid_from<=$3 AND a.valid_until>$4 AND iam_assignment_active(a.id,$5)
      AND iam_principal_active(a.user_id,a.company_id,$6) AND (a.scope_kind='holding' OR (n.status='active' AND ((a.scope_kind='branch' AND n.kind='branch') OR (a.scope_kind='department' AND n.kind='department' AND (n.branch_id IS NULL OR n.branch_id=b.id)))))
    ORDER BY a.scope_kind,a.role,a.id"#;

/// `pc_exec_recipient_active_contexts` (binds: company, recipient, now).
pub const SQL_EXEC_RECIPIENT_ACTIVE_CONTEXTS_PG: &str = r#"SELECT assignment_id FROM active_work_contexts WHERE company_id=$1 AND user_id=$2 AND expires_at>$3 AND assignment_id IS NOT NULL ORDER BY updated_at DESC"#;

/// `pc_exec_active_context_assignments_json` (binds: company, now, ids json).
pub const SQL_EXEC_ACTIVE_CONTEXT_ASSIGNMENTS_JSON_PG: &str = r#"SELECT assignment_id FROM active_work_contexts WHERE company_id=$1 AND expires_at>$2 AND assignment_id IN (SELECT jsonb_array_elements_text($3::jsonb))"#;

pub struct PgExecutiveReportRepository {
    pool: DatabasePool,
}

impl PgExecutiveReportRepository {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ExecutiveReportRepository for PgExecutiveReportRepository {
    fn report_access_row<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
    ) -> ExecutiveReportFuture<'a, Option<ReportRow>> {
        Box::pin(async move {
            let row = sqlx::query(REPORT_ACCESS_SQL)
                .bind(id)
                .bind(company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|r| report_row(&r)).transpose()
        })
    }

    fn report_access_share<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> ExecutiveReportFuture<'a, Option<ShareRow>> {
        Box::pin(async move {
            let row = sqlx::query(SHARE_ACCESS_SQL)
                .bind(id)
                .bind(company_id)
                .bind(user_id)
                .bind(now)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|r| share_row(&r)).transpose()
        })
    }

    fn shared_report_effect<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> ExecutiveReportFuture<'a, bool> {
        Box::pin(async move {
            let rows = sqlx::query(SQL_EXEC_REPORT_ACCESS_PG)
                .bind(company_id)
                .bind(user_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(!rows.is_empty())
        })
    }

    fn view_shares<'a>(&'a self, id: &'a str) -> ExecutiveReportFuture<'a, Vec<ShareRow>> {
        Box::pin(async move {
            let rows = sqlx::query(REPORT_VIEW_SHARES_SQL)
                .bind(id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(share_row).collect()
        })
    }

    fn view_revisions<'a>(&'a self, id: &'a str) -> ExecutiveReportFuture<'a, Vec<RevisionRow>> {
        Box::pin(async move {
            let rows = sqlx::query(REPORT_VIEW_REVISIONS_SQL)
                .bind(id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|r| {
                    Ok(RevisionRow {
                        version: int(r, "version")?,
                        created_at: int(r, "created_at")?,
                    })
                })
                .collect()
        })
    }

    fn library_rows<'a>(
        &'a self,
        user_id: &'a str,
        now: i64,
        company_id: &'a str,
        user_id2: &'a str,
        author: i64,
    ) -> ExecutiveReportFuture<'a, Vec<LibraryRow>> {
        Box::pin(async move {
            let rows = sqlx::query(REPORT_LIBRARY_SQL)
                .bind(user_id)
                .bind(now)
                .bind(company_id)
                .bind(user_id2)
                .bind(author)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|r| {
                    Ok(LibraryRow {
                        report: report_row(r)?,
                        shared_definition: opt_text(r, "shared_definition")?,
                    })
                })
                .collect()
        })
    }

    fn library_access_setup<'a>(
        &'a self,
        now: i64,
        now2: i64,
        now3: i64,
        company_id: &'a str,
    ) -> ExecutiveReportFuture<'a, Vec<AccessSetupRow>> {
        Box::pin(async move {
            let rows = sqlx::query(SQL_RD_EXEC_LIBRARY_ACCESS_PG)
                .bind(now)
                .bind(now2)
                .bind(now3)
                .bind(company_id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|r| {
                    Ok(AccessSetupRow {
                        id: text(r, "id")?,
                        name: text(r, "name")?,
                        level: int(r, "level")?,
                        ready: r.try_get::<bool, _>("ready").unwrap_or(false),
                    })
                })
                .collect()
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn recipients<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
        q: &'a str,
        now: i64,
        now2: i64,
        now3: i64,
        now4: i64,
    ) -> ExecutiveReportFuture<'a, Vec<RecipientRow>> {
        Box::pin(async move {
            let rows = sqlx::query(SQL_RD_EXEC_RECIPIENTS_PG)
                .bind(company_id)
                .bind(user_id)
                .bind(q)
                .bind(now)
                .bind(now2)
                .bind(now3)
                .bind(now4)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|r| {
                    Ok(RecipientRow {
                        id: text(r, "id")?,
                        name: text(r, "name")?,
                    })
                })
                .collect()
        })
    }

    fn preview_assignment_effect<'a>(
        &'a self,
        company_id: &'a str,
        recipient_id: &'a str,
        now: i64,
    ) -> ExecutiveReportFuture<'a, bool> {
        Box::pin(async move {
            let rows = sqlx::query(SQL_EXEC_PREVIEW_ASSIGNMENT_PG)
                .bind(company_id)
                .bind(recipient_id)
                .bind(now)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(!rows.is_empty())
        })
    }

    fn preview_assignment_rows<'a>(
        &'a self,
        company_id: &'a str,
        recipient_id: &'a str,
        now: i64,
        now2: i64,
        now3: i64,
        now4: i64,
    ) -> ExecutiveReportFuture<'a, Vec<PreviewAssignmentRow>> {
        Box::pin(async move {
            let rows = sqlx::query(SQL_EXEC_RECIPIENT_PREVIEW_ASSIGNMENTS_PG)
                .bind(company_id)
                .bind(recipient_id)
                .bind(now)
                .bind(now2)
                .bind(now3)
                .bind(now4)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(preview_row).collect()
        })
    }

    fn preview_current_rows<'a>(
        &'a self,
        company_id: &'a str,
        recipient_id: &'a str,
        now: i64,
    ) -> ExecutiveReportFuture<'a, Vec<String>> {
        Box::pin(async move {
            let rows = sqlx::query(SQL_EXEC_RECIPIENT_ACTIVE_CONTEXTS_PG)
                .bind(company_id)
                .bind(recipient_id)
                .bind(now)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(|r| text(r, "assignment_id")).collect()
        })
    }

    fn ownership_rows<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
        now: i64,
        now2: i64,
        now3: i64,
        now4: i64,
    ) -> ExecutiveReportFuture<'a, Vec<OwnershipCandidateRow>> {
        Box::pin(async move {
            let rows = sqlx::query(SQL_RD_EXEC_OWNERSHIP_CANDIDATES_PG)
                .bind(company_id)
                .bind(user_id)
                .bind(now)
                .bind(now2)
                .bind(now3)
                .bind(now4)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|r| {
                    Ok(OwnershipCandidateRow {
                        preview: preview_row(r)?,
                        user_id: text(r, "user_id")?,
                        legal_name: text(r, "legal_name")?,
                    })
                })
                .collect()
        })
    }

    fn ownership_active_contexts<'a>(
        &'a self,
        company_id: &'a str,
        now: i64,
        ids: Vec<String>,
    ) -> ExecutiveReportFuture<'a, Vec<String>> {
        Box::pin(async move {
            let ids_json = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".into());
            let rows = sqlx::query(SQL_EXEC_ACTIVE_CONTEXT_ASSIGNMENTS_JSON_PG)
                .bind(company_id)
                .bind(now)
                .bind(ids_json)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(|r| text(r, "assignment_id")).collect()
        })
    }

    fn ownership_shares<'a>(&'a self, id: &'a str) -> ExecutiveReportFuture<'a, Vec<ShareRefRow>> {
        Box::pin(async move {
            let rows = sqlx::query(REPORT_OWNERSHIP_SHARES_SQL)
                .bind(id)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|r| {
                    Ok(ShareRefRow {
                        id: text(r, "id")?,
                        version: int(r, "version")?,
                    })
                })
                .collect()
        })
    }

    fn generation_history<'a>(
        &'a self,
        report_id: &'a str,
        user_id: &'a str,
        assignment_id: &'a str,
        scope_key: &'a str,
    ) -> ExecutiveReportFuture<'a, Vec<GenerationJobRow>> {
        Box::pin(async move {
            let rows = sqlx::query(GENERATION_HISTORY_SQL)
                .bind(report_id)
                .bind(user_id)
                .bind(assignment_id)
                .bind(scope_key)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|r| {
                    Ok(GenerationJobRow {
                        id: text(r, "id")?,
                        question: text(r, "question")?,
                        state: text(r, "state")?,
                        proposal_json: opt_text(r, "proposal_json")?,
                        error: opt_text(r, "error")?,
                        created_at: int(r, "created_at")?,
                    })
                })
                .collect()
        })
    }
}

/// Composition backend over the Postgres repository and the
/// composition-owned ports.
pub type PgExecutiveReportBackend = ExecutiveReportService<PgExecutiveReportRepository>;

pub fn pg_executive_report_backend(
    pool: DatabasePool,
    ports: Arc<dyn crate::adapters::executive_report_http::ExecutiveReportPorts>,
) -> PgExecutiveReportBackend {
    ExecutiveReportService::new(PgExecutiveReportRepository::new(pool), ports)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn max_placeholder(sql: &str) -> usize {
        let mut max = 0;
        let bytes = sql.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'$' {
                let mut j = i + 1;
                let mut value = 0usize;
                while j < bytes.len() && bytes[j].is_ascii_digit() {
                    value = value * 10 + (bytes[j] - b'0') as usize;
                    j += 1;
                }
                if j > i + 1 {
                    max = max.max(value);
                    i = j;
                    continue;
                }
            }
            i += 1;
        }
        max
    }

    #[test]
    fn owner_statements_keep_registry_bind_counts() {
        assert_eq!(max_placeholder(SQL_RD_EXEC_LIBRARY_ACCESS_PG), 4);
        assert_eq!(max_placeholder(SQL_RD_EXEC_RECIPIENTS_PG), 7);
        assert_eq!(max_placeholder(SQL_EXEC_REPORT_ACCESS_PG), 2);
        assert_eq!(max_placeholder(SQL_EXEC_PREVIEW_ASSIGNMENT_PG), 3);
        assert_eq!(max_placeholder(SQL_RD_EXEC_OWNERSHIP_CANDIDATES_PG), 6);
        assert_eq!(
            max_placeholder(SQL_EXEC_RECIPIENT_PREVIEW_ASSIGNMENTS_PG),
            6
        );
        assert_eq!(max_placeholder(SQL_EXEC_RECIPIENT_ACTIVE_CONTEXTS_PG), 3);
        assert_eq!(
            max_placeholder(SQL_EXEC_ACTIVE_CONTEXT_ASSIGNMENTS_JSON_PG),
            3
        );
        assert_eq!(max_placeholder(REPORT_LIBRARY_SQL), 5);
        assert_eq!(max_placeholder(GENERATION_HISTORY_SQL), 4);
    }
}
