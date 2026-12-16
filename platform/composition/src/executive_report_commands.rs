//! Native `executive.report.*` command effects over the Workflow ledger.
//!
//! Ports the five retained TypeScript commits in
//! `platform/runtime/server/src/application/executive/reports.ts`
//! (`create`/`save`/`share`/`transfer`/`revoke`; `restore` delegates to
//! `save`) following the `executive_generation` QueueEffects precedent:
//! `lock_sources` takes the report row lock, `prepare` re-runs every
//! application gate read-only on the ledger connection, `apply` executes
//! the byte-identical `native_command_sql` statement texts inside the
//! ledger transaction, and `retain` re-reads the mutated rows.
//! Fingerprint inputs are typed DTOs serialized in the zod schema field
//! order so `CommandJson` hashes match TypeScript-minted receipts.

use crate::executive_generation_worker::ExecutiveContextView;
use erpx_collaboration_server::public::executive_report_http::{
    Definition, Filters, ReportRow, ShareRow, Widget, metric_key, missing, parse_definition,
    parse_filters_value, previous_period,
};
use erpx_identity_access_server::public::{
    command_metadata::project_command_iam,
    effective_authority::AuthorizedWorkContext,
    queued_iam_authority::{CapturedIamAuthority, QueuedIamAuthority, require_queued_iam_authority},
    selected_command_authority::require_selected_actor_current,
    work_context::WorkScopeKind,
};
use erpx_platform_runtime_server::public::{
    executive_connections::active_executive_engagement, native_command::statement,
    postgres::PgTransactionError,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use erpx_pms_server::public::feature_availability::PgFeatureAvailability;
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandField, CommandJson, PgCommandAuthority,
    PgOwnerCommandEffects, WorkAuthority, WorkflowOutput, WorkflowRequest,
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::{PgConnection, Row};
use std::collections::HashSet;
use time::OffsetDateTime;

type Error = PgTransactionError<BusinessError>;

pub const CREATE_OPERATION: &str = "executive.report.create";
pub const SAVE_OPERATION: &str = "executive.report.save";
pub const SHARE_OPERATION: &str = "executive.report.share";
pub const TRANSFER_OPERATION: &str = "executive.report.transfer";
pub const REVOKE_OPERATION: &str = "executive.report.revoke";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_REPORT_UNAVAILABLE",
        "The executive report could not be read.",
    )
}

fn store_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_REPORT_STORE_UNAVAILABLE",
        "The executive report could not be read.",
    )
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn author_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXECUTIVE_AUTHOR_REQUIRED",
        "Executive authoring requires an active Level 1 or Level 2 engagement and a reviewed Executive access grant. Holding owners are also eligible.",
    )
}

fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXECUTIVE_ACCESS_CHANGED",
        "Your access changed. Reload and select an active work role.",
    )
}

fn stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "CONFLICT",
        "The record changed, a reference is unavailable, or this value already exists. Refresh and review again.",
    )
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn unprocessable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

fn metric_unavailable_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_METRIC_SOURCE_UNAVAILABLE",
        "The metric source could not be read.",
    )
}

// ---------------------------------------------------------------------------
// Statement texts. Write texts resolve through the runtime registry
// (`native_command::statement`) so applied SQL stays byte-identical to the
// retained TypeScript adapter. Read/guard texts are `$n` copies of the
// closed TS shapes (`read-tail-sources.json`, people/identity registries),
// following the collaboration PG backend precedent.
// ---------------------------------------------------------------------------

const REPORT_LOCK_SQL: &str = "SELECT id FROM executive_reports WHERE id=$1 FOR UPDATE";
const REPORT_ACCESS_SQL: &str = "SELECT id,company_id,owner_id,definition_json,filters_json,version,updated_at FROM executive_reports WHERE id=$1 AND company_id=$2";
const SHARE_ACCESS_SQL: &str = "SELECT id,report_id,company_id,recipient_id,recipient_name,role,mode,widget_ids_json,definition_json,filters_json,publisher_json,expires_at,revoked_at,version FROM executive_report_shares WHERE report_id=$1 AND company_id=$2 AND recipient_id=$3 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>$4)";
const REPORT_VERSION_GUARD_SQL: &str = "SELECT EXISTS(SELECT 1 FROM executive_reports WHERE id=$1 AND version=$2)";
const REPORT_OWNER_VERSION_GUARD_SQL: &str = "SELECT EXISTS(SELECT 1 FROM executive_reports WHERE id=$1 AND owner_id=$2 AND version=$3)";
const SHARE_VERSION_GUARD_SQL: &str = "SELECT EXISTS(SELECT 1 FROM executive_report_shares WHERE id=$1 AND version=$2 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at>$3))";
const SHARE_SET_GUARD_SQL: &str = "SELECT COALESCE((SELECT jsonb_agg(jsonb_build_object('id',id,'version',version) ORDER BY id) FROM executive_report_shares WHERE report_id=$1 AND revoked_at IS NULL),'[]'::jsonb)=$2::jsonb";
const RESTORE_REVISION_SQL: &str = "SELECT definition_json,filters_json FROM executive_report_revisions WHERE report_id=$1 AND version=$2";
const OWNERSHIP_SHARES_SQL: &str = "SELECT id,version FROM executive_report_shares WHERE report_id=$1 AND revoked_at IS NULL ORDER BY id";

/// `people_payroll_rd_exec_report_access` (binds: company, user).
const SQL_REPORT_ACCESS_EFFECT: &str = r#"SELECT 1 FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.user_id=$2 AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) LIMIT 1"#;

/// `people_payroll_rd_exec_active_share` (binds: company, recipient, now x4).
const SQL_ACTIVE_SHARE_RECIPIENT: &str = "SELECT p.legal_name FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.user_id=$2 AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) AND EXISTS(SELECT 1 FROM assignments r WHERE r.company_id=p.company_id AND r.user_id=p.user_id AND r.revoked_at IS NULL AND r.valid_from<=$3 AND r.valid_until>$4 AND iam_assignment_active(r.id,$5) AND iam_principal_active(r.user_id,r.company_id,$6)) LIMIT 1";

/// `people_payroll_rd_exec_active_person` (binds: company, recipient).
const SQL_ACTIVE_PERSON: &str = "SELECT legal_name FROM hr_people WHERE company_id=$1 AND user_id=$2 AND status='active' AND merged_into_id IS NULL";

/// `people_payroll_rd_exec_preview_assignment` (binds: company, recipient, now).
const SQL_PREVIEW_EFFECT: &str = r#"SELECT 1 FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.user_id=$2 AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) AND iam_principal_active(p.user_id,p.company_id,$3) LIMIT 1"#;

/// `pc_exec_recipient_preview_assignments` (binds: company, recipient, now x4).
const SQL_PREVIEW_ASSIGNMENTS: &str = r#"SELECT a.id,a.role,a.modules_json,a.company_id,a.branch_id,a.version,a.valid_until,a.scope_kind,a.scope_node_id,
      n.display_name scope_name,n.slug scope_slug,b.id scope_branch_id,b.display_name scope_branch_name,b.slug scope_branch_slug
    FROM assignments a JOIN organization_nodes c ON c.id=a.company_id AND c.kind='company' AND c.status='active'
    LEFT JOIN organization_nodes n ON n.id=a.scope_node_id AND n.company_id=a.company_id
    LEFT JOIN organization_nodes b ON b.id=CASE WHEN a.scope_kind='branch' THEN a.scope_node_id WHEN a.scope_kind='department' THEN COALESCE(a.branch_id,n.branch_id) ELSE NULL END AND b.kind='branch' AND b.company_id=a.company_id AND b.status='active'
    WHERE a.company_id=$1 AND a.user_id=$2 AND a.revoked_at IS NULL AND a.valid_from<=$3 AND a.valid_until>$4 AND iam_assignment_active(a.id,$5)
      AND iam_principal_active(a.user_id,a.company_id,$6) AND (a.scope_kind='holding' OR (n.status='active' AND ((a.scope_kind='branch' AND n.kind='branch') OR (a.scope_kind='department' AND n.kind='department' AND (n.branch_id IS NULL OR n.branch_id=b.id)))))
    ORDER BY a.scope_kind,a.role,a.id"#;

/// `pc_exec_recipient_active_contexts` (binds: company, recipient, now).
const SQL_PREVIEW_CURRENT: &str = "SELECT assignment_id FROM active_work_contexts WHERE company_id=$1 AND user_id=$2 AND expires_at>$3 AND assignment_id IS NOT NULL ORDER BY updated_at DESC";

/// `pc_exec_recipient_context` (binds: company, recipient, assignment, now).
const SQL_RECIPIENT_CONTEXT: &str = "SELECT session_id,revision,assignment_version FROM active_work_contexts WHERE company_id=$1 AND user_id=$2 AND assignment_id=$3 AND expires_at>$4 ORDER BY updated_at DESC LIMIT 1";

/// `people_payroll_rd_exec_ownership_candidates` (binds: company, user, now x4).
const SQL_OWNERSHIP_CANDIDATES: &str = r#"SELECT a.id,a.role,a.modules_json,a.company_id,a.branch_id,a.version,a.valid_until,a.scope_kind,a.scope_node_id,
      p.user_id,n.display_name scope_name,n.slug scope_slug,b.id scope_branch_id,b.display_name scope_branch_name,b.slug scope_branch_slug,p.legal_name
    FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id
    JOIN staff_levels l ON l.id=e.level_id AND l.company_id=e.company_id AND l.active=1 AND l.level_number IN (1,2)
    JOIN assignments a ON a.company_id=p.company_id AND a.user_id=p.user_id
    JOIN organization_nodes c ON c.id=a.company_id AND c.kind='company' AND c.status='active'
    LEFT JOIN organization_nodes n ON n.id=a.scope_node_id AND n.company_id=a.company_id
    LEFT JOIN organization_nodes b ON b.id=CASE WHEN a.scope_kind='branch' THEN a.scope_node_id WHEN a.scope_kind='department' THEN COALESCE(a.branch_id,n.branch_id) ELSE NULL END AND b.kind='branch' AND b.company_id=a.company_id AND b.status='active'
    WHERE p.company_id=$1 AND p.user_id IS NOT NULL AND p.user_id<>$2 AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active'
      AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
      AND a.revoked_at IS NULL AND a.valid_from<=$3 AND a.valid_until>$4 AND iam_assignment_active(a.id,$5) AND iam_principal_active(a.user_id,a.company_id,$6)
      AND EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions rv ON rv.company_id=r.company_id AND rv.role_id=r.id AND rv.revision=r.published_revision
        WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active'
          AND rv.permissions_json @> '["executive.access","executive.report.create","executive.report.edit","executive.report.share"]'::jsonb)
      AND (a.scope_kind='holding' OR (n.status='active' AND ((a.scope_kind='branch' AND n.kind='branch') OR (a.scope_kind='department' AND n.kind='department' AND (n.branch_id IS NULL OR n.branch_id=b.id)))))
    ORDER BY p.legal_name,a.scope_kind,a.role,a.id LIMIT 500"#;

/// `pc_exec_active_context_assignments_json` (binds: company, now, ids json).
const SQL_OWNERSHIP_ACTIVE_CONTEXTS: &str = "SELECT assignment_id FROM active_work_contexts WHERE company_id=$1 AND expires_at>$2 AND assignment_id IN (SELECT jsonb_array_elements_text($3::jsonb))";

/// `pc_iam_roles_json` (binds: company, ids json).
const SQL_IAM_ROLES_JSON: &str = "SELECT r.id,r.name,r.company_id,r.published_revision,r.built_in,r.status,v.permissions_json,v.grantable_json,v.scopes_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',$1) AND r.id IN (SELECT jsonb_array_elements_text($2::jsonb)) AND r.status='active'";

/// `pc_beta_access_policy` (binds: company).
const SQL_BETA_POLICY: &str = "SELECT 1 FROM beta_policy WHERE company_id=$1";

/// `pc_exec_report_target_guard` with `?` renumbered in order (binds:
/// assignment, company, user, role, version, scope kind, scope node,
/// now x4, identity version, role revision, scope kind).
const SQL_TARGET_GUARD: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments g JOIN organization_nodes c ON c.id=g.company_id AND c.kind='company' AND c.status='active'
    JOIN hr_people p ON p.company_id=g.company_id AND p.user_id=g.user_id
    JOIN hr_engagements e ON e.company_id=p.company_id AND e.person_id=p.id JOIN staff_levels l ON l.company_id=e.company_id AND l.id=e.level_id
    WHERE g.id=$1 AND g.company_id=$2 AND g.user_id=$3 AND g.role=$4 AND g.version=$5 AND g.scope_kind=$6 AND g.scope_node_id IS NOT DISTINCT FROM $7
      AND g.revoked_at IS NULL AND g.valid_from<=$8 AND g.valid_until>$9 AND iam_assignment_active(g.id,$10) AND iam_principal_active(g.user_id,g.company_id,$11)
      AND (g.scope_kind='holding' OR EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=g.scope_node_id AND n.company_id=g.company_id AND n.status='active'
        AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM organization_nodes b WHERE b.id=n.branch_id AND b.company_id=g.company_id AND b.status='active'))))
      AND l.active=1 AND l.level_number IN (1,2) AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')
      AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
      AND COALESCE((SELECT m.version FROM iam_members m WHERE m.company_id=g.company_id AND m.user_id=g.user_id),0)=$12
      AND EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions rv ON rv.company_id=r.company_id AND rv.role_id=r.id AND rv.revision=r.published_revision
        WHERE r.id=g.role AND r.company_id IN ('*',g.company_id) AND r.status='active' AND r.published_revision=$13 AND rv.scopes_json @> jsonb_build_array($14::text)
          AND rv.permissions_json @> '["executive.access","executive.report.create","executive.report.edit","executive.report.share"]'::jsonb))"#;

/// `pc_executive_current_authority` with `?` renumbered in order.
const SQL_CURRENT_AUTHORITY: &str = r#"SELECT 1 FROM assignments grant_row
    JOIN organization_nodes c ON c.id=grant_row.company_id AND c.status='active'
    WHERE grant_row.id=$1 AND grant_row.company_id=$2 AND grant_row.user_id=$3 AND grant_row.role=$4
    AND (grant_row.scope_kind='holding' OR (grant_row.scope_kind='branch' AND grant_row.scope_node_id=$5) OR (grant_row.scope_kind='department' AND grant_row.scope_node_id=$6))
    AND (grant_row.scope_kind='holding' OR EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=grant_row.scope_node_id AND n.company_id=grant_row.company_id AND n.status='active' AND (n.branch_id IS NULL OR EXISTS(SELECT 1 FROM organization_nodes b WHERE b.id=n.branch_id AND b.company_id=grant_row.company_id AND b.status='active'))))
    AND grant_row.revoked_at IS NULL AND grant_row.valid_from<=$7 AND grant_row.valid_until>$8
    AND ($9::integer IS NULL OR grant_row.version=$10)
    AND iam_assignment_active(grant_row.id,$11) AND iam_principal_active(grant_row.user_id,grant_row.company_id,$12)
    AND EXISTS(SELECT 1 FROM iam_roles r WHERE r.id=grant_row.role AND r.company_id IN ('*',grant_row.company_id) AND r.status='active' AND ($13::integer IS NULL OR r.published_revision=$14))
    AND ($15::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=grant_row.company_id AND user_id=grant_row.user_id),0)=$16)
    AND ($17::bigint IS NULL OR $18::bigint>$19)
    AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=$20 AND company_id=grant_row.company_id AND user_id=grant_row.user_id)
    AND ($21::text IS NULL OR EXISTS(SELECT 1 FROM active_work_contexts w WHERE w.session_id=$21 AND w.company_id=grant_row.company_id AND w.user_id=grant_row.user_id AND w.assignment_id=grant_row.id AND w.revision=$22 AND w.assignment_version=grant_row.version AND w.expires_at>$23))"#;

// ---------------------------------------------------------------------------
// Row mapping helpers (mirroring the collaboration PG backend).
// ---------------------------------------------------------------------------

fn text(row: &sqlx::postgres::PgRow, name: &str) -> Result<String, Error> {
    Ok(row.try_get::<String, _>(name)?)
}

fn opt_text(row: &sqlx::postgres::PgRow, name: &str) -> Result<Option<String>, Error> {
    Ok(row.try_get::<Option<String>, _>(name)?)
}

fn int(row: &sqlx::postgres::PgRow, name: &str) -> Result<i64, Error> {
    if let Ok(value) = row.try_get::<i64, _>(name) {
        return Ok(value);
    }
    if let Ok(value) = row.try_get::<i32, _>(name) {
        return Ok(i64::from(value));
    }
    Ok(i64::from(row.try_get::<i16, _>(name)?))
}

fn opt_int(row: &sqlx::postgres::PgRow, name: &str) -> Result<Option<i64>, Error> {
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return Ok(Some(value));
    }
    if let Ok(Some(value)) = row.try_get::<Option<i32>, _>(name) {
        return Ok(Some(i64::from(value)));
    }
    match row.try_get::<Option<i64>, _>(name) {
        Ok(value) => Ok(value),
        Err(_) => Err(unavailable().into()),
    }
}

fn report_row(row: &sqlx::postgres::PgRow) -> Result<ReportRow, Error> {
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

fn share_row(row: &sqlx::postgres::PgRow) -> Result<ShareRow, Error> {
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

#[derive(Clone, Debug)]
pub struct PreviewAssignmentRow {
    pub id: String,
    pub role: String,
    pub modules_json: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub version: i64,
    pub valid_until: i64,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub scope_name: Option<String>,
    pub scope_slug: Option<String>,
    pub scope_branch_id: Option<String>,
    pub scope_branch_name: Option<String>,
    pub scope_branch_slug: Option<String>,
}

fn preview_row(row: &sqlx::postgres::PgRow) -> Result<PreviewAssignmentRow, Error> {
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

fn scope_label(row: &PreviewAssignmentRow) -> String {
    match row.scope_kind.as_str() {
        "holding" => "Company-wide".to_owned(),
        "branch" => row.scope_name.clone().unwrap_or_else(|| "Branch scope".to_owned()),
        _ => {
            let joined = [row.scope_branch_name.as_deref(), row.scope_name.as_deref()]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            if joined.is_empty() {
                "Department scope".to_owned()
            } else {
                joined
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Command inputs. DTO field order is the zod schema order; fingerprint
// DTOs serialize through `CommandJson::from_serializable` without a
// `serde_json::Value` map in between (workspace serde_json sorts map
// keys), preserving the TypeScript receipt identity byte for byte.
// ---------------------------------------------------------------------------

fn body_object(raw: &Value) -> Result<&Map<String, Value>, BusinessError> {
    raw.as_object()
        .filter(|map| map.keys().all(|key| !key.is_empty()))
        .ok_or_else(|| validation("Expected object"))
}

fn strict_keys(map: &Map<String, Value>, allowed: &[&str]) -> Result<(), BusinessError> {
    if map.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(validation("Unexpected key"));
    }
    Ok(())
}

fn req_positive_int(map: &Map<String, Value>, key: &str) -> Result<i64, BusinessError> {
    let value = map
        .get(key)
        .and_then(Value::as_i64)
        .filter(|number| *number > 0)
        .ok_or_else(|| validation("Number must be greater than 0"))?;
    Ok(value)
}

fn req_string(
    map: &Map<String, Value>,
    key: &str,
    min_chars: usize,
    max_chars: usize,
) -> Result<String, BusinessError> {
    let text = map
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| {
            let count = value.chars().count();
            count >= min_chars && count <= max_chars
        })
        .ok_or_else(|| validation("Expected string"))?;
    Ok(text.to_owned())
}

fn widget_ids(map: &Map<String, Value>) -> Result<Vec<String>, BusinessError> {
    let items = map
        .get("widgetIds")
        .and_then(Value::as_array)
        .ok_or_else(|| validation("Expected array"))?;
    if items.is_empty() || items.len() > 30 {
        return Err(validation("Array must contain at least 1 element(s)"));
    }
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let id = item
            .as_str()
            .filter(|value| !value.is_empty() && value.chars().count() <= 80)
            .ok_or_else(|| validation("Expected string"))?;
        ids.push(id.to_owned());
    }
    Ok(ids)
}

/// TS route `z.object({title: z.string().max(120).optional()})` plus the
/// adapter default (`title = "Untitled report"`).
#[derive(Clone, Debug, PartialEq)]
pub struct CreateCommandInput {
    pub title: String,
}

pub fn parse_create_input(raw: &Value) -> Result<CreateCommandInput, BusinessError> {
    let map = body_object(raw)?;
    let title = match map.get("title") {
        None => "Untitled report".to_owned(),
        Some(Value::String(text)) if text.chars().count() <= 120 => text.clone(),
        _ => return Err(validation("Expected string")),
    };
    Ok(CreateCommandInput { title })
}

#[derive(Clone, Debug, Serialize)]
pub struct CreateFingerprint<'a> {
    pub title: &'a str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SaveCommandInput {
    pub expected_version: i64,
    pub definition: Definition,
    pub filters: Filters,
}

#[derive(Clone, Debug, Serialize)]
pub struct SaveFingerprint<'a> {
    #[serde(rename = "expectedVersion")]
    pub expected_version: i64,
    pub definition: &'a Definition,
    pub filters: &'a Filters,
}

pub fn parse_save_input(raw: &Value) -> Result<SaveCommandInput, BusinessError> {
    let map = body_object(raw)?;
    strict_keys(map, &["expectedVersion", "definition", "filters"])?;
    let expected_version = req_positive_int(map, "expectedVersion")?;
    let definition = parse_definition(
        map.get("definition")
            .ok_or_else(|| validation("Expected object"))?,
    )?;
    let filters = parse_filters_value(
        map.get("filters")
            .ok_or_else(|| validation("Expected object"))?,
    )?;
    Ok(SaveCommandInput {
        expected_version,
        definition,
        filters,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShareCommandInput {
    pub recipient_id: String,
    pub mode: String,
    pub role: String,
    pub widget_ids: Vec<String>,
    pub expires_at: Option<i64>,
    pub filters: Filters,
}

#[derive(Clone, Debug, Serialize)]
pub struct ShareFingerprint<'a> {
    #[serde(rename = "recipientId")]
    pub recipient_id: &'a str,
    pub mode: &'a str,
    pub role: &'a str,
    #[serde(rename = "widgetIds")]
    pub widget_ids: &'a [String],
    #[serde(rename = "expiresAt")]
    pub expires_at: Option<i64>,
    pub filters: &'a Filters,
}

pub fn parse_share_input(raw: &Value) -> Result<ShareCommandInput, BusinessError> {
    let map = body_object(raw)?;
    strict_keys(
        map,
        &["recipientId", "mode", "role", "widgetIds", "expiresAt", "filters"],
    )?;
    let recipient_id = req_string(map, "recipientId", 1, 180)?;
    let mode = enum_field(map, "mode", &["recipient", "distribution"])?;
    let role = match map.get("role") {
        None => "viewer".to_owned(),
        Some(_) => enum_field(map, "role", &["viewer", "editor"])?,
    };
    let ids = widget_ids(map)?;
    let expires_at = match map.get("expiresAt") {
        None => return Err(validation("Expected number")),
        Some(Value::Null) => None,
        Some(Value::Number(_)) => Some(req_positive_int(map, "expiresAt")?),
        Some(_) => return Err(validation("Expected number")),
    };
    let filters = parse_filters_value(
        map.get("filters")
            .ok_or_else(|| validation("Expected object"))?,
    )?;
    Ok(ShareCommandInput {
        recipient_id,
        mode,
        role,
        widget_ids: ids,
        expires_at,
        filters,
    })
}

fn enum_field(map: &Map<String, Value>, key: &str, allowed: &[&str]) -> Result<String, BusinessError> {
    match map.get(key).and_then(Value::as_str) {
        Some(text) if allowed.contains(&text) => Ok(text.to_owned()),
        _ => Err(validation("Invalid enum value")),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SharePreviewInput {
    pub recipient_id: String,
    pub mode: String,
    pub widget_ids: Vec<String>,
    pub filters: Filters,
    pub assignment_id: Option<String>,
}

pub fn parse_share_preview_input(raw: &Value) -> Result<SharePreviewInput, BusinessError> {
    let map = body_object(raw)?;
    strict_keys(
        map,
        &["recipientId", "mode", "widgetIds", "filters", "assignmentId"],
    )?;
    let recipient_id = req_string(map, "recipientId", 1, 180)?;
    let mode = enum_field(map, "mode", &["recipient", "distribution"])?;
    let ids = widget_ids(map)?;
    let filters = parse_filters_value(
        map.get("filters")
            .ok_or_else(|| validation("Expected object"))?,
    )?;
    let assignment_id = match map.get("assignmentId") {
        None => return Err(validation("Expected string")),
        Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() && text.chars().count() <= 180 => {
            Some(text.clone())
        }
        Some(_) => return Err(validation("Expected string")),
    };
    Ok(SharePreviewInput {
        recipient_id,
        mode,
        widget_ids: ids,
        filters,
        assignment_id,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ShareRefInput {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TransferCommandInput {
    pub owner_id: String,
    pub assignment_id: String,
    pub expected_version: i64,
    pub expected_shares: Vec<ShareRefInput>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TransferFingerprint<'a> {
    #[serde(rename = "ownerId")]
    pub owner_id: &'a str,
    #[serde(rename = "assignmentId")]
    pub assignment_id: &'a str,
    #[serde(rename = "expectedVersion")]
    pub expected_version: i64,
    #[serde(rename = "expectedShares")]
    pub expected_shares: &'a [ShareRefInput],
}

pub fn parse_transfer_input(raw: &Value) -> Result<TransferCommandInput, BusinessError> {
    let map = body_object(raw)?;
    strict_keys(
        map,
        &["ownerId", "assignmentId", "expectedVersion", "expectedShares"],
    )?;
    let owner_id = req_string(map, "ownerId", 1, 180)?;
    let assignment_id = req_string(map, "assignmentId", 1, 180)?;
    let expected_version = req_positive_int(map, "expectedVersion")?;
    let rows = map
        .get("expectedShares")
        .and_then(Value::as_array)
        .ok_or_else(|| validation("Expected array"))?;
    if rows.len() > 500 {
        return Err(validation("Array must contain at most 500 element(s)"));
    }
    let mut shares = Vec::with_capacity(rows.len());
    let mut seen = HashSet::new();
    for row in rows {
        let entry = row.as_object().ok_or_else(|| validation("Expected object"))?;
        strict_keys(entry, &["id", "version"])?;
        let id = req_string(entry, "id", 1, 300)?;
        if !seen.insert(id.clone()) {
            return Err(validation("Share IDs must be unique."));
        }
        shares.push(ShareRefInput {
            id,
            version: req_positive_int(entry, "version")?,
        });
    }
    Ok(TransferCommandInput {
        owner_id,
        assignment_id,
        expected_version,
        expected_shares: shares,
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct RevokeFingerprint<'a> {
    #[serde(rename = "shareId")]
    pub share_id: &'a str,
}

pub fn parse_revoke_input(raw: &Value) -> Result<String, BusinessError> {
    let map = body_object(raw)?;
    map.get("shareId")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| validation("Expected string"))
}

#[derive(Clone, Debug, PartialEq)]
pub struct RestoreCommandInput {
    pub version: i64,
    pub expected_version: i64,
}

pub fn parse_restore_input(raw: &Value) -> Result<RestoreCommandInput, BusinessError> {
    let map = body_object(raw)?;
    Ok(RestoreCommandInput {
        version: req_positive_int(map, "version")?,
        expected_version: req_positive_int(map, "expectedVersion")?,
    })
}

/// TS `defaultFilters(new Date(now))`: the UTC year window in THB.
pub fn default_filters(now_ms: i64) -> Result<Filters, BusinessError> {
    let year = OffsetDateTime::from_unix_timestamp(now_ms.div_euclid(1000))
        .map(|time| time.year())
        .unwrap_or(2026);
    parse_filters_value(&json!({
        "from": format!("{year:04}-01-01"),
        "to": format!("{year:04}-12-31"),
        "currency": "THB",
    }))
}

/// TS `emptyDefinition(title)` = `definitionSchema.parse({title, widgets: []})`.
pub fn empty_definition(title: &str) -> Result<Definition, BusinessError> {
    parse_definition(&json!({"title": title, "widgets": []}))
}

fn to_text<T: Serialize>(value: &T) -> Result<String, Error> {
    serde_json::to_string(value).map_err(|_| unavailable().into())
}

// ---------------------------------------------------------------------------
// Actor and author gates (TS `application/executive/access`).
// ---------------------------------------------------------------------------

fn actor(current: &AuthorizedWorkContext) -> Result<CommandActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let field = |id: Option<&erpx_platform_shared_server::public::RecordId>| match id {
        Some(id) => CommandField::Value(id.as_str().to_owned()),
        None => CommandField::Null,
    };
    Ok(CommandActor {
        user_id: current.user_id().clone(),
        assignment_id: assignment.id.clone(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.clone(),
        branch_id: field(workspace.branch_id.as_ref()),
        department_id: field(workspace.department_id.as_ref()),
        authority: CommandField::Value(WorkAuthority {
            session_id: current.session_id().as_str().into(),
            revision: selected.revision(),
            assignment_version: assignment.version,
        }),
        iam: CommandField::Value(CommandJson::from_serializable(&project_command_iam(current)?)?),
        assignment_scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .into(),
        assignment_scope_node_id: assignment
            .scope_node_id
            .as_ref()
            .map(|id| id.as_str().into()),
    })
}

pub fn company_id(current: &AuthorizedWorkContext) -> &str {
    current.selection().workspace().company_id.as_str()
}

/// Metric-view facts for the sealed actor (mirrors the worker view).
pub fn view_from(current: &AuthorizedWorkContext) -> ExecutiveContextView {
    let workspace = current.selection().workspace();
    let assignment = current.selection().assignment();
    ExecutiveContextView {
        holding_id: current.holding_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace.branch_id.as_ref().map(|v| v.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|v| v.as_str().to_owned()),
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        role_revision: current.selection().role_revision(),
        identity_version: current.command_iam_metadata().identity_version,
        beta: current.beta(),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
    }
}

async fn eligible_current(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
) -> Result<bool, Error> {
    if current.selection().assignment().role == "holding_owner"
        && current.has_permission("company.owner")
    {
        return Ok(true);
    }
    Ok(active_executive_engagement(
        connection,
        company_id(current),
        current.user_id().as_str(),
    )
    .await?)
}

pub async fn can_author_current(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
) -> Result<bool, Error> {
    Ok(current.has_permission("executive.access")
        && current.has_permission("executive.report.create")
        && eligible_current(connection, current).await?)
}

/// TS `requireAuthor`: current authority, author eligibility, named permission.
pub async fn require_author_current(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    permission: &str,
    now: i64,
) -> Result<(), Error> {
    require_selected_actor_current(connection, current, now).await?;
    if !can_author_current(connection, current).await?
        || !current.has_permission(permission)
    {
        return Err(author_required().into());
    }
    Ok(())
}

async fn eligible_for(
    connection: &mut PgConnection,
    company: &str,
    user: &str,
    role: &str,
    permissions: &[String],
) -> Result<bool, Error> {
    if role == "holding_owner" && permissions.iter().any(|p| p == "company.owner") {
        return Ok(true);
    }
    Ok(active_executive_engagement(connection, company, user).await?)
}

fn json_string_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        Some(Value::String(encoded)) => {
            serde_json::from_str::<Vec<String>>(encoded).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

#[derive(Clone, Debug)]
pub struct IamRoleData {
    pub name: String,
    pub scopes: Vec<String>,
    pub permissions: Vec<String>,
}

/// TS `iamRoles(companyId, ids)` over `pc_iam_roles_json`.
pub async fn iam_roles_on_conn(
    connection: &mut PgConnection,
    company: &str,
    role_ids: &[String],
) -> Result<std::collections::BTreeMap<String, IamRoleData>, Error> {
    let mut unique: Vec<String> = Vec::new();
    for id in role_ids {
        if !unique.iter().any(|existing| existing == id) {
            unique.push(id.clone());
        }
    }
    let mut roles = std::collections::BTreeMap::new();
    if unique.is_empty() {
        return Ok(roles);
    }
    let ids_json = serde_json::to_string(&unique).map_err(|_| unavailable())?;
    let rows = sqlx::query(SQL_IAM_ROLES_JSON)
        .bind(company)
        .bind(ids_json)
        .fetch_all(&mut *connection)
        .await?;
    for row in &rows {
        let id = text(row, "id")?;
        let scopes: Option<Value> = row.try_get("scopes_json").ok();
        let permissions: Option<Value> = row.try_get("permissions_json").ok();
        roles.entry(id).or_insert(IamRoleData {
            name: text(row, "name")?,
            scopes: json_string_list(scopes.as_ref()),
            permissions: json_string_list(permissions.as_ref()),
        });
    }
    Ok(roles)
}

#[derive(Clone, Debug)]
pub struct PreviewCandidate {
    pub row: PreviewAssignmentRow,
    pub role_name: String,
    pub label: String,
    pub scope: String,
    pub current: bool,
}

/// TS `recipientPreviewAssignments` (people effect + rows + IAM roles).
pub async fn recipient_preview_assignments(
    connection: &mut PgConnection,
    company: &str,
    recipient_id: &str,
    now: i64,
) -> Result<Vec<PreviewCandidate>, Error> {
    let effect_rows = sqlx::query(SQL_PREVIEW_EFFECT)
        .bind(company)
        .bind(recipient_id)
        .bind(now)
        .fetch_all(&mut *connection)
        .await?;
    if effect_rows.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(SQL_PREVIEW_ASSIGNMENTS)
        .bind(company)
        .bind(recipient_id)
        .bind(now)
        .bind(now)
        .bind(now)
        .bind(now)
        .fetch_all(&mut *connection)
        .await?;
    let mut assignments = Vec::with_capacity(rows.len());
    for row in &rows {
        assignments.push(preview_row(row)?);
    }
    let role_ids: Vec<String> = assignments.iter().map(|row| row.role.clone()).collect();
    let roles = iam_roles_on_conn(connection, company, &role_ids).await?;
    let current_rows = sqlx::query(SQL_PREVIEW_CURRENT)
        .bind(company)
        .bind(recipient_id)
        .bind(now)
        .fetch_all(&mut *connection)
        .await?;
    let mut current_ids = HashSet::new();
    for row in &current_rows {
        current_ids.insert(text(row, "assignment_id")?);
    }
    let mut candidates = Vec::new();
    for row in assignments {
        let Some(role) = roles.get(&row.role) else {
            continue;
        };
        if !role.scopes.iter().any(|scope| scope == &row.scope_kind) {
            continue;
        }
        let scope = scope_label(&row);
        candidates.push(PreviewCandidate {
            label: format!("{} · {}", role.name, scope),
            scope,
            current: current_ids.contains(&row.id),
            role_name: role.name.clone(),
            row,
        });
    }
    Ok(candidates)
}

/// Connection-bound recipient work context (TS `recipientPreviewContext`
/// minus browser fields the write gates never read).
#[derive(Clone, Debug)]
pub struct PreviewTarget {
    pub row: PreviewAssignmentRow,
    pub legal_name: String,
    pub scope: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub iam_permissions: Vec<String>,
    pub iam_role_revision: i64,
    pub iam_identity_version: i64,
    pub iam_emergency_until: Option<i64>,
    pub beta: bool,
    pub active_session_id: Option<String>,
    pub active_revision: Option<i64>,
    pub active_assignment_version: Option<i64>,
}

pub async fn build_preview_context(
    connection: &mut PgConnection,
    company: &str,
    recipient_id: &str,
    assignment_id: &str,
    now: i64,
) -> Result<PreviewTarget, Error> {
    let candidates = recipient_preview_assignments(connection, company, recipient_id, now).await?;
    let candidate = candidates
        .iter()
        .find(|item| item.row.id == assignment_id)
        .ok_or_else(|| {
            Error::Business(unprocessable(
                "PREVIEW_CONTEXT_UNAVAILABLE",
                "Choose one of the recipient's currently active work roles.",
            ))
        })?;
    let row = candidate.row.clone();
    let active = sqlx::query(SQL_RECIPIENT_CONTEXT)
        .bind(company)
        .bind(recipient_id)
        .bind(assignment_id)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?;
    let (active_session_id, active_revision, active_assignment_version) = match &active {
        Some(found) => (
            Some(text(found, "session_id")?),
            Some(int(found, "revision")?),
            Some(int(found, "assignment_version")?),
        ),
        None => (None, None, None),
    };
    let iam = require_queued_iam_authority(
        connection,
        &QueuedIamAuthority {
            company_id: company,
            user_id: recipient_id,
            role: &row.role,
            session_id: active_session_id.as_deref(),
            captured: CapturedIamAuthority::default(),
            permission: None,
            scope: None,
        },
        now,
    )
    .await?;
    let beta_rows = sqlx::query(SQL_BETA_POLICY)
        .bind(company)
        .fetch_all(&mut *connection)
        .await?;
    let legal_name = sqlx::query(SQL_ACTIVE_PERSON)
        .bind(company)
        .bind(recipient_id)
        .fetch_optional(&mut *connection)
        .await?
        .map(|found| text(&found, "legal_name"))
        .transpose()?
        .ok_or_else(|| {
            Error::Business(unprocessable(
                "RECIPIENT_INVALID",
                "Choose an active employee in this company.",
            ))
        })?;
    let (branch_id, department_id) = match row.scope_kind.as_str() {
        "branch" => (row.scope_node_id.clone(), None),
        "department" => (row.scope_branch_id.clone(), row.scope_node_id.clone()),
        _ => (None, None),
    };
    Ok(PreviewTarget {
        scope: candidate.scope.clone(),
        row,
        legal_name,
        branch_id,
        department_id,
        iam_permissions: iam.permissions,
        iam_role_revision: iam.role_revision,
        iam_identity_version: iam.identity_version,
        iam_emergency_until: iam.emergency_until,
        beta: !beta_rows.is_empty(),
        active_session_id,
        active_revision,
        active_assignment_version,
    })
}

/// TS `currentAuthority` for a synthetic preview context
/// (`pc_executive_current_authority`).
pub async fn current_authority_target(
    connection: &mut PgConnection,
    company: &str,
    recipient_id: &str,
    target: &PreviewTarget,
    now: i64,
) -> Result<(), Error> {
    let assignment_version = target.active_assignment_version.unwrap_or(target.row.version);
    let found = sqlx::query(SQL_CURRENT_AUTHORITY)
        .bind(target.row.id.as_str())
        .bind(company)
        .bind(recipient_id)
        .bind(target.row.role.as_str())
        .bind(target.branch_id.as_deref())
        .bind(target.department_id.as_deref())
        .bind(now)
        .bind(now)
        .bind(assignment_version)
        .bind(assignment_version)
        .bind(now)
        .bind(now)
        .bind(target.iam_role_revision)
        .bind(target.iam_role_revision)
        .bind(target.iam_identity_version)
        .bind(target.iam_identity_version)
        .bind(target.iam_emergency_until)
        .bind(target.iam_emergency_until)
        .bind(now)
        .bind(target.active_session_id.as_deref())
        .bind(target.active_session_id.as_deref())
        .bind(target.active_revision)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?;
    if found.is_none() {
        return Err(access_changed().into());
    }
    Ok(())
}

/// TS `requireAuthor` for a synthetic preview context.
pub async fn require_author_target(
    connection: &mut PgConnection,
    company: &str,
    recipient_id: &str,
    target: &PreviewTarget,
    permission: &str,
    now: i64,
) -> Result<(), Error> {
    current_authority_target(connection, company, recipient_id, target, now).await?;
    let can = target.iam_permissions.iter().any(|p| p == "executive.access")
        && target
            .iam_permissions
            .iter()
            .any(|p| p == "executive.report.create")
        && eligible_for(
            connection,
            company,
            recipient_id,
            &target.row.role,
            &target.iam_permissions,
        )
        .await?;
    if !can || !target.iam_permissions.iter().any(|p| p == permission) {
        return Err(author_required().into());
    }
    Ok(())
}

/// TS `currentAuthority` for a plain actor snapshot (the collaboration
/// read ports): the same `pc_executive_current_authority` witness
/// `current_authority_target` binds, with each optional fact passed
/// through as `NULL` when the snapshot does not carry it (publisher
/// snapshots carry no session, exactly as TS strips `authority`).
#[allow(clippy::too_many_arguments)]
pub async fn current_authority_actor(
    connection: &mut PgConnection,
    assignment_id: &str,
    company: &str,
    user_id: &str,
    role: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    assignment_version: Option<i64>,
    role_revision: Option<i64>,
    identity_version: Option<i64>,
    emergency_until: Option<i64>,
    session_id: Option<&str>,
    session_revision: Option<i64>,
    now: i64,
) -> Result<(), Error> {
    let found = sqlx::query(SQL_CURRENT_AUTHORITY)
        .bind(assignment_id)
        .bind(company)
        .bind(user_id)
        .bind(role)
        .bind(branch_id)
        .bind(department_id)
        .bind(now)
        .bind(now)
        .bind(assignment_version)
        .bind(assignment_version)
        .bind(now)
        .bind(now)
        .bind(role_revision)
        .bind(role_revision)
        .bind(identity_version)
        .bind(identity_version)
        .bind(emergency_until)
        .bind(emergency_until)
        .bind(now)
        .bind(session_id)
        .bind(session_id)
        .bind(session_revision)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?;
    if found.is_none() {
        return Err(access_changed().into());
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct CandidateContext {
    pub id: String,
    pub label: String,
    pub role: String,
    pub scope: String,
    pub current: bool,
}

#[derive(Clone, Debug)]
pub struct CandidatePerson {
    pub id: String,
    pub name: String,
    pub contexts: Vec<CandidateContext>,
}

#[derive(Clone, Debug)]
pub struct OwnershipCandidates {
    pub people: Vec<CandidatePerson>,
    pub shares: Vec<ShareRefInput>,
}

struct OwnershipRow {
    preview: PreviewAssignmentRow,
    user_id: String,
    legal_name: String,
}

/// TS `ownershipCandidates` people/shares assembly (access gates are
/// applied by the caller, mirroring the transfer commit order).
pub async fn ownership_candidates_on_conn(
    connection: &mut PgConnection,
    company: &str,
    exclude_user: &str,
    report_id: &str,
    now: i64,
) -> Result<OwnershipCandidates, Error> {
    let rows = sqlx::query(SQL_OWNERSHIP_CANDIDATES)
        .bind(company)
        .bind(exclude_user)
        .bind(now)
        .bind(now)
        .bind(now)
        .bind(now)
        .fetch_all(&mut *connection)
        .await?;
    let mut ownership = Vec::with_capacity(rows.len());
    for row in &rows {
        ownership.push(OwnershipRow {
            preview: preview_row(row)?,
            user_id: text(row, "user_id")?,
            legal_name: text(row, "legal_name")?,
        });
    }
    let role_ids: Vec<String> = ownership
        .iter()
        .map(|row| row.preview.role.clone())
        .collect();
    let roles = iam_roles_on_conn(connection, company, &role_ids).await?;
    let mut current_ids = HashSet::new();
    if !ownership.is_empty() {
        let ids: Vec<String> = ownership.iter().map(|row| row.preview.id.clone()).collect();
        let ids_json = serde_json::to_string(&ids).map_err(|_| unavailable())?;
        let found = sqlx::query(SQL_OWNERSHIP_ACTIVE_CONTEXTS)
            .bind(company)
            .bind(now)
            .bind(ids_json)
            .fetch_all(&mut *connection)
            .await?;
        for row in &found {
            current_ids.insert(text(row, "assignment_id")?);
        }
    }
    let mut people: Vec<CandidatePerson> = Vec::new();
    for row in ownership {
        let Some(role) = roles.get(&row.preview.role) else {
            continue;
        };
        if !role.scopes.iter().any(|scope| scope == &row.preview.scope_kind) {
            continue;
        }
        let scope = scope_label(&row.preview);
        let context = CandidateContext {
            label: format!("{} · {}", role.name, scope),
            scope,
            id: row.preview.id.clone(),
            role: role.name.clone(),
            current: current_ids.contains(&row.preview.id),
        };
        match people.iter_mut().find(|person| person.id == row.user_id) {
            Some(person) => person.contexts.push(context),
            None => people.push(CandidatePerson {
                id: row.user_id,
                name: row.legal_name,
                contexts: vec![context],
            }),
        }
    }
    let share_rows = sqlx::query(OWNERSHIP_SHARES_SQL)
        .bind(report_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut shares = Vec::with_capacity(share_rows.len());
    for row in &share_rows {
        shares.push(ShareRefInput {
            id: text(row, "id")?,
            version: int(row, "version")?,
        });
    }
    if shares.len() > 500 {
        return Err(unprocessable(
            "TRANSFER_SHARE_LIMIT",
            "Revoke some shares before transferring this report.",
        )
        .into());
    }
    Ok(OwnershipCandidates { people, shares })
}

/// TS publisher snapshot: the actor JSON with `authority` removed.
pub fn publisher_json(current: &AuthorizedWorkContext, holding_slug: &str) -> Result<String, Error> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let scope_kind = match assignment.scope_kind {
        WorkScopeKind::Holding => "holding",
        WorkScopeKind::Branch => "branch",
        WorkScopeKind::Department => "department",
    };
    let holding = current.holding_id().as_str();
    let company = workspace.company_id.as_str();
    let scope = match assignment.scope_kind {
        WorkScopeKind::Holding => json!({
            "kind": "holding", "holdingId": holding, "holdingSlug": holding_slug,
            "holdingName": holding_slug, "companyId": company,
        }),
        WorkScopeKind::Branch => json!({
            "kind": "branch", "holdingId": holding, "holdingSlug": holding_slug,
            "holdingName": holding_slug, "companyId": company,
            "branchId": assignment.scope_node_id.as_ref().map(|id| id.as_str()),
            "branchSlug": workspace.branch_slug,
            "branchName": workspace.branch_slug,
        }),
        WorkScopeKind::Department => json!({
            "kind": "department", "holdingId": holding, "holdingSlug": holding_slug,
            "holdingName": holding_slug, "companyId": company,
            "branchId": workspace.branch_id.as_ref().map(|id| id.as_str()),
            "branchSlug": workspace.branch_slug,
            "branchName": workspace.branch_slug,
            "departmentId": assignment.scope_node_id.as_ref().map(|id| id.as_str()),
            "departmentSlug": workspace.department_slug,
            "departmentName": workspace.department_slug,
        }),
    };
    let iam = serde_json::to_value(project_command_iam(current)?).unwrap_or(Value::Null);
    let value = json!({
        "userId": current.user_id().as_str(),
        "holdingId": holding,
        "holdingSlug": holding_slug,
        "holdingName": holding_slug,
        "companyId": company,
        "branchId": workspace.branch_id.as_ref().map(|id| id.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|id| id.as_str()),
        "branchSlug": workspace.branch_slug,
        "departmentSlug": workspace.department_slug,
        "assignmentId": assignment.id.as_str(),
        "role": assignment.role,
        "scope": scope,
        "assignmentScope": scope_kind,
        "inherited": false,
        "beta": current.beta(),
        "modules": current.modules(),
        "iam": iam,
    });
    to_text(&value)
}

// ---------------------------------------------------------------------------
// Report access on the ledger connection (TS `reportAccess`).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct ReportAccessData {
    pub report: ReportRow,
    pub share: Option<ShareRow>,
    pub owner: bool,
    pub definition: Definition,
    pub filters: Filters,
    pub can_edit: bool,
}

fn parse_stored_definition(text: &str) -> Result<Definition, Error> {
    let value: Value = serde_json::from_str(text).map_err(|_| Error::Business(store_invalid()))?;
    Ok(parse_definition(&value)?)
}

fn parse_stored_filters(text: &str) -> Result<Filters, Error> {
    let value: Value = serde_json::from_str(text).map_err(|_| Error::Business(store_invalid()))?;
    Ok(parse_filters_value(&value)?)
}

pub async fn report_access_on_conn(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    report_id: &str,
    now: i64,
) -> Result<ReportAccessData, Error> {
    require_selected_actor_current(connection, current, now).await?;
    let company = company_id(current).to_owned();
    let user = current.user_id().as_str().to_owned();
    let report = sqlx::query(REPORT_ACCESS_SQL)
        .bind(report_id)
        .bind(company.as_str())
        .fetch_optional(&mut *connection)
        .await?
        .map(|row| report_row(&row))
        .transpose()?
        .ok_or_else(|| Error::Business(missing()))?;
    let owner = report.owner_id == user;
    let share = if owner {
        None
    } else {
        sqlx::query(SHARE_ACCESS_SQL)
            .bind(report_id)
            .bind(company.as_str())
            .bind(user.as_str())
            .bind(now)
            .fetch_optional(&mut *connection)
            .await?
            .map(|row| share_row(&row))
            .transpose()?
    };
    if owner {
        require_author_current(connection, current, "executive.report.create", now).await?;
    } else if share.is_none() {
        return Err(missing().into());
    }
    if share.is_some() {
        let effect = sqlx::query(SQL_REPORT_ACCESS_EFFECT)
            .bind(company.as_str())
            .bind(user.as_str())
            .fetch_all(&mut *connection)
            .await?;
        if effect.is_empty() {
            return Err(missing().into());
        }
    }
    let (definition_text, filters_text) = match &share {
        Some(found) => (found.definition_json.as_str(), found.filters_json.as_str()),
        None => (report.definition_json.as_str(), report.filters_json.as_str()),
    };
    let definition = parse_stored_definition(definition_text)?;
    let filters = parse_stored_filters(filters_text)?;
    let can_edit = if owner {
        current.has_permission("executive.report.edit")
    } else {
        share.as_ref().is_some_and(|found| found.role == "editor")
            && can_author_current(connection, current).await?
            && current.has_permission("executive.report.edit")
    };
    Ok(ReportAccessData {
        report,
        share,
        owner,
        definition,
        filters,
        can_edit,
    })
}

// ---------------------------------------------------------------------------
// Metric catalog gates (TS `metricCatalogFor` dev core). The production
// enabled-module stage mirrors the generation worker; the brand
// company-authority stage stays unbound exactly as in the worker port.
// ---------------------------------------------------------------------------

struct MetricSpecRow {
    id: &'static str,
    module_id: &'static str,
    permission: &'static str,
    required: &'static str,
    module_gate: &'static str,
    company_only: bool,
    dept_unsupported: bool,
    beta_unsupported: bool,
    holding_owner_only: bool,
    acceptance_pending: bool,
    unit: &'static str,
    formula: &'static str,
    description: &'static str,
}

fn spec_for(metric: &str) -> Option<&'static MetricSpecRow> {
    SPECS.iter().find(|spec| spec.id == metric)
}

/// TS `metricBreakdowns` (`domain/executive/metrics`).
pub fn metric_breakdowns(metric: &str) -> Vec<&'static str> {
    let all: &[&'static str] = match metric {
        "hotel-occupancy" | "hotel-adr" | "hotel-revpar" => &["default", "month", "branch", "property"],
        "hotel-guest-account-balance" => &["default", "branch", "property"],
        "hotel-night-audit-blockers" => &["default", "month", "status", "property"],
        "active-subscriptions" => &["default", "status", "plan"],
        "overdue-invoices" => &["default", "month", "status"],
        "inventory" => &["default", "warehouse"],
        "available-stock" | "inventory-shortages" => &["default", "product", "warehouse"],
        "inventory-movements" => &["default", "month", "movement-type", "warehouse", "unit"],
        "overdue-project-milestones" => &["default", "project", "owner", "age-band"],
        "project-dependency-blockers" => &["default", "project"],
        "project-actual-hours" | "project-posted-cost" => &["default", "month", "project"],
        "recent-customer-activity" | "collaboration-thread-activity" => &["default", "month", "activity-type"],
        "active-legal-obligations" => &["default", "status", "month"],
        "active-legal-holds" => &["default", "status"],
        "inspection-pass-rate" => &["default", "month", "branch"],
        "headcount" => &["default", "branch", "department", "level"],
        "approved-leave-duration" | "authorized-overtime-duration" => &["default", "month", "branch", "department"],
        "payroll-summary" | "cash-receipts" | "exception-resolution-time" => &["default", "month"],
        "close-blockers" => &["default", "month", "status"],
        "asset-retirements" => &["default", "month", "branch"],
        "open-support-tickets" | "overdue-support-sla" => &["default", "status", "branch", "department"],
        "active-support-incidents" => &["default", "status", "severity", "branch", "department"],
        "active-assets" | "asset-condition-location" | "open-work-orders" | "blocked-maintenance" => &["default", "status", "branch", "department"],
        "asset-downtime" => &["default", "month", "asset", "branch", "department"],
        "open-operations-exceptions" | "operations-escalations" => &["default", "status", "branch", "department", "age-band"],
        "quality-holds" => &["default", "status", "branch"],
        "quality-releases" | "identity-change-events" => &["default", "month", "status"],
        "opportunity-pipeline" => &["default", "month", "status", "branch"],
        "overdue-followups" => &["default", "month", "status", "branch", "department"],
        "brand-profiles" => &["default", "branch"],
        "brand-profile-updates" => &["default", "month"],
        "active-assignments" | "pending-access-reviews" => &["default", "status", "branch", "department"],
        "active-organization-nodes" | "pending-structure-changes" => &["default", "status", "branch"],
        "marketing-lead-candidates" => &["default", "status", "month", "branch", "department"],
        "marketing-engagement-events" => &["default", "month", "status", "branch", "department"],
        "completed-manufacturing-orders" | "manufacturing-orders-with-scrap" => &["default", "month", "branch"],
        "production-cost" => &["default", "month", "branch", "product", "warehouse"],
        "planning-shortage-scenarios" | "proposed-planning-recommendations" | "capacity-feasible-recommendations" => &["default", "status", "month", "branch"],
        "open-ecommerce-carts" => &["default", "status", "month", "branch", "department"],
        "completed-ecommerce-checkouts" | "ecommerce-return-links" | "ecommerce-fulfillment-links" => &["default", "month", "status", "branch", "department"],
        "active-benefit-elections" => &["default", "status"],
        "published-benefit-plans" => &["default"],
        "learning-completions" => &["default", "month", "branch", "department"],
        "overdue-required-learning" | "open-requisitions" | "application-stage-counts" | "open-service-orders" => &["default", "status", "branch", "department"],
        "field-visit-completion" => &["default", "month", "status", "branch", "department", "technician"],
        "service-billing-releases" => &["default", "month", "branch", "department"],
        "approved-agent-versions" => &["default"],
        "agent-invocation-outcomes" => &["default", "month", "status"],
        "sales-fulfillment-rate" => &["default", "month", "status", "branch"],
        "sales-cancellations" | "sales-cancellation-value" => &["default", "month", "branch"],
        "sales-orders" | "purchase-orders" | "pos-sales" | "open-po-receipts" | "invoice-match-exceptions" => &["default", "month", "status", "branch"],
        "net-pos-sales" | "pos-payment-mix" => &["default", "month", "branch"],
        "receivables" | "payables" | "invoiced-sales" => &["default", "month", "status"],
        _ => &["default"],
    };
    all.to_vec()
}

/// TS `metricSupportsComparison` (`periodComparableMetrics`).
pub fn metric_supports_comparison(metric: &str) -> bool {
    PERIOD_COMPARABLE.contains(&metric)
}

const PERIOD_COMPARABLE: &[&str] = &[
    "receivables", "payables", "invoiced-sales", "cash-receipts", "sales-orders",
    "sales-fulfillment-rate", "sales-cancellations", "sales-cancellation-value",
    "purchase-orders", "open-po-receipts", "invoice-match-exceptions", "pos-sales",
    "net-pos-sales", "pos-payment-mix", "payroll-summary", "approved-leave-duration",
    "authorized-overtime-duration", "hotel-occupancy", "hotel-adr", "hotel-revpar",
    "hotel-night-audit-blockers", "project-actual-hours", "project-posted-cost",
    "identity-change-events", "quality-releases", "inspection-pass-rate",
    "opportunity-pipeline", "overdue-followups", "brand-profile-updates",
    "overdue-invoices", "marketing-engagement-events", "completed-manufacturing-orders",
    "manufacturing-orders-with-scrap", "production-cost", "recent-customer-activity",
    "asset-downtime", "exception-resolution-time", "planning-shortage-scenarios",
    "proposed-planning-recommendations", "capacity-feasible-recommendations",
    "completed-ecommerce-checkouts", "ecommerce-return-links",
    "ecommerce-fulfillment-links", "learning-completions", "application-stage-counts",
    "service-billing-releases", "field-visit-completion", "agent-invocation-outcomes",
    "asset-retirements", "collaboration-thread-activity",
];

fn catalog_access_available(spec: &MetricSpecRow, view: &ExecutiveContextView) -> bool {
    let required_ok = spec
        .required
        .split(',')
        .filter(|permission| !permission.is_empty())
        .all(|permission| view.has_permission(permission));
    view.has_permission(spec.permission)
        && required_ok
        && (!spec.holding_owner_only || (view.role == "holding_owner" && view.scope_kind == "holding"))
        && (spec.module_gate.is_empty() || view.modules.iter().any(|module| module == spec.module_gate))
        && !(spec.company_only && (view.branch_id.is_some() || view.department_id.is_some()))
        && !(spec.beta_unsupported && view.beta)
        && !(view.department_id.is_some()
            && (matches!(spec.id, "pos-sales" | "hotel-rooms") || spec.dept_unsupported))
}

/// Available metric ids for `view` (TS `metricCatalogFor` available stage).
pub async fn catalog_available_ids(
    connection: &mut PgConnection,
    view: &ExecutiveContextView,
) -> Result<HashSet<&'static str>, Error> {
    let production = std::env::var("NODE_ENV").as_deref() == Ok("production");
    let enabled = if production {
        Some(
            PgFeatureAvailability::new(connection)
                .enabled_production_modules(&view.company_id)
                .await?,
        )
    } else {
        None
    };
    let mut available = HashSet::new();
    for spec in SPECS {
        let access = catalog_access_available(spec, view);
        let mut ok = access && (!spec.acceptance_pending || !production);
        if production {
            if spec.acceptance_pending {
                ok = false;
            } else if ok
                && !enabled
                    .as_ref()
                    .is_some_and(|set| set.iter().any(|module| module == spec.module_id))
            {
                ok = false;
            }
        }
        if ok {
            available.insert(spec.id);
        }
    }
    Ok(available)
}

/// TS `metricCatalogFor` entry values over [`SPECS`] (the worker
/// `MetricInfo` label/date-basis fields stay with that module-private
/// port): availability from [`catalog_available_ids`], breakdowns and
/// comparison support from the domain tables above.
pub async fn metric_catalog_values(
    connection: &mut PgConnection,
    view: &ExecutiveContextView,
) -> Result<Vec<Value>, Error> {
    let available = catalog_available_ids(connection, view).await?;
    let production = std::env::var("NODE_ENV").as_deref() == Ok("production");
    Ok(SPECS
        .iter()
        .map(|spec| {
            let is_available = available.contains(spec.id);
            let reason = if is_available {
                Value::Null
            } else if spec.acceptance_pending && production {
                json!("The adapter is implemented, but source reconciliation and business acceptance are pending.")
            } else {
                json!("The selected work role or scope does not allow this metric.")
            };
            json!({
                "id": spec.id,
                "available": is_available,
                "reason": reason,
                "acceptancePending": spec.acceptance_pending,
                "unit": spec.unit,
                "description": spec.description,
                "formula": spec.formula,
                "breakdowns": metric_breakdowns(spec.id),
                "supportsComparison": metric_supports_comparison(spec.id),
            })
        })
        .collect())
}

/// TS domain `metricUnavailable` payload.
pub fn metric_unavailable_value(
    metric: &str,
    reason: &str,
    status: &str,
    currency: &str,
    now: i64,
) -> Value {
    let spec = spec_for(metric);
    let unit = spec.map_or("count", |found| found.unit);
    let holding_only = spec.is_some_and(|found| found.holding_owner_only);
    json!({
        "schemaVersion": 2,
        "metric": metric,
        "total": "0",
        "rows": [],
        "unit": unit,
        "valueScale": if unit == "quantity" { 3 } else if unit == "count" || unit == "duration" { 0 } else { 2 },
        "currency": if unit == "money" { Value::String(currency.to_owned()) } else { Value::Null },
        "formula": spec.map_or("", |found| found.formula),
        "definition": spec.map_or("", |found| found.description),
        "scope": if holding_only { "Unavailable Holding billing" } else { "Unavailable" },
        "scopeBoundary": { "level": if holding_only { "holding" } else { "company" }, "revision": "unavailable" },
        "referenceAt": now,
        "updatedAt": now,
        "sourceRevision": "unavailable",
        "queryDefinitionRevision": format!("{metric}:1"),
        "revision": "unavailable",
        "status": status,
        "sourceReferences": [],
        "error": reason,
    })
}

/// Live metric reads fail closed: the production metric port in the
/// generation worker is module-private, so no faithful `queryMetric`
/// binding exists at this seam yet (promotion is a lead follow-up).
pub async fn query_metric_read(
    _connection: &mut PgConnection,
    _view: &ExecutiveContextView,
    _metric: &str,
    _filters: &Filters,
    _breakdown: &str,
) -> Result<Value, Error> {
    Err(metric_unavailable_error().into())
}

// Generated gate rows mirroring the worker `METRIC_SPECS` (TS
// `domain/executive/metrics` specs): id, module, permission, required,
// gate, company-only, dept-unsupported, beta-unsupported, holding-owner,
// acceptance-pending, unit, formula, description.
#[rustfmt::skip]
const SPECS: &[MetricSpecRow] = &[
    MetricSpecRow { id: "legal-records", module_id: "legal", permission: "legal.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: false, unit: "count", formula: "Count visible legal items updated in the selected period, grouped by state.", description: "Records visible to the current reader, grouped by state." },
    MetricSpecRow { id: "legal-contract-value", module_id: "legal", permission: "legal.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: false, unit: "money", formula: "Sum recorded contract face values for visible legal items in the selected currency and update interval; not recognized revenue.", description: "Contract face values in the selected currency for records visible to the current reader. Not recognized revenue." },
    MetricSpecRow { id: "legal-exposure", module_id: "legal", permission: "legal.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: false, unit: "money", formula: "Sum recorded matter exposure for visible legal items in the selected currency and update interval; not a booked provision.", description: "Recorded case exposure in the selected currency for matters visible to the current reader. Not a booked provision." },
    MetricSpecRow { id: "active-legal-obligations", module_id: "legal", permission: "legal.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count nonterminal commitment schedule rows attached to visible, active Legal records. A due date is a deadline, not an effective interval.", description: "Nonterminal commitment schedule rows attached to visible, active Legal records." },
    MetricSpecRow { id: "active-legal-holds", module_id: "legal", permission: "legal.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count distinct legal hold records in active or release_requested state whose source legal item passes the current Legal visibility rule; related target links are not counted as additional holds.", description: "Active and release-requested legal holds attached to source records visible to the current reader." },
    MetricSpecRow { id: "active-subscriptions", module_id: "commercial", permission: "company.owner", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: true, acceptance_pending: true, unit: "count", formula: "Count current Holding billing_enrollments started by the reference time and without ended_at (a scheduled ending remains active only until effective_at), plus beta_billing snapshots with a subscription ID, active or trialing status, and no expired current period.", description: "Current Holding billing enrollments and active legacy Stripe subscription snapshots." },
    MetricSpecRow { id: "overdue-invoices", module_id: "commercial", permission: "company.owner", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: true, acceptance_pending: true, unit: "count", formula: "Count current Holding billing_invoices with status open or uncollectible, due_at before the reference time, and due_at within the selected UTC interval; draft, paid and void invoices are excluded.", description: "Unpaid issued Holding invoices whose due date has passed. The local billing source records invoice state, not a partial remaining balance." },
    MetricSpecRow { id: "receivables", module_id: "finance", permission: "finance.read", required: "", module_gate: "", company_only: true, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: false, unit: "money", formula: "Sum outstanding_minor for posted and partially paid receivable invoices in the selected currency and invoice-date range.", description: "Current outstanding amount on posted and partially paid receivable invoices, grouped by status. No draft or void invoices." },
    MetricSpecRow { id: "payables", module_id: "finance", permission: "finance.read", required: "", module_gate: "", company_only: true, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: false, unit: "money", formula: "Sum outstanding_minor for posted and partially paid payable invoices in the selected currency and invoice-date range.", description: "Current outstanding amount on posted and partially paid payable invoices, grouped by status." },
    MetricSpecRow { id: "invoiced-sales", module_id: "finance", permission: "finance.read", required: "", module_gate: "", company_only: true, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: false, unit: "money", formula: "Sum total_minor including tax for posted, partially paid and paid receivable invoices in the selected currency and invoice-date range.", description: "Posted, partially paid and paid receivable invoice totals including tax, grouped by invoice month. This is invoiced value, not recognized revenue or cash collected." },
    MetricSpecRow { id: "cash-receipts", module_id: "finance", permission: "finance.read", required: "", module_gate: "", company_only: true, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "money", formula: "Sum finance_payments.amount_minor for receipt payments linked to a posted journal whose posted_at is in the selected UTC interval, excluding payment IDs with an immutable reversal.", description: "Posted customer receipts in the selected currency. Voided, unposted and reversed receipts are excluded." },
    MetricSpecRow { id: "close-blockers", module_id: "finance", permission: "finance.read", required: "", module_gate: "", company_only: true, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count the latest finance_close_checks row per accounting period and check key when its status is block, it is unresolved, and its accounting period is still open or closing.", description: "Latest unresolved blocking finance checks for periods in the selected interval." },
    MetricSpecRow { id: "sales-orders", module_id: "sales", permission: "commerce.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: false, unit: "money", formula: "Sum subtotal_minor plus tax_minor for confirmed, partially fulfilled and fulfilled sales orders in the selected currency and order-date range.", description: "Confirmed, partially fulfilled and fulfilled sales order value including tax, grouped by order month." },
    MetricSpecRow { id: "sales-fulfillment-rate", module_id: "sales", permission: "commerce.read", required: "", module_gate: "sales", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "percent", formula: "Count eligible confirmed sales orders currently in fulfilled state divided by eligible confirmed, partially fulfilled and fulfilled sales orders; include only orders with at least one line. Each order counts once regardless of product unit.", description: "Share of eligible confirmed sales orders that are currently fully fulfilled. Each order counts once regardless of product unit." },
    MetricSpecRow { id: "sales-cancellations", module_id: "sales", permission: "commerce.read", required: "", module_gate: "sales", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count sales orders in the terminal cancelled state, dated by the state transition's updated_at value.", description: "Sales orders in the terminal cancelled state, dated by the state transition's updated_at value." },
    MetricSpecRow { id: "sales-cancellation-value", module_id: "sales", permission: "commerce.read", required: "", module_gate: "sales", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "money", formula: "Sum subtotal_minor plus tax_minor for cancelled sales orders with approved_by set, in the selected currency and UTC cancellation interval. Draft cancellations are excluded; this is order value, not lost revenue.", description: "Value including tax for previously approved sales orders that are now cancelled, in the selected currency." },
    MetricSpecRow { id: "purchase-orders", module_id: "procurement", permission: "commerce.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: false, unit: "money", formula: "Sum subtotal_minor plus tax_minor for confirmed, partially fulfilled and fulfilled purchase orders in the selected currency and order-date range.", description: "Confirmed, partially fulfilled and fulfilled purchase order value including tax, grouped by order month." },
    MetricSpecRow { id: "open-po-receipts", module_id: "procurement", permission: "commerce.read", required: "", module_gate: "procurement", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count distinct confirmed or partially fulfilled purchase orders due in the selected interval that have at least one order line where fulfilled_milli is less than quantity_milli. Received quantities are taken from completed goods receipts.", description: "Confirmed or fulfilled purchase orders with at least one ordered quantity that has not yet been received, grouped by due month, state or Branch." },
    MetricSpecRow { id: "invoice-match-exceptions", module_id: "procurement", permission: "finance.read", required: "", module_gate: "procurement", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count current supplier invoice matches whose status is returned and whose receipt links have no replacement active match, or whose status is review with a quantity mismatch or subtotal variance. Count each match row once, grouped by invoice month, exception type or Branch.", description: "Returned supplier invoice matches without a replacement active match, and unapproved quantity or subtotal variances within the reader's authorized Company scope." },
    MetricSpecRow { id: "headcount", module_id: "people_payroll", permission: "people.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: false, unit: "count", formula: "Count distinct active people with an effective active engagement today; latest start date then engagement ID selects one breakdown group.", description: "Distinct active people with a currently effective active engagement, counted once across engagements in the selected scope." },
    MetricSpecRow { id: "approved-leave-duration", module_id: "people_payroll", permission: "people.read", required: "module.people_payroll.read", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "quantity", formula: "Sum calculated_units (or the recorded legacy days when calculated_units is absent) for approved leave requests visible to the current reader, grouped by request start month, Branch or Department. Requests are dated by their start date; units remain leave days.", description: "Saved leave-day units for approved requests the current reader is permitted to open. Employee identity, leave type and handover notes are excluded." },
    MetricSpecRow { id: "authorized-overtime-duration", module_id: "people_payroll", permission: "people.read", required: "module.people_payroll.read", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "duration", formula: "Sum overtime_payroll_handoffs.minutes converted to exact milliseconds by local work date, for approved overtime requests visible to the current reader. Planned, unapproved and withdrawn requests are excluded.", description: "Final, immutable overtime minutes handed to Payroll for approved requests visible to the current reader. Reasons and employee-level pay are excluded." },
    MetricSpecRow { id: "payroll-summary", module_id: "people_payroll", permission: "payroll.read", required: "module.people_payroll.read", module_gate: "", company_only: true, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "money", formula: "Sum net_minor from posted payroll items for payroll runs whose linked Finance journal is posted, grouped by run period end month or as one Company total. Currency is selected explicitly; Branch and Department scopes are unsupported.", description: "Net pay totals from posted payroll runs with a posted Finance journal, limited to the selected Company and currency. Employee-level rows are not aggregated into the report." },
    MetricSpecRow { id: "my-tasks", module_id: "collaboration", permission: "self.tasks", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: false, unit: "count", formula: "Count tasks assigned to the current reader, due in the selected interval, excluding drafts, completed and cancelled tasks.", description: "Tasks assigned to the current reader, excluding drafts, completed and cancelled tasks, grouped by state." },
    MetricSpecRow { id: "open-operations-exceptions", module_id: "operations", permission: "records.read", required: "", module_gate: "operations", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count staff tasks visible to the current reader that are past due and not completed or cancelled at the reference time. A task enters this exception cohort when its due_at passes; date filters do not change this current-state count.", description: "Overdue, unfinished tasks visible through the current reader's staff-task relationships." },
    MetricSpecRow { id: "exception-resolution-time", module_id: "operations", permission: "records.read", required: "", module_gate: "operations", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "duration", formula: "Median milliseconds from due_at to the terminal completed-row updated_at among staff tasks visible to the current reader, completed after their due time, with completion time inside the selected UTC interval. This measures overdue time, not total task lifetime.", description: "Median time past the task due time before a visible task is completed." },
    MetricSpecRow { id: "operations-escalations", module_id: "operations", permission: "records.read", required: "", module_gate: "operations", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count staff tasks visible to the current reader that remain past due and unfinished and have a durable staff_task_alert notification for that reader on the task's current version. The alert is the scheduled Operations escalation; age is measured from due_at.", description: "Current overdue tasks with a durable overdue alert for the current reader." },
    MetricSpecRow { id: "inventory", module_id: "inventory", permission: "commerce.read", required: "", module_gate: "inventory", company_only: true, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count product and warehouse pairs with positive on-hand stock; do not add quantities with different units.", description: "Product and warehouse pairs with positive on-hand stock, grouped by warehouse. Counts locations, not mixed-unit quantities or inventory value." },
    MetricSpecRow { id: "available-stock", module_id: "inventory", permission: "commerce.read", required: "", module_gate: "inventory", company_only: false, dept_unsupported: true, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "quantity", formula: "For each active product and warehouse, subtract the larger of active reservations or quarantined quantity from on-hand stock, with a zero floor. Quantities are expressed in thousandths of each product's recorded unit and are never added across units.", description: "Current available quantity by product and warehouse. Product units remain separate and the result has no cross-unit total." },
    MetricSpecRow { id: "inventory-shortages", module_id: "inventory", permission: "commerce.read", required: "", module_gate: "inventory", company_only: false, dept_unsupported: true, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count each active product and warehouse pair once when its current available quantity, computed as the positive floor of on-hand less the larger of active reservations or quality quarantine, is below its current approved reorder point. A proposed point leaves the prior approved value active until approval; a retired point is excluded. Quantities remain in each product's unit and are never summed.", description: "Active product and warehouse pairs whose current available quantity is below the current independently approved reorder point. Proposed points do not affect this metric." },
    MetricSpecRow { id: "inventory-movements", module_id: "inventory", permission: "commerce.read", required: "", module_gate: "inventory", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "quantity", formula: "Sum signed quantity_milli from non-zero inventory_ledger events whose recorded movement_date falls within the selected UTC date range. Group by month by default; optional groups use source type, warehouse or product unit, always preserving product unit. Receipts and issues retain their signs, returns and reversals remain separate source events, and paired transfer legs offset only when grouped across their Company scope.", description: "Committed, signed inventory ledger movements grouped by date, source type, warehouse or product unit. Quantities remain separate for each product unit." },
    MetricSpecRow { id: "pos-sales", module_id: "pos", permission: "pos.reports", required: "", module_gate: "pos", company_only: false, dept_unsupported: true, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "money", formula: "Sum total_minor for completed POS sales by business date; subsequent refunds are not netted.", description: "Completed sale totals including tax and discounts, grouped by business date month. Gross completed sales before subsequent refunds." },
    MetricSpecRow { id: "net-pos-sales", module_id: "pos", permission: "pos.reports", required: "", module_gate: "pos", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "money", formula: "Sum total_minor for completed POS sales less completed sale refunds in their accounting interval. Advance refunds and unconfirmed payouts are excluded. The selected currency remains explicit and currencies are never combined.", description: "Net POS sales after refunds" },
    MetricSpecRow { id: "pos-payment-mix", module_id: "pos", permission: "pos.reports", required: "", module_gate: "pos", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "money", formula: "Sum successful pos_payments.amount_minor less pos_refund_payments.amount_minor in succeeded state, grouped by payment method, POS business month or branch for completed sales in the selected interval.", description: "Successful tender amounts for completed POS sales, net of refunds that have actually been paid out." },
    MetricSpecRow { id: "hotel-rooms", module_id: "pms", permission: "pms.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: true, holding_owner_only: false, acceptance_pending: false, unit: "count", formula: "Count configured room records by property; this is not occupancy or sellable inventory.", description: "Room records grouped by property. This is configured room count, not occupancy or sellable inventory." },
    MetricSpecRow { id: "hotel-occupancy", module_id: "pms", permission: "pms.read", required: "pms.reports", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: true, holding_owner_only: false, acceptance_pending: true, unit: "percent", formula: "Sum sold room nights divided by sum sellable room capacity nights across completed PMS Night Audit snapshots in the selected business-date interval. Night Audit stores the same sold and capacity values used by Daily Performance; open, blocked and malformed snapshots are excluded, with malformed completed snapshots marking the result partial.", description: "Weighted occupied room-night rate from completed PMS Night Audit snapshots, limited to the selected Company and Branch scope." },
    MetricSpecRow { id: "hotel-adr", module_id: "pms", permission: "pms.read", required: "pms.reports", module_gate: "", company_only: false, dept_unsupported: true, beta_unsupported: true, holding_owner_only: false, acceptance_pending: true, unit: "money", formula: "For completed Night Audit dates in the selected currency and business-date interval, sum net room revenue from PMS charge and adjustment entries whose original-entry chain reaches a night room charge, then divide by sold room nights. Group and overall values are weighted by sold room nights. Dates or groups with zero sold room nights have no ADR result; malformed completed room metrics or linked room revenue mark the result partial.", description: "Hotel average daily rate (ADR)" },
    MetricSpecRow { id: "hotel-revpar", module_id: "pms", permission: "pms.read", required: "pms.reports", module_gate: "", company_only: false, dept_unsupported: true, beta_unsupported: true, holding_owner_only: false, acceptance_pending: true, unit: "money", formula: "For completed Night Audit dates in the selected currency and business-date interval, sum net room revenue from PMS charge and adjustment entries whose original-entry chain reaches a night room charge, then divide by sellable room capacity nights. Group and overall values are weighted by sellable room capacity nights. Malformed completed room metrics or linked room revenue mark the result partial.", description: "Hotel revenue per available room (RevPAR)" },
    MetricSpecRow { id: "hotel-guest-account-balance", module_id: "pms", permission: "pms.read", required: "pms.reports", module_gate: "", company_only: true, dept_unsupported: false, beta_unsupported: true, holding_owner_only: false, acceptance_pending: true, unit: "money", formula: "Sum posted finance journal debit less credit lines on each property's configured receivable account, linked through PMS postings to guest account entry records for non-closed guest accounts. Draft, in-review, reversed and other non-posted journals are excluded. Apply the selected currency; the date filter does not apply to this current balance.", description: "Current posted PMS receivable balances for non-closed guest accounts, grouped by property or branch. The date range does not apply and currencies are never combined." },
    MetricSpecRow { id: "hotel-night-audit-blockers", module_id: "pms", permission: "pms.read", required: "pms.reports", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: true, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count pms_jobs rows in blocked state for the selected Company, Branch and business-date interval. This covers persisted blocked audit jobs; pre-start readiness checks are not stored as records and remain visible in PMS Daily Controls.", description: "Blocked PMS Night Audit jobs by property business date and stored system error code." },
    MetricSpecRow { id: "projects", module_id: "projects", permission: "records.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: false, unit: "count", formula: "Count projects owned by or explicitly shared with the current reader and created in the selected interval.", description: "Projects owned by or explicitly shared with the current reader, grouped by creation month." },
    MetricSpecRow { id: "overdue-project-milestones", module_id: "projects", permission: "records.read", required: "", module_gate: "projects", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Incomplete milestones past their UTC due time in projects owned by or shared with the current reader.", description: "Incomplete milestones past their UTC due time in projects owned by or shared with the current reader." },
    MetricSpecRow { id: "project-actual-hours", module_id: "projects", permission: "records.read", required: "", module_gate: "projects", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "duration", formula: "Sum minutes from approved, owner-reviewed project work logs and convert to exact milliseconds. Project membership is checked at read time; date filters apply to the work date.", description: "Approved project work log minutes, converted to exact milliseconds, for projects the current reader owns or belongs to." },
    MetricSpecRow { id: "project-posted-cost", module_id: "projects", permission: "records.read", required: "", module_gate: "projects", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "money", formula: "Sum approved project allocations linked to debit lines on currently posted expense or other-expense journals. Reversed and non-posted journals are excluded. The selected currency remains explicit and currencies are never combined.", description: "Finance-approved project allocations from posted expense debit lines, in the selected currency." },
    MetricSpecRow { id: "project-dependency-blockers", module_id: "projects", permission: "records.read", required: "", module_gate: "projects", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Incomplete project milestones whose prerequisite milestone is not complete, for projects owned by or shared with the current reader.", description: "Incomplete project milestones whose prerequisite milestone is not complete, for projects owned by or shared with the current reader." },
    MetricSpecRow { id: "routines", module_id: "collaboration", permission: "self.tasks", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: false, unit: "count", formula: "Count published routine templates assigned to the current reader.", description: "Published routine templates assigned to the current reader, grouped by publication status." },
    MetricSpecRow { id: "active-customers", module_id: "customer_360", permission: "commerce.read", required: "", module_gate: "", company_only: true, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count finance parties where kind is customer, status is active and merged_into_id is null.", description: "Current active canonical customer profiles. Company-wide source records do not carry branch scope." },
    MetricSpecRow { id: "recent-customer-activity", module_id: "customer_360", permission: "commerce.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count visible entries from the Customer 360 timeline. Source-record snapshots use their latest update time; immutable events use their event time.", description: "Visible entries from the Customer 360 timeline. Source-record snapshots use their latest update time; immutable events use their event time." },
    MetricSpecRow { id: "duplicate-reviews-pending", module_id: "customer_authority", permission: "commerce.sales", required: "commerce.read", module_gate: "", company_only: true, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count customer_duplicate_reviews with pending status in the current Company.", description: "Company-wide customer duplicate decisions awaiting an independent eligible reviewer." },
    MetricSpecRow { id: "identity-change-events", module_id: "customer_authority", permission: "commerce.sales", required: "commerce.read", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count customer_identity_change_events created in the selected UTC date interval, grouped by month or action.", description: "Immutable workflow events for Company customer identity change events." },
    MetricSpecRow { id: "open-support-tickets", module_id: "support", permission: "support.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count support tickets whose status is not closed or cancelled in the reader's current Company, Branch and Department scope.", description: "Tickets not closed or cancelled in the reader's current Company, Branch and Department scope." },
    MetricSpecRow { id: "overdue-support-sla", module_id: "support", permission: "support.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count open tickets with a running SLA clock whose approved due time is before the reference time.", description: "Open tickets with a running SLA clock whose approved due time is before the reference time." },
    MetricSpecRow { id: "active-support-incidents", module_id: "support", permission: "support.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count support_incidents in open, investigating or mitigated state, grouped by status, severity or authorized organization location.", description: "Open, investigating or mitigated incidents in the reader's current Company, Branch and Department scope. Incident narrative and linked customer ticket text are not aggregated." },
    MetricSpecRow { id: "active-assets", module_id: "assets", permission: "records.read", required: "", module_gate: "assets", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count operational_assets whose lifecycle_status is in_service, grouped by condition, branch or department.", description: "Assets in the in-service lifecycle state, grouped by condition, branch or department." },
    MetricSpecRow { id: "asset-condition-location", module_id: "assets", permission: "records.read", required: "", module_gate: "assets", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count operational_assets in the in_service lifecycle state, grouped by condition, branch or department.", description: "Assets in the in-service lifecycle state, grouped by condition, branch or department." },
    MetricSpecRow { id: "asset-retirements", module_id: "assets", permission: "records.read", required: "", module_gate: "assets", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count immutable operational_asset_events with action retire and lifecycle_status retired, in the selected UTC date interval. This is not a published version history.", description: "Approved asset retirement events recorded in the selected UTC interval." },
    MetricSpecRow { id: "open-work-orders", module_id: "maintenance", permission: "records.read", required: "", module_gate: "maintenance", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count maintenance_work_orders whose status is not completed or cancelled, in the reader's current authorized organization scope.", description: "Work orders not completed or cancelled, in the reader's current authorized organization scope." },
    MetricSpecRow { id: "asset-downtime", module_id: "maintenance", permission: "records.read", required: "", module_gate: "maintenance", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "duration", formula: "Sum the union of recorded downtime intervals from completed or cancelled maintenance work orders, clipped to the selected UTC interval. Overlapping intervals for the same asset count once.", description: "Recorded asset downtime" },
    MetricSpecRow { id: "blocked-maintenance", module_id: "maintenance", permission: "records.read", required: "", module_gate: "maintenance", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Current blocked work orders in the reader's authorized organization scope.", description: "Current blocked work orders in the reader's authorized organization scope." },
    MetricSpecRow { id: "quality-holds", module_id: "quality", permission: "quality.read", required: "", module_gate: "", company_only: false, dept_unsupported: true, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count inventory_quality_holds whose status is not released, cancelled or disposed.", description: "Nonterminal quality holds in the reader's Company or Branch scope." },
    MetricSpecRow { id: "quality-releases", module_id: "quality", permission: "quality.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count inventory_quality_holds with status released and released_at inside the selected UTC date interval.", description: "Quality releases" },
    MetricSpecRow { id: "inspection-pass-rate", module_id: "quality", permission: "quality.read", required: "", module_gate: "quality", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "percent", formula: "Passed inventory_quality_inspections rows divided by all immutable pass/fail inventory_quality_inspections rows in the selected UTC inspection-time interval. Each reinspection is a separate finalized event; this is not a published version history.", description: "Passed immutable quality inspection events as a share of all finalized pass/fail events." },
    MetricSpecRow { id: "opportunity-pipeline", module_id: "crm", permission: "commerce.read", required: "", module_gate: "crm", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "money", formula: "Sum expected_minor for discovery, proposal and negotiation opportunities in the selected currency and close-date interval.", description: "Open CRM opportunity expected value in the selected currency and close-date interval." },
    MetricSpecRow { id: "overdue-followups", module_id: "crm", permission: "commerce.read", required: "", module_gate: "crm", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count open customer_followups due before the current UTC date in the reader's scoped orders.", description: "Open customer follow-ups due before the current UTC date in the reader's scoped orders." },
    MetricSpecRow { id: "brand-profiles", module_id: "brand", permission: "records.read", required: "", module_gate: "brand", company_only: true, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count organization_brand_profiles joined to active Branch nodes in the Company. Holding-level rows and profiles for inactive Branches are excluded.", description: "Current brand profile rows for active Branches in the Company; this is not a published version history." },
    MetricSpecRow { id: "brand-profile-updates", module_id: "brand", permission: "records.read", required: "", module_gate: "brand", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count current profile rows for active Branches in the Company whose updated_at is within the selected UTC interval. This does not count each edit because the source stores only the current row.", description: "Current active Branch profile rows last updated in the selected UTC date interval; this is not a published version history." },
    MetricSpecRow { id: "active-assignments", module_id: "identity_access", permission: "iam.read", required: "", module_gate: "identity_access", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count assignments for which iam_assignment_active(id, reference time) is true, limited to the selected organization scope. This rechecks validity, revocation, parent grants, role publication, principal status and lifecycle/policy eligibility.", description: "Currently effective, non-revoked assignments, grouped by role or assignment scope." },
    MetricSpecRow { id: "pending-access-reviews", module_id: "identity_access", permission: "iam.review", required: "", module_gate: "identity_access", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count pending iam_access_review_items in open campaigns, limited to the selected organization scope.", description: "Open access review decisions still awaiting an eligible reviewer." },
    MetricSpecRow { id: "active-organization-nodes", module_id: "organization", permission: "organization.manage", required: "", module_gate: "organization", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count active organization_nodes whose kind is branch or department, limited to the selected branch or department.", description: "Active branch and department nodes in the current Company scope." },
    MetricSpecRow { id: "pending-structure-changes", module_id: "organization", permission: "organization.manage", required: "", module_gate: "organization", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count organization_node_changes in submitted state; branch selections limit the metric to department changes for that Branch.", description: "Organization change requests currently submitted for review." },
    MetricSpecRow { id: "marketing-lead-candidates", module_id: "marketing", permission: "records.read", required: "", module_gate: "marketing", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Lead candidate counts by current handoff state; contact fields are not read.", description: "Lead candidate counts by current handoff state; contact fields are not read." },
    MetricSpecRow { id: "marketing-engagement-events", module_id: "marketing", permission: "records.read", required: "", module_gate: "marketing", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count marketing_engagement_events in the selected UTC interval, joined to candidates only to apply the current organization scope.", description: "Marketing engagement events" },
    MetricSpecRow { id: "completed-manufacturing-orders", module_id: "manufacturing", permission: "records.read", required: "", module_gate: "manufacturing", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count manufacturing_orders with completed status and updated_at within the selected interval.", description: "Completed manufacturing orders" },
    MetricSpecRow { id: "manufacturing-orders-with-scrap", module_id: "manufacturing", permission: "records.read", required: "", module_gate: "manufacturing", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count completed manufacturing_orders with reported_scrap_milli greater than zero and updated_at within the selected UTC date interval.", description: "Manufacturing orders with reported scrap" },
    MetricSpecRow { id: "production-cost", module_id: "manufacturing", permission: "records.read", required: "", module_gate: "manufacturing", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "money", formula: "Sum amount_minor for material_issue, material_return and labor movements linked to completed manufacturing orders and posted finance journals in the selected company currency and journal posting interval; unposted movements and estimates are excluded.", description: "Posted manufacturing material and labor cost" },
    MetricSpecRow { id: "planning-shortage-scenarios", module_id: "planning", permission: "records.read", required: "", module_gate: "planning", company_only: true, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count planning_scenarios whose shortages_json contains at least one item with shortageMilli greater than zero.", description: "Planning scenarios whose recorded shortage list includes a positive shortage." },
    MetricSpecRow { id: "proposed-planning-recommendations", module_id: "planning", permission: "records.read", required: "", module_gate: "planning", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count planning_recommendations in proposed state by their scenario's Company and Branch.", description: "Proposed planning recommendations" },
    MetricSpecRow { id: "capacity-feasible-recommendations", module_id: "planning", permission: "records.read", required: "", module_gate: "planning", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count planning_recommendations where required_minutes is less than or equal to the scenario's capacity_minutes, grouped by feasible month or Branch.", description: "Capacity-feasible recommendations" },
    MetricSpecRow { id: "open-ecommerce-carts", module_id: "ecommerce", permission: "commerce.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count ecommerce_carts in open status in the authorized Company, Branch and Department scope.", description: "Current open cart counts by channel-independent status or authorized location." },
    MetricSpecRow { id: "completed-ecommerce-checkouts", module_id: "ecommerce", permission: "commerce.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count ecommerce_checkouts in confirmed, partially_fulfilled or fulfilled state whose created_at falls in the selected interval.", description: "Completed e-commerce checkouts" },
    MetricSpecRow { id: "ecommerce-return-links", module_id: "ecommerce", permission: "commerce.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count ecommerce_return_links created in the selected interval, joined through checkout and cart for current Company and organization scope.", description: "Immutable online return links counted in the selected period and authorized organization scope." },
    MetricSpecRow { id: "ecommerce-fulfillment-links", module_id: "ecommerce", permission: "commerce.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count ecommerce_fulfillment_links created in the selected interval, joined through checkout and cart for current Company and organization scope.", description: "E-commerce fulfillment links" },
    MetricSpecRow { id: "active-benefit-elections", module_id: "benefits", permission: "records.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count benefit_elections effective on the reference date with status other than cancelled; no personal fields are read.", description: "Current benefit elections" },
    MetricSpecRow { id: "published-benefit-plans", module_id: "benefits", permission: "records.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count benefit_plans with published status and an effective interval containing the reference date.", description: "Published benefit plans" },
    MetricSpecRow { id: "learning-completions", module_id: "learning", permission: "records.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count learning_assignment_events with complete action and completed status in the selected interval for assignments in the authorized scope.", description: "Completion event counts by UTC month or current course; learner identity and result evidence are not read." },
    MetricSpecRow { id: "overdue-required-learning", module_id: "learning", permission: "records.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count overdue-required-learning assignments past due and in the selected interval for assignments in the authorized scope.", description: "Overdue required learning" },
    MetricSpecRow { id: "open-requisitions", module_id: "talent", permission: "records.review", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count open requisitions whose status is open and in the selected interval for assignments in the authorized scope.", description: "Open requisitions" },
    MetricSpecRow { id: "application-stage-counts", module_id: "talent", permission: "records.review", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count application_stage_counts by status and month for assignments in the authorized scope.", description: "Application stage counts" },
    MetricSpecRow { id: "open-service-orders", module_id: "field_service", permission: "records.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count field_service_orders whose status is not completed, cancelled or billed by current organization scope.", description: "Open service orders" },
    MetricSpecRow { id: "service-billing-releases", module_id: "field_service", permission: "records.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count field_service_billing_releases created in the selected interval, joined to service orders for Company, Branch and Department scope.", description: "Released service billings" },
    MetricSpecRow { id: "field-visit-completion", module_id: "field_service", permission: "records.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "percent", formula: "Count eligible scheduled service orders with a recorded visit completion. Project membership is checked at read time; date filters apply to the work date.", description: "Field visit completion" },
    MetricSpecRow { id: "approved-agent-versions", module_id: "agent", permission: "records.read", required: "", module_gate: "agent", company_only: true, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count agent_versions in approved status joined to approved Company agent_catalog records.", description: "Approved agent versions" },
    MetricSpecRow { id: "agent-invocation-outcomes", module_id: "agent", permission: "records.read", required: "", module_gate: "agent", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count ai_invocation_evidence by outcome and UTC month in the selected interval for the current Company.", description: "Agent invocation outcomes" },
    MetricSpecRow { id: "collaboration-thread-activity", module_id: "collaboration", permission: "records.read", required: "", module_gate: "", company_only: false, dept_unsupported: false, beta_unsupported: false, holding_owner_only: false, acceptance_pending: true, unit: "count", formula: "Count published comments and person/record mention rows attached to a post that is visible in the current social feed scope, by UTC creation month or activity type.", description: "Conversation replies and mentions" },
];

// ---------------------------------------------------------------------------
// Share candidate validation (TS `validateShareCandidate`, shared by the
// share commit and the keyless preview).
// ---------------------------------------------------------------------------

pub struct ShareCandidate {
    pub access: ReportAccessData,
    pub legal_name: String,
    pub widgets: Vec<Widget>,
    pub definition: Definition,
    pub share_id: String,
}

pub async fn active_share_recipient(
    connection: &mut PgConnection,
    company: &str,
    recipient_id: &str,
    now: i64,
) -> Result<Option<String>, Error> {
    let row = sqlx::query(SQL_ACTIVE_SHARE_RECIPIENT)
        .bind(company)
        .bind(recipient_id)
        .bind(now)
        .bind(now)
        .bind(now)
        .bind(now)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(found) => Ok(Some(text(&found, "legal_name")?)),
        None => Ok(None),
    }
}

pub async fn validate_share_candidate(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    report_id: &str,
    input: &ShareCommandInput,
    validate_distribution: bool,
    now: i64,
) -> Result<ShareCandidate, Error> {
    require_author_current(connection, current, "executive.report.share", now).await?;
    let access = report_access_on_conn(connection, current, report_id, now).await?;
    if !access.owner {
        return Err(missing().into());
    }
    let company = company_id(current).to_owned();
    let legal_name = active_share_recipient(connection, &company, &input.recipient_id, now)
        .await?
        .filter(|_| input.recipient_id != current.user_id().as_str())
        .ok_or_else(|| {
            Error::Business(unprocessable(
                "RECIPIENT_INVALID",
                "Choose an active employee in this company.",
            ))
        })?;
    if input.role == "editor"
        && (!eligible_for(
            connection,
            &company,
            &input.recipient_id,
            "employee",
            &[],
        )
        .await?
            || input.mode == "distribution")
    {
        return Err(unprocessable(
            "EDITOR_INELIGIBLE",
            "Editors must be eligible executives using their own source access.",
        )
        .into());
    }
    if input.expires_at.is_some_and(|expires| expires <= now) {
        return Err(unprocessable("SHARE_EXPIRED", "Choose a future expiry.").into());
    }
    let widgets: Vec<Widget> = access
        .definition
        .widgets
        .iter()
        .filter(|widget| input.widget_ids.iter().any(|id| id == &widget.id))
        .cloned()
        .collect();
    let unique_ids: HashSet<&str> = input.widget_ids.iter().map(String::as_str).collect();
    if widgets.len() != unique_ids.len() {
        return Err(unprocessable(
            "WIDGET_INVALID",
            "Choose widgets from the saved report.",
        )
        .into());
    }
    if input.role == "editor" && widgets.len() != access.definition.widgets.len() {
        return Err(unprocessable(
            "EDITOR_SCOPE",
            "Editors need the complete report. Use viewer access for selected widgets.",
        )
        .into());
    }
    if input.mode == "distribution" {
        if !current.has_permission("executive.data.distribute") {
            return Err(forbidden(
                "DISTRIBUTION_FORBIDDEN",
                "Your role cannot distribute report data.",
            )
            .into());
        }
        let denied = |metrics: &[&str]| widgets.iter().any(|w| metrics.contains(&w.metric.as_str()));
        if denied(&[
            "my-tasks", "projects", "overdue-project-milestones", "project-dependency-blockers",
            "project-actual-hours", "project-posted-cost", "routines", "approved-leave-duration",
            "authorized-overtime-duration", "open-operations-exceptions",
            "exception-resolution-time", "operations-escalations",
        ]) {
            return Err(unprocessable(
                "PERSONAL_METRIC",
                "Personal work metrics can only be shared using the recipient's own access.",
            )
            .into());
        }
        if denied(&["available-stock", "inventory-shortages", "inventory-movements"]) {
            return Err(unprocessable(
                "RECIPIENT_SOURCE_REQUIRED",
                "Inventory metrics can reveal product, warehouse, reorder threshold or source movement details; share them only when each recipient reads through their own Inventory access.",
            )
            .into());
        }
        if denied(&["hotel-occupancy"]) {
            return Err(unprocessable(
                "RECIPIENT_SOURCE_REQUIRED",
                "Hotel occupancy aggregates remain recipient-scoped until aggregate disclosure and small-cohort rules are accepted.",
            )
            .into());
        }
        if denied(&["active-support-incidents"]) {
            return Err(unprocessable(
                "RECIPIENT_SOURCE_REQUIRED",
                "Support incident counts remain recipient-scoped until aggregate disclosure and small-cohort rules are accepted.",
            )
            .into());
        }
        if denied(&["active-subscriptions", "overdue-invoices"]) {
            return Err(unprocessable(
                "RECIPIENT_SOURCE_REQUIRED",
                "Holding billing metrics are limited to Holding owners and cannot be distributed to report recipients.",
            )
            .into());
        }
        if denied(&["payroll-summary"]) {
            return Err(unprocessable(
                "RECIPIENT_SOURCE_REQUIRED",
                "Payroll summaries must be read using each recipient's own Payroll permission.",
            )
            .into());
        }
        if validate_distribution {
            let view = view_from(current);
            for widget in &widgets {
                let breakdown = widget.breakdown.as_deref().unwrap_or("default");
                query_metric_read(connection, &view, &widget.metric, &input.filters, breakdown)
                    .await?;
                if widget.compare_period.is_some() {
                    let previous = previous_period(&input.filters).map_err(Error::Business)?;
                    query_metric_read(connection, &view, &widget.metric, &previous, breakdown)
                        .await?;
                }
            }
        }
    }
    let mut definition = access.definition.clone();
    definition.widgets = widgets.clone();
    Ok(ShareCandidate {
        share_id: format!("share-{report_id}-{}", input.recipient_id),
        access,
        legal_name,
        widgets,
        definition,
    })
}

// ---------------------------------------------------------------------------
// Shared write helpers.
// ---------------------------------------------------------------------------

fn write_stmt(kind: &str) -> Result<&'static erpx_platform_runtime_server::public::native_command::NativeStatement, Error> {
    statement(kind).ok_or_else(|| Error::Business(unavailable()))
}

async fn lock_report(connection: &mut PgConnection, request: &WorkflowRequest) -> Result<(), Error> {
    sqlx::query(REPORT_LOCK_SQL)
        .bind(&request.record_id)
        .execute(&mut *connection)
        .await?;
    Ok(())
}

/// Composition authority mirroring `QueueAuthority`: authorize stamps the
/// sealed actor; execute re-runs the operation author gate. Replay does
/// no owner revalidation because handlers run the TypeScript
/// pre-replay gates on this connection before `execute`.
pub struct ReportCommandAuthority<'a, C> {
    pub current: &'a AuthorizedWorkContext,
    pub clock: &'a C,
    pub permission: &'a str,
}

impl<C: Clock + Sync> PgCommandAuthority for ReportCommandAuthority<'_, C> {
    async fn lock_sources(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn authorize(
        &mut self,
        connection: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        require_selected_actor_current(connection, self.current, self.clock.now().get()).await?;
        Ok(actor(self.current)?)
    }

    async fn verify_command(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
        disposition: CommandDisposition,
    ) -> Result<(), Error> {
        if disposition == CommandDisposition::Replay {
            return Ok(());
        }
        require_author_current(
            connection,
            self.current,
            self.permission,
            self.clock.now().get(),
        )
        .await
    }
}

// ---------------------------------------------------------------------------
// Create (`executive.report.create`).
// ---------------------------------------------------------------------------

pub struct PreparedCreate {
    report_id: String,
    definition_text: String,
    filters_text: String,
    now: i64,
}

pub struct CreateReportEffects<'a, C> {
    pub current: &'a AuthorizedWorkContext,
    pub clock: &'a C,
    pub key: &'a str,
    pub input: &'a CreateCommandInput,
    pub prepared: Option<PreparedCreate>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for CreateReportEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let now = self.clock.now().get();
        require_author_current(connection, self.current, "executive.report.create", now).await?;
        let definition =
            empty_definition(&self.input.title).map_err(Error::Business)?;
        let filters = default_filters(now).map_err(Error::Business)?;
        let prepared = PreparedCreate {
            report_id: format!("report-{}", self.key),
            definition_text: to_text(&definition)?,
            filters_text: to_text(&filters)?,
            now,
        };
        let result = CommandJson::from_serializable(&json!({"id": prepared.report_id}))?;
        self.prepared = Some(prepared);
        Ok(WorkflowOutput {
            version: 1,
            result,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        let sql = write_stmt("executive_create_report")?.sql;
        sqlx::query(sql)
            .bind(&prepared.report_id)
            .bind(actor.company_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(&prepared.definition_text)
            .bind(&prepared.filters_text)
            .bind(prepared.now)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        let report: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM executive_reports WHERE id=$1 AND company_id=$2 AND owner_id=$3)",
        )
        .bind(&prepared.report_id)
        .bind(actor.company_id.as_str())
        .bind(actor.user_id.as_str())
        .fetch_one(&mut *connection)
        .await?;
        let revision: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM executive_report_revisions WHERE report_id=$1 AND version=1)",
        )
        .bind(&prepared.report_id)
        .fetch_one(&mut *connection)
        .await?;
        if !report || !revision {
            return Err(stale().into());
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Save (`executive.report.save`) and restore (delegates to save).
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct PreparedSave {
    pub definition_text: String,
    pub filters_text: String,
    pub version: i64,
    pub now: i64,
    pub owner: bool,
    pub share_id: Option<String>,
}

fn sorted_widget_ids(definition: &Definition) -> Vec<String> {
    let mut ids: Vec<String> = definition.widgets.iter().map(|w| w.id.clone()).collect();
    ids.sort();
    ids
}

pub async fn prepare_save(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    report_id: &str,
    input: &SaveCommandInput,
    now: i64,
) -> Result<(WorkflowOutput, PreparedSave), Error> {
    let access = report_access_on_conn(connection, current, report_id, now).await?;
    if !access.can_edit {
        return Err(forbidden("REPORT_READ_ONLY", "This report is shared as view only.").into());
    }
    if !access.owner {
        let report_definition = parse_stored_definition(&access.report.definition_json)?;
        if report_definition != access.definition {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "SHARED_REVISION_CHANGED",
                "The owner has a newer design. Ask them to publish the current revision before editing.",
            )
            .into());
        }
        let published = sorted_widget_ids(&access.definition);
        let current_ids = sorted_widget_ids(&report_definition);
        let mut input_ids: Vec<String> =
            input.definition.widgets.iter().map(|w| w.id.clone()).collect();
        input_ids.sort();
        let bounds_ok = published == current_ids
            && input_ids == published
            && input.filters == access.filters
            && input.definition.widgets.iter().all(|widget| {
                access.definition.widgets.iter().any(|published_widget| {
                    published_widget.id == widget.id
                        && metric_key(&published_widget.metric, published_widget.breakdown.as_deref())
                            == metric_key(&widget.metric, widget.breakdown.as_deref())
                })
            });
        if !bounds_ok {
            return Err(forbidden(
                "SHARE_BOUNDS",
                "Only the explicitly shared widgets can be edited. Ask the owner to add new data or change the approved filters.",
            )
            .into());
        }
    }
    let view = view_from(current);
    let allowed = catalog_available_ids(connection, &view).await?;
    if input.definition.widgets.iter().any(|widget| {
        !allowed.contains(widget.metric.as_str())
            || !metric_breakdowns(&widget.metric)
                .iter()
                .any(|b| *b == widget.breakdown.as_deref().unwrap_or("default"))
            || (widget.compare_period.is_some()
                && !metric_supports_comparison(&widget.metric))
    }) {
        return Err(forbidden(
            "METRIC_FORBIDDEN",
            "A widget uses a metric or comparison unavailable to your selected role.",
        )
        .into());
    }
    let version_guard: bool = sqlx::query_scalar(REPORT_VERSION_GUARD_SQL)
        .bind(report_id)
        .bind(input.expected_version)
        .fetch_one(&mut *connection)
        .await?;
    if !version_guard {
        return Err(stale().into());
    }
    if !access.owner {
        let share = access.share.as_ref().ok_or_else(|| Error::Business(missing()))?;
        let share_guard: bool = sqlx::query_scalar(SHARE_VERSION_GUARD_SQL)
            .bind(&share.id)
            .bind(share.version)
            .bind(now)
            .fetch_one(&mut *connection)
            .await?;
        if !share_guard {
            return Err(stale().into());
        }
    }
    let version = input
        .expected_version
        .checked_add(1)
        .ok_or_else(|| Error::Business(stale()))?;
    let prepared = PreparedSave {
        definition_text: to_text(&input.definition)?,
        filters_text: to_text(&input.filters)?,
        version,
        now,
        owner: access.owner,
        share_id: access.share.map(|share| share.id),
    };
    let output = WorkflowOutput {
        version,
        result: CommandJson::from_serializable(&json!({"id": report_id, "version": version}))?,
        event_scope: None,
    };
    Ok((output, prepared))
}

pub async fn apply_save(
    connection: &mut PgConnection,
    actor: &CommandActor,
    report_id: &str,
    prepared: &PreparedSave,
) -> Result<(), Error> {
    sqlx::query(write_stmt("runtime_stmt_3")?.sql)
        .bind(&prepared.definition_text)
        .bind(&prepared.filters_text)
        .bind(prepared.version)
        .bind(prepared.now)
        .bind(report_id)
        .execute(&mut *connection)
        .await?;
    sqlx::query(write_stmt("runtime_stmt_4")?.sql)
        .bind(report_id)
        .bind(prepared.version)
        .bind(&prepared.definition_text)
        .bind(&prepared.filters_text)
        .bind(actor.user_id.as_str())
        .bind(prepared.now)
        .execute(&mut *connection)
        .await?;
    if !prepared.owner {
        let share_id = prepared.share_id.as_deref().ok_or_else(unavailable)?;
        sqlx::query(write_stmt("runtime_stmt_5")?.sql)
            .bind(&prepared.definition_text)
            .bind(share_id)
            .execute(&mut *connection)
            .await?;
    }
    Ok(())
}

pub async fn retain_saved_report(
    connection: &mut PgConnection,
    company: &str,
    report_id: &str,
    prepared: &PreparedSave,
) -> Result<(), Error> {
    let row = sqlx::query(REPORT_ACCESS_SQL)
        .bind(report_id)
        .bind(company)
        .fetch_optional(&mut *connection)
        .await?
        .ok_or_else(|| Error::Business(missing()))?;
    let report = report_row(&row)?;
    if report.version != prepared.version
        || report.definition_json != prepared.definition_text
        || report.filters_json != prepared.filters_text
    {
        return Err(stale().into());
    }
    Ok(())
}

pub struct SaveReportEffects<'a, C> {
    pub current: &'a AuthorizedWorkContext,
    pub clock: &'a C,
    pub input: &'a SaveCommandInput,
    pub prepared: Option<PreparedSave>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for SaveReportEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_report(connection, request).await
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let (output, prepared) = prepare_save(
            connection,
            self.current,
            &request.record_id,
            self.input,
            self.clock.now().get(),
        )
        .await?;
        self.prepared = Some(prepared);
        Ok(output)
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        apply_save(connection, actor, &request.record_id, prepared).await
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        retain_saved_report(
            connection,
            actor.company_id.as_str(),
            &request.record_id,
            prepared,
        )
        .await
    }
}

/// Restore loads the revision under the report lock, then runs the save
/// staging with operation `executive.report.save` (receipt-compatible).
pub struct RestoreReportEffects<'a, C> {
    pub current: &'a AuthorizedWorkContext,
    pub clock: &'a C,
    pub restore: &'a RestoreCommandInput,
    pub prepared: Option<PreparedSave>,
}

pub async fn load_restore_input(
    connection: &mut PgConnection,
    report_id: &str,
    version: i64,
    expected_version: i64,
) -> Result<SaveCommandInput, Error> {
    let row = sqlx::query(RESTORE_REVISION_SQL)
        .bind(report_id)
        .bind(version)
        .fetch_optional(&mut *connection)
        .await?
        .ok_or_else(|| Error::Business(missing()))?;
    Ok(SaveCommandInput {
        expected_version,
        definition: parse_stored_definition(&text(&row, "definition_json")?)?,
        filters: parse_stored_filters(&text(&row, "filters_json")?)?,
    })
}

impl<C: Clock + Sync> PgOwnerCommandEffects for RestoreReportEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_report(connection, request).await
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let now = self.clock.now().get();
        let access =
            report_access_on_conn(connection, self.current, &request.record_id, now).await?;
        if !access.owner {
            return Err(missing().into());
        }
        let input = load_restore_input(
            connection,
            &request.record_id,
            self.restore.version,
            self.restore.expected_version,
        )
        .await?;
        let (output, prepared) = prepare_save(
            connection,
            self.current,
            &request.record_id,
            &input,
            now,
        )
        .await?;
        self.prepared = Some(prepared);
        Ok(output)
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        apply_save(connection, actor, &request.record_id, prepared).await
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        retain_saved_report(
            connection,
            actor.company_id.as_str(),
            &request.record_id,
            prepared,
        )
        .await
    }
}

// ---------------------------------------------------------------------------
// Share (`executive.report.share`).
// ---------------------------------------------------------------------------

const SHARE_BY_ID_SQL: &str = "SELECT id,report_id,company_id,recipient_id,recipient_name,role,mode,widget_ids_json,definition_json,filters_json,publisher_json,expires_at,revoked_at,version FROM executive_report_shares WHERE id=$1";

pub struct PreparedShare {
    share_id: String,
    legal_name: String,
    widget_ids_text: String,
    definition_text: String,
    publisher_text: String,
    report_version: i64,
    now: i64,
}

pub struct ShareReportEffects<'a, C> {
    pub current: &'a AuthorizedWorkContext,
    pub clock: &'a C,
    pub holding_slug: &'a str,
    pub input: &'a ShareCommandInput,
    pub prepared: Option<PreparedShare>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for ShareReportEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_report(connection, request).await
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let now = self.clock.now().get();
        let candidate = validate_share_candidate(
            connection,
            self.current,
            &request.record_id,
            self.input,
            true,
            now,
        )
        .await?;
        let guard: bool = sqlx::query_scalar(REPORT_OWNER_VERSION_GUARD_SQL)
            .bind(&request.record_id)
            .bind(self.current.user_id().as_str())
            .bind(candidate.access.report.version)
            .fetch_one(&mut *connection)
            .await?;
        if !guard {
            return Err(stale().into());
        }
        let prepared = PreparedShare {
            widget_ids_text: to_text(
                &candidate
                    .widgets
                    .iter()
                    .map(|widget| widget.id.clone())
                    .collect::<Vec<String>>(),
            )?,
            definition_text: to_text(&candidate.definition)?,
            publisher_text: publisher_json(self.current, self.holding_slug)?,
            report_version: candidate.access.report.version,
            share_id: candidate.share_id,
            legal_name: candidate.legal_name,
            now,
        };
        let result = CommandJson::from_serializable(&json!({"id": prepared.share_id}))?;
        let version = prepared.report_version;
        self.prepared = Some(prepared);
        Ok(WorkflowOutput {
            version,
            result,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        let filters_text = to_text(&self.input.filters)?;
        sqlx::query(write_stmt("runtime_stmt_6")?.sql)
            .bind(&prepared.share_id)
            .bind(&request.record_id)
            .bind(actor.company_id.as_str())
            .bind(&self.input.recipient_id)
            .bind(&prepared.legal_name)
            .bind(&self.input.role)
            .bind(&self.input.mode)
            .bind(&prepared.widget_ids_text)
            .bind(&prepared.definition_text)
            .bind(&filters_text)
            .bind(&prepared.publisher_text)
            .bind(self.input.expires_at)
            .bind(prepared.now)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        let row = sqlx::query(SHARE_BY_ID_SQL)
            .bind(&prepared.share_id)
            .fetch_optional(&mut *connection)
            .await?
            .ok_or_else(|| Error::Business(stale()))?;
        let share = share_row(&row)?;
        if share.report_id != request.record_id
            || share.definition_json != prepared.definition_text
            || share.revoked_at.is_some()
        {
            return Err(stale().into());
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Transfer (`executive.report.transfer`).
// ---------------------------------------------------------------------------

pub struct PreparedTransfer {
    owner_id: String,
    new_version: i64,
    definition_json: String,
    filters_json: String,
    revoked_count: i64,
    now: i64,
}

pub struct TransferReportEffects<'a, C> {
    pub current: &'a AuthorizedWorkContext,
    pub clock: &'a C,
    pub input: &'a TransferCommandInput,
    pub prepared: Option<PreparedTransfer>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for TransferReportEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_report(connection, request).await
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let now = self.clock.now().get();
        require_author_current(connection, self.current, "executive.report.share", now).await?;
        let access =
            report_access_on_conn(connection, self.current, &request.record_id, now).await?;
        if !access.owner {
            return Err(missing().into());
        }
        if self.input.expected_version != access.report.version {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "REPORT_CHANGED",
                "The report changed. Reload it before transferring ownership.",
            )
            .into());
        }
        let company = company_id(self.current).to_owned();
        let user = self.current.user_id().as_str().to_owned();
        let candidates = ownership_candidates_on_conn(
            connection,
            &company,
            &user,
            &request.record_id,
            now,
        )
        .await?;
        let person = candidates.people.iter().find(|p| p.id == self.input.owner_id);
        let context = person.and_then(|found| {
            found
                .contexts
                .iter()
                .find(|entry| entry.id == self.input.assignment_id)
        });
        if person.is_none() || context.is_none() {
            return Err(unprocessable(
                "TRANSFER_TARGET_INVALID",
                "Choose an active Executive with an eligible work role.",
            )
            .into());
        }
        let target = build_preview_context(
            connection,
            &company,
            &self.input.owner_id,
            &self.input.assignment_id,
            now,
        )
        .await?;
        require_author_target(
            connection,
            &company,
            &self.input.owner_id,
            &target,
            "executive.report.share",
            now,
        )
        .await?;
        let mut expected_sorted: Vec<(String, i64)> = self
            .input
            .expected_shares
            .iter()
            .map(|share| (share.id.clone(), share.version))
            .collect();
        expected_sorted.sort();
        let mut current_sorted: Vec<(String, i64)> = candidates
            .shares
            .iter()
            .map(|share| (share.id.clone(), share.version))
            .collect();
        current_sorted.sort();
        if expected_sorted != current_sorted {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "TRANSFER_SHARES_CHANGED",
                "Report shares changed. Review the latest transfer preview.",
            )
            .into());
        }
        let guard: bool = sqlx::query_scalar(REPORT_OWNER_VERSION_GUARD_SQL)
            .bind(&request.record_id)
            .bind(user.as_str())
            .bind(self.input.expected_version)
            .fetch_one(&mut *connection)
            .await?;
        if !guard {
            return Err(stale().into());
        }
        let target_guard: bool = sqlx::query_scalar(SQL_TARGET_GUARD)
            .bind(target.row.id.as_str())
            .bind(target.row.company_id.as_str())
            .bind(self.input.owner_id.as_str())
            .bind(target.row.role.as_str())
            .bind(target.row.version)
            .bind(target.row.scope_kind.as_str())
            .bind(target.row.scope_node_id.as_deref())
            .bind(now)
            .bind(now)
            .bind(now)
            .bind(now)
            .bind(target.iam_identity_version)
            .bind(target.iam_role_revision)
            .bind(target.row.scope_kind.as_str())
            .fetch_one(&mut *connection)
            .await?;
        if !target_guard {
            return Err(stale().into());
        }
        let current_refs: Vec<ShareRefInput> = current_sorted
            .iter()
            .map(|(id, version)| ShareRefInput {
                id: id.clone(),
                version: *version,
            })
            .collect();
        let set_guard: bool = sqlx::query_scalar(SHARE_SET_GUARD_SQL)
            .bind(&request.record_id)
            .bind(to_text(&current_refs)?)
            .fetch_one(&mut *connection)
            .await?;
        if !set_guard {
            return Err(stale().into());
        }
        let new_version = access
            .report
            .version
            .checked_add(1)
            .ok_or_else(|| Error::Business(stale()))?;
        let prepared = PreparedTransfer {
            owner_id: self.input.owner_id.clone(),
            revoked_count: current_sorted.len() as i64,
            definition_json: access.report.definition_json.clone(),
            filters_json: access.report.filters_json.clone(),
            new_version,
            now,
        };
        let result = CommandJson::from_serializable(&json!({
            "id": request.record_id,
            "ownerId": prepared.owner_id,
            "version": new_version,
            "revokedShares": prepared.revoked_count,
        }))?;
        self.prepared = Some(prepared);
        Ok(WorkflowOutput {
            version: new_version,
            result,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        sqlx::query(write_stmt("runtime_stmt_7")?.sql)
            .bind(&prepared.owner_id)
            .bind(prepared.new_version)
            .bind(prepared.now)
            .bind(&request.record_id)
            .execute(&mut *connection)
            .await?;
        sqlx::query(write_stmt("runtime_stmt_8")?.sql)
            .bind(&request.record_id)
            .bind(prepared.new_version)
            .bind(&prepared.definition_json)
            .bind(&prepared.filters_json)
            .bind(actor.user_id.as_str())
            .bind(prepared.now)
            .execute(&mut *connection)
            .await?;
        sqlx::query(write_stmt("runtime_stmt_9")?.sql)
            .bind(prepared.now)
            .bind(&request.record_id)
            .execute(&mut *connection)
            .await?;
        sqlx::query(write_stmt("runtime_stmt_10")?.sql)
            .bind(prepared.now)
            .bind(&request.record_id)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        let row = sqlx::query(REPORT_ACCESS_SQL)
            .bind(&request.record_id)
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *connection)
            .await?
            .ok_or_else(|| Error::Business(missing()))?;
        let report = report_row(&row)?;
        if report.owner_id != prepared.owner_id || report.version != prepared.new_version {
            return Err(stale().into());
        }
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM executive_report_shares WHERE report_id=$1 AND revoked_at IS NULL)",
        )
        .bind(&request.record_id)
        .fetch_one(&mut *connection)
        .await?;
        if active {
            return Err(stale().into());
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Revoke (`executive.report.revoke`).
// ---------------------------------------------------------------------------

pub struct PreparedRevoke {
    now: i64,
}

pub struct RevokeShareEffects<'a, C> {
    pub current: &'a AuthorizedWorkContext,
    pub clock: &'a C,
    pub share_id: &'a str,
    pub prepared: Option<PreparedRevoke>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for RevokeShareEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        lock_report(connection, request).await
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let now = self.clock.now().get();
        require_author_current(connection, self.current, "executive.report.share", now).await?;
        let access =
            report_access_on_conn(connection, self.current, &request.record_id, now).await?;
        if !access.owner {
            return Err(missing().into());
        }
        let guard: bool = sqlx::query_scalar(REPORT_OWNER_VERSION_GUARD_SQL)
            .bind(&request.record_id)
            .bind(self.current.user_id().as_str())
            .bind(access.report.version)
            .fetch_one(&mut *connection)
            .await?;
        if !guard {
            return Err(stale().into());
        }
        self.prepared = Some(PreparedRevoke { now });
        Ok(WorkflowOutput {
            version: access.report.version,
            result: CommandJson::from_serializable(&json!({"id": self.share_id}))?,
            event_scope: None,
        })
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        let prepared = self.prepared.as_ref().ok_or_else(unavailable)?;
        sqlx::query(write_stmt("runtime_stmt_11")?.sql)
            .bind(prepared.now)
            .bind(self.share_id)
            .bind(&request.record_id)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        _: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<(), Error> {
        let row = sqlx::query(SHARE_BY_ID_SQL)
            .bind(self.share_id)
            .fetch_optional(&mut *connection)
            .await?;
        if let Some(found) = row {
            let share = share_row(&found)?;
            if share.report_id == request.record_id && share.revoked_at.is_none() {
                return Err(stale().into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executive_report_save_fingerprint_order_matches_zod() {
        let input = parse_save_input(&json!({
            "filters": {},
            "definition": {"widgets": [{"metric": "invoiced-sales", "title": "Sales", "id": "w1"}], "title": "T"},
            "expectedVersion": 2,
        }))
        .unwrap();
        let dto = SaveFingerprint {
            expected_version: input.expected_version,
            definition: &input.definition,
            filters: &input.filters,
        };
        let encoded = CommandJson::from_serializable(&dto).unwrap();
        assert_eq!(
            encoded.as_str(),
            concat!(
                "{\"expectedVersion\":2,\"definition\":{\"title\":\"T\",\"description\":\"\",",
                "\"theme\":\"midnight\",\"accent\":\"violet\",\"density\":\"comfortable\",",
                "\"navigation\":\"sections\",\"widgets\":[{\"id\":\"w1\",\"title\":\"Sales\",",
                "\"metric\":\"invoiced-sales\",\"kind\":\"kpi\",\"width\":\"half\",",
                "\"section\":\"Overview\",\"description\":\"\"}]},",
                "\"filters\":{\"from\":\"2026-01-01\",\"to\":\"2026-12-31\",\"currency\":\"THB\"}}"
            )
        );
    }

    #[test]
    fn executive_report_share_fingerprint_defaults_and_null_expiry() {
        let input = parse_share_input(&json!({
            "filters": {"from": "2026-02-01", "to": "2026-03-01", "currency": "USD"},
            "expiresAt": null,
            "widgetIds": ["w1"],
            "mode": "recipient",
            "recipientId": "user-2",
        }))
        .unwrap();
        assert_eq!(input.role, "viewer");
        assert_eq!(input.expires_at, None);
        let dto = ShareFingerprint {
            recipient_id: &input.recipient_id,
            mode: &input.mode,
            role: &input.role,
            widget_ids: &input.widget_ids,
            expires_at: input.expires_at,
            filters: &input.filters,
        };
        assert_eq!(
            CommandJson::from_serializable(&dto).unwrap().as_str(),
            "{\"recipientId\":\"user-2\",\"mode\":\"recipient\",\"role\":\"viewer\",\"widgetIds\":[\"w1\"],\"expiresAt\":null,\"filters\":{\"from\":\"2026-02-01\",\"to\":\"2026-03-01\",\"currency\":\"USD\"}}"
        );
    }

    #[test]
    fn executive_report_create_defaults() {
        let input = parse_create_input(&json!({})).unwrap();
        assert_eq!(input.title, "Untitled report");
        let definition = empty_definition(&input.title).unwrap();
        assert_eq!(definition.theme, "midnight");
        assert!(definition.widgets.is_empty());
        let filters = default_filters(1_767_225_600_000).unwrap();
        assert_eq!(
            filters,
            Filters {
                from: "2026-01-01".into(),
                to: "2026-12-31".into(),
                currency: "THB".into(),
            }
        );
        assert_eq!(
            CommandJson::from_serializable(&CreateFingerprint { title: &input.title })
                .unwrap()
                .as_str(),
            "{\"title\":\"Untitled report\"}"
        );
    }

    #[test]
    fn executive_report_statement_kinds_are_registered() {
        for (kind, binds) in [
            ("executive_create_report", 6),
            ("runtime_stmt_3", 5),
            ("runtime_stmt_4", 6),
            ("runtime_stmt_5", 2),
            ("runtime_stmt_6", 13),
            ("runtime_stmt_7", 4),
            ("runtime_stmt_8", 6),
            ("runtime_stmt_9", 2),
            ("runtime_stmt_10", 2),
            ("runtime_stmt_11", 3),
        ] {
            let found = statement(kind).unwrap_or_else(|| panic!("missing {kind}"));
            assert_eq!(found.bind_count, binds, "{kind}");
            assert_eq!(found.scope, "holding", "{kind}");
        }
    }

    #[test]
    fn executive_report_catalog_gates() {
        let spec = spec_for("invoiced-sales").unwrap();
        let mut view = ExecutiveContextView {
            holding_id: "h1".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            user_id: "u1".into(),
            assignment_id: "a1".into(),
            role: "employee".into(),
            scope_kind: "holding",
            role_revision: 1,
            identity_version: 1,
            beta: false,
            permissions: vec!["finance.read".into()],
            modules: vec![],
        };
        assert!(catalog_access_available(spec, &view));
        view.branch_id = Some("b1".into());
        assert!(!catalog_access_available(spec, &view));
        view.branch_id = None;
        view.permissions.clear();
        assert!(!catalog_access_available(spec, &view));
        let hotel = spec_for("hotel-rooms").unwrap();
        view.permissions = vec!["pms.read".into()];
        view.beta = true;
        assert!(!catalog_access_available(hotel, &view));
    }

    #[test]
    fn executive_report_metric_unavailable_shape() {
        let count = metric_unavailable_value("headcount", "nope", "unavailable", "THB", 42);
        assert_eq!(count["metric"], "headcount");
        assert_eq!(count["total"], "0");
        assert_eq!(count["valueScale"], 0);
        assert!(count["currency"].is_null());
        let money = metric_unavailable_value("invoiced-sales", "nope", "failed", "USD", 42);
        assert_eq!(money["currency"], "USD");
        assert_eq!(money["valueScale"], 2);
        assert_eq!(money["status"], "failed");
    }

    #[test]
    fn executive_report_input_strictness() {
        assert!(parse_share_input(&json!({
            "recipientId": "u2", "mode": "recipient", "widgetIds": ["w1"],
            "filters": {},
        }))
        .is_err());
        assert!(parse_save_input(&json!({
            "expectedVersion": 1, "definition": {"title": "T", "widgets": []},
            "filters": {}, "extra": 1,
        }))
        .is_err());
        assert!(parse_transfer_input(&json!({
            "ownerId": "u2", "assignmentId": "a2", "expectedVersion": 1,
            "expectedShares": [{"id": "s1", "version": 1}, {"id": "s1", "version": 2}],
        }))
        .is_err());
        let transfer = parse_transfer_input(&json!({
            "ownerId": "u2", "assignmentId": "a2", "expectedVersion": 3,
            "expectedShares": [{"version": 2, "id": "s1"}],
        }))
        .unwrap();
        let dto = TransferFingerprint {
            owner_id: &transfer.owner_id,
            assignment_id: &transfer.assignment_id,
            expected_version: transfer.expected_version,
            expected_shares: &transfer.expected_shares,
        };
        assert_eq!(
            CommandJson::from_serializable(&dto).unwrap().as_str(),
            "{\"ownerId\":\"u2\",\"assignmentId\":\"a2\",\"expectedVersion\":3,\"expectedShares\":[{\"id\":\"s1\",\"version\":2}]}"
        );
    }

    #[test]
    fn executive_report_breakdowns_and_comparison() {
        assert!(metric_breakdowns("headcount").contains(&"level"));
        assert!(metric_supports_comparison("invoiced-sales"));
        assert!(!metric_supports_comparison("headcount"));
        assert_eq!(SPECS.len(), 94);
        assert_eq!(PERIOD_COMPARABLE.len(), 50);
    }
}




