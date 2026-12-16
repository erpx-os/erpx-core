//! Read-only Collaboration post facts for native Staff Work composition.
//!
//! The visibility predicate is the Social owner's current row rule: a post in
//! the caller's Company must be published, its audience must admit the user,
//! and the user must hold a current assignment matching the post's branch or
//! department placement. It opens no transaction and never writes a Social row.
//! Commercial purchase and linked business-record gates stay with composition.
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis, UserId,
};
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgConnection, Row};

/// The current published post identity and author.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadablePostFact {
    pub id: String,
    pub author_id: String,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COLLABORATION_FACT_UNAVAILABLE",
        "The current Collaboration post fact is unavailable.",
    )
}

fn notification_read_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STAFF_NOTIFICATION_READ_UNAVAILABLE",
        "The staff notification read is unavailable.",
    )
}

fn approval_queue_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COLLABORATION_APPROVAL_QUEUE_UNAVAILABLE",
        "The current Collaboration approval queue is unavailable.",
    )
}

fn home_unread_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COLLABORATION_HOME_UNREAD_UNAVAILABLE",
        "The current Collaboration Home unread count is unavailable.",
    )
}

/// Structural `sourceAccessSql()` predicate shared by the native post read and
/// the Home unread count. `$1` is the Company and `$2` is the user. `now` is
/// either a caller-supplied placeholder or the database clock expression, so
/// one owner rule serves both readers without a divergent copy.
fn social_visibility_sql(now: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM assignments a \
         WHERE a.user_id=$2 AND a.company_id=p.company_id AND a.revoked_at IS NULL \
           AND a.valid_from<={now} AND a.valid_until>{now} \
           AND ((p.branch_id IS NULL AND p.department_id IS NULL) \
             OR (p.department_id IS NOT NULL AND a.scope_kind='department' \
               AND a.scope_node_id=p.department_id) \
             OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (\
               a.scope_kind='holding' \
               OR (a.scope_kind='branch' AND a.scope_node_id=p.branch_id) \
               OR (a.scope_kind='department' AND EXISTS(SELECT 1 FROM organization_nodes n \
                 WHERE n.id=a.scope_node_id AND n.company_id=a.company_id \
                   AND n.branch_id=p.branch_id)))))) \
         AND (p.audience_kind IS NULL \
           OR p.audience_kind IN ('company','branch','department') \
           OR (p.audience_kind='participants' AND EXISTS(SELECT 1 FROM social_post_participants sp \
             WHERE sp.post_id=p.id AND sp.user_id=$2)) \
           OR (p.audience_kind='team' AND EXISTS(SELECT 1 FROM messaging_teams mt \
             JOIN messaging_team_members mm ON mm.team_id=mt.id \
             WHERE mt.id=p.audience_id AND mt.company_id=p.company_id \
               AND NOT mt.organization_managed AND mm.user_id=$2)) \
           OR (p.audience_kind='project' AND EXISTS(SELECT 1 FROM staff_projects pr \
             WHERE pr.id=p.audience_id AND pr.company_id=p.company_id \
               AND (pr.owner_user_id=$2 OR EXISTS(SELECT 1 FROM staff_project_members pm \
                 WHERE pm.project_id=pr.id AND pm.user_id=$2)))))"
    )
}

/// Audience-assignment statement for [`staff_task_post_audience_assignments`].
/// Binds in order: `$1` post, `$2` company, `$3` user, `$4` selected
/// assignment, `$5` now (epoch millis). The final clause is the PMS fence:
/// a post with any `pms_record` source admits only the selected assignment.
pub const STAFF_TASK_POST_AUDIENCE_SQL: &str = r#"
SELECT a.id
FROM social_posts p
JOIN assignments a ON a.company_id = p.company_id AND a.user_id = $3
WHERE p.id = $1 AND p.company_id = $2 AND p.state = 'published'
  AND a.revoked_at IS NULL AND a.valid_from <= $5 AND a.valid_until > $5
  AND (
    (p.branch_id IS NULL AND p.department_id IS NULL)
    OR (p.department_id IS NOT NULL AND a.scope_kind = 'department' AND a.scope_node_id = p.department_id)
    OR (p.department_id IS NULL AND p.branch_id IS NOT NULL AND (
      a.scope_kind = 'holding'
      OR (a.scope_kind = 'branch' AND a.scope_node_id = p.branch_id)
      OR (a.scope_kind = 'department' AND EXISTS (
        SELECT 1 FROM organization_nodes n
        WHERE n.id = a.scope_node_id AND n.company_id = a.company_id AND n.branch_id = p.branch_id
      ))
    ))
  )
  AND (
    p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')
    OR (p.audience_kind = 'participants' AND EXISTS (
      SELECT 1 FROM social_post_participants sp WHERE sp.post_id = p.id AND sp.user_id = a.user_id
    ))
    OR (p.audience_kind = 'team' AND EXISTS (
      SELECT 1 FROM messaging_teams mt JOIN messaging_team_members mm ON mm.team_id = mt.id
      WHERE mt.id = p.audience_id AND mt.company_id = p.company_id
        AND NOT mt.organization_managed AND mm.user_id = a.user_id
    ))
    OR (p.audience_kind = 'project' AND EXISTS (
      SELECT 1 FROM staff_projects pr WHERE pr.id = p.audience_id AND pr.company_id = p.company_id
        AND (pr.owner_user_id = a.user_id OR EXISTS (
          SELECT 1 FROM staff_project_members pm WHERE pm.project_id = pr.id AND pm.user_id = a.user_id
        ))
    ))
  )
  AND (a.id = $4 OR NOT EXISTS (
    SELECT 1 FROM social_post_sources ps WHERE ps.post_id = p.id AND ps.source_kind = 'pms_record'
  ))
ORDER BY a.id
"#;

/// Select published audience assignments for subsequent same-transaction
/// source checks. This is only the audience/placement predicate. The caller
/// must still check linked PMS and handover sources and purchased history.
pub async fn staff_task_post_audience_assignments(
    connection: &mut PgConnection,
    company: &CompanyId,
    user: &UserId,
    selected: &AssignmentId,
    post: &RecordId,
    now: TimestampMillis,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(STAFF_TASK_POST_AUDIENCE_SQL)
    .bind(post.as_str())
    .bind(company.as_str())
    .bind(user.as_str())
    .bind(selected.as_str())
    .bind(now.get())
    .fetch_all(connection)
    .await
}

/// Match the retained `readablePost`/`workSocialReadScope` visibility rule:
/// archived or moderated posts (and ids that only exist as drafts) are not
/// readable, `participants`/`team`/`project` audiences resolve on their owner
/// rows, and `branch`/`department` placement requires a current assignment with
/// matching scope. `iam_same_person`-style alias widening is not used by the
/// original post read and is not invented here.
pub async fn readable_post(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    post_id: &str,
) -> Result<Option<ReadablePostFact>, BusinessError> {
    let company = CompanyId::new(company_id)?;
    let user = UserId::new(user_id)?;
    let post = RecordId::new(post_id)?;
    let sql = format!(
        "SELECT p.id,p.author_id FROM social_posts p \
         WHERE p.id=$3 AND p.company_id=$1 AND p.state='published' \
           AND {} \
         ORDER BY p.id LIMIT 1",
        social_visibility_sql("floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
    );
    let row = sqlx::query_as::<_, (String, String)>(sqlx::AssertSqlSafe(sql))
        .bind(company.as_str())
        .bind(user.as_str())
        .bind(post.as_str())
        .fetch_optional(c)
        .await
        .map_err(|_| unavailable())?;
    Ok(row.map(|(id, author_id)| ReadablePostFact { id, author_id }))
}

/// The retained `frontUnreadHomeCount` owner read. It counts the same
/// `social_posts` audience as `readable_post`, excluding the caller's own posts,
/// rows outside the selected branch, future rows and rows at or before the
/// caller's exact `(company,user,workspace_base)` Home cursor. The count is a
/// scalar: no post rows are materialized and nothing is written.
pub async fn unread_home_count(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    branch_id: Option<&str>,
    workspace_base: &str,
    now: i64,
) -> Result<i64, BusinessError> {
    let company = CompanyId::new(company_id)?;
    let user = UserId::new(user_id)?;
    let sql = format!(
        "SELECT count(*) FROM social_posts p \
         WHERE p.company_id=$1 AND p.state='published' AND p.linked_module IS NULL \
           AND {} \
           AND ($3::text IS NULL OR p.branch_id=$3 OR p.branch_id IS NULL) \
           AND p.author_id<>$2 AND p.created_at<=$4 \
           AND p.created_at>COALESCE((SELECT read_through FROM home_read_cursors \
             WHERE company_id=$1 AND user_id=$2 AND workspace_base=$5),0)",
        social_visibility_sql("$4")
    );
    sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql))
        .bind(company.as_str())
        .bind(user.as_str())
        .bind(branch_id)
        .bind(now)
        .bind(workspace_base)
        .fetch_one(c)
        .await
        .map_err(|_| home_unread_unavailable())
}

/// TS-identical approvals queue statement behind
/// `wf_native_work_ui_approval_queue` (`staff-api.ts` approvals branch via
/// `facts.approvalQueue`): every `approval_instances` column (`a.*`) plus the
/// current step's `approver_user_id`, company-scoped, beta tenants
/// expense-only (`$2` is TS `actor.beta ? 1 : 0`), `pending`/`blocked` only,
/// oldest first, `LIMIT 250`. No dedup or kind filter beyond TS.
pub const STAFF_APPROVAL_QUEUE_SQL: &str = "SELECT a.*,s.approver_user_id FROM approval_instances a \
 LEFT JOIN approval_steps s ON s.instance_id=a.id AND s.ordinal=a.current_step \
 WHERE a.company_id=$1 AND ($2=0 OR a.record_type='expense') \
 AND a.state IN ('pending','blocked') ORDER BY a.created_at LIMIT 250";

/// Queue row keys in `a.*` plus `s.approver_user_id` column order.
pub const STAFF_APPROVAL_QUEUE_FIELDS: &[&str] = &[
    "id",
    "company_id",
    "branch_id",
    "department_id",
    "record_type",
    "record_id",
    "phase",
    "cycle",
    "requester_user_id",
    "assignee_user_id",
    "state",
    "current_step",
    "blocked_reason",
    "version",
    "created_at",
    "updated_at",
    "insertion_order",
    "approver_user_id",
];

/// One approvals queue row: `approval_instances.*` plus the current step's
/// approver. Declaration order is the TS wire order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct StaffApprovalQueueRow {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub record_type: String,
    pub record_id: String,
    pub phase: String,
    pub cycle: i64,
    pub requester_user_id: String,
    pub assignee_user_id: Option<String>,
    pub state: String,
    pub current_step: i64,
    pub blocked_reason: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub insertion_order: i64,
    pub approver_user_id: Option<String>,
}

/// TS payload: the service returns `.results` (the bare row array); the
/// router's `{data}` envelope wraps it. No context/evaluated-at fields.
pub fn staff_approval_queue_payload(rows: Vec<StaffApprovalQueueRow>) -> Value {
    serde_json::json!(rows)
}

/// The retained `approvalQueue(companyId, beta ? 1 : 0)` owner read.
/// `beta_expense_only` binds the TS `1`/`0` argument verbatim.
pub async fn staff_approval_queue(
    c: &mut PgConnection,
    company_id: &str,
    beta_expense_only: bool,
) -> Result<Vec<StaffApprovalQueueRow>, BusinessError> {
    let company = CompanyId::new(company_id)?;
    let rows = sqlx::query(STAFF_APPROVAL_QUEUE_SQL)
        .bind(company.as_str())
        .bind(if beta_expense_only { 1_i64 } else { 0_i64 })
        .fetch_all(&mut *c)
        .await
        .map_err(|_| approval_queue_unavailable())?;
    rows.into_iter()
        .map(|row| {
            Ok(StaffApprovalQueueRow {
                id: row.try_get("id")?,
                company_id: row.try_get("company_id")?,
                branch_id: row.try_get("branch_id")?,
                department_id: row.try_get("department_id")?,
                record_type: row.try_get("record_type")?,
                record_id: row.try_get("record_id")?,
                phase: row.try_get("phase")?,
                cycle: row.try_get("cycle")?,
                requester_user_id: row.try_get("requester_user_id")?,
                assignee_user_id: row.try_get("assignee_user_id")?,
                state: row.try_get("state")?,
                current_step: row.try_get("current_step")?,
                blocked_reason: row.try_get("blocked_reason")?,
                version: row.try_get("version")?,
                created_at: row.try_get("created_at")?,
                updated_at: row.try_get("updated_at")?,
                insertion_order: row.try_get("insertion_order")?,
                approver_user_id: row.try_get("approver_user_id")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(|_| approval_queue_unavailable())
}

/// Legacy staff-notification read update: the `inbox_staff_notification_read`
/// owner literal (`UPDATE staff_notifications SET read_at=? WHERE id=? AND
/// company_id=? AND user_id=?`) with `?` rendered to sqlx `$n` in order.
/// Binds are TS `[now, id, companyId, userId]`. This is the write the TS
/// `markStaffNotificationRead` runs for every id that is not a
/// native-owned Field delivery; the affected-row count is ignored, so an
/// unknown id still answers success `{id}` exactly as TS.
pub const STAFF_NOTIFICATION_READ_SQL: &str =
    "UPDATE staff_notifications SET read_at=$1 WHERE id=$2 AND company_id=$3 AND user_id=$4";

/// Native-owned check behind the TS `deliveryNativeOwned(companyId, id,
/// userId)` read: the `inbox_delivery_native_owned` owner literal with
/// `?` rendered to sqlx `$n`. Binds are TS `[id, companyId, userId]`.
/// `true` means the caller must delegate the read to the Field state
/// port instead of running [`STAFF_NOTIFICATION_READ_SQL`].
pub const STAFF_NOTIFICATION_NATIVE_OWNED_SQL: &str = "SELECT CASE WHEN e.source_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(e.source_type,e.source_id,e.company_id) THEN 1 ELSE 0 END FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE d.id=$1 AND d.company_id=$2 AND d.user_id=$3";

/// Whether `id` is a native-owned Field delivery for this user — the
/// branch condition of TS `markStaffNotificationRead`. A miss (no
/// delivery row) is `false`, so the legacy update decides.
pub async fn staff_notification_native_owned(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    id: &str,
) -> Result<bool, BusinessError> {
    let company = CompanyId::new(company_id)?;
    let user = UserId::new(user_id)?;
    let notification = RecordId::new(id)?;
    let owned: Option<i32> = sqlx::query_scalar(STAFF_NOTIFICATION_NATIVE_OWNED_SQL)
        .bind(notification.as_str())
        .bind(company.as_str())
        .bind(user.as_str())
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| notification_read_unavailable())?;
    Ok(owned == Some(1))
}

/// The legacy branch of TS `markStaffNotificationRead`: stamp `read_at`
/// on the caller's own staff notification. `now` is the caller's clock
/// in epoch milliseconds (TS `Date.now()`), bound verbatim.
pub async fn mark_staff_notification_read(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    id: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let company = CompanyId::new(company_id)?;
    let user = UserId::new(user_id)?;
    let notification = RecordId::new(id)?;
    sqlx::query(STAFF_NOTIFICATION_READ_SQL)
        .bind(now)
        .bind(notification.as_str())
        .bind(company.as_str())
        .bind(user.as_str())
        .execute(&mut *c)
        .await
        .map_err(|_| notification_read_unavailable())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> StaffApprovalQueueRow {
        StaffApprovalQueueRow {
            id: "inst-1".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: Some("dept-1".into()),
            record_type: "legal".into(),
            record_id: "rec-1".into(),
            phase: "request".into(),
            cycle: 1,
            requester_user_id: "user-1".into(),
            assignee_user_id: None,
            state: "pending".into(),
            current_step: 0,
            blocked_reason: None,
            version: 2,
            created_at: 10,
            updated_at: 20,
            insertion_order: 7,
            approver_user_id: None,
        }
    }

    #[test]
    fn queue_sql_is_the_ts_statement_verbatim() {
        assert_eq!(
            STAFF_APPROVAL_QUEUE_SQL,
            "SELECT a.*,s.approver_user_id FROM approval_instances a \
             LEFT JOIN approval_steps s ON s.instance_id=a.id AND s.ordinal=a.current_step \
             WHERE a.company_id=$1 AND ($2=0 OR a.record_type='expense') \
             AND a.state IN ('pending','blocked') ORDER BY a.created_at LIMIT 250"
        );
        assert_eq!(STAFF_APPROVAL_QUEUE_FIELDS.len(), 18);
        assert_eq!(STAFF_APPROVAL_QUEUE_FIELDS[17], "approver_user_id");
    }

    #[test]
    fn queue_payload_is_the_bare_row_array_in_ts_shape() {
        let value = staff_approval_queue_payload(vec![row()]);
        assert!(value.is_array());
        assert_eq!(value[0]["id"], "inst-1");
        assert_eq!(value[0]["record_type"], "legal");
        assert_eq!(value[0]["insertion_order"], 7);
        assert_eq!(value[0]["approver_user_id"], Value::Null);
        assert_eq!(value[0]["branch_id"], Value::Null);
        assert_eq!(value[0]["department_id"], "dept-1");
        let mut keys: Vec<&str> = value[0]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        let mut fields: Vec<&str> = STAFF_APPROVAL_QUEUE_FIELDS.to_vec();
        fields.sort_unstable();
        assert_eq!(keys, fields);
    }

    #[test]
    fn staff_task_audience_sql_pins_pms_fence_and_current_assignment_window() {
        // Published, same-Company post only; candidates are the user's own
        // current (unrevoked, in-window) assignments in stable id order.
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("p.state = 'published'"));
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("p.id = $1"));
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("p.company_id = $2"));
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("a.user_id = $3"));
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("a.revoked_at IS NULL"));
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("a.valid_from <= $5 AND a.valid_until > $5"));
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("ORDER BY a.id"));
        // The PMS fence: a post with any pms_record source admits only the
        // selected assignment ($4); every other post admits any candidate.
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains(
            "AND (a.id = $4 OR NOT EXISTS (\n    SELECT 1 FROM social_post_sources ps WHERE ps.post_id = p.id AND ps.source_kind = 'pms_record'\n  ))"
        ));
        // Audience kinds resolve on their owner rows, keyed by the candidate
        // assignment's user (a.user_id), never a bare $3 for participants.
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("sp.user_id = a.user_id"));
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("mm.user_id = a.user_id"));
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("NOT mt.organization_managed"));
        // Branch/department placement resolves on the candidate scope.
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains(
            "p.department_id IS NOT NULL AND a.scope_kind = 'department' AND a.scope_node_id = p.department_id"
        ));
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("a.scope_kind = 'holding'"));
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains(
            "a.scope_kind = 'branch' AND a.scope_node_id = p.branch_id"
        ));
        // Open audiences admit any placement-valid candidate; project
        // audiences resolve on the owner or a member row.
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains(
            "p.audience_kind IS NULL OR p.audience_kind IN ('company','branch','department')"
        ));
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("pr.owner_user_id = a.user_id"));
        assert!(STAFF_TASK_POST_AUDIENCE_SQL.contains("pm.user_id = a.user_id"));
    }

    #[test]
    fn notification_read_sql_is_the_ts_owner_literal_with_dollar_binds() {
        assert_eq!(
            STAFF_NOTIFICATION_READ_SQL,
            "UPDATE staff_notifications SET read_at=$1 WHERE id=$2 AND company_id=$3 AND user_id=$4"
        );
        assert_eq!(
            STAFF_NOTIFICATION_NATIVE_OWNED_SQL,
            "SELECT CASE WHEN e.source_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(e.source_type,e.source_id,e.company_id) THEN 1 ELSE 0 END FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE d.id=$1 AND d.company_id=$2 AND d.user_id=$3"
        );
    }
}
