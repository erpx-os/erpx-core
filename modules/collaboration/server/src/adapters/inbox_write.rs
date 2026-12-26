//! Postgres execution for the native Inbox write commands.
//!
//! The only layer that owns inbox SQL text or touches the caller's
//! (`inbox_event_insert`, `inbox_delivery_insert`, `inbox_delivery_state`,
//! `inbox_staff_notification_read`, `inbox_notice_insert`,
//! `inbox_notice_target_insert`, `inbox_event_by_key`,
//! `inbox_notice_exists`, `inbox_recent_notice_count`, `inbox_candidate`,
//! `inbox_delivery_native_owned`), with `?` rendered to sqlx `$n` in
//! order; each statement is a named const below so its exact bytes can be
//! pinned. Calendar visibility mirrors the retained work-projection read
//! registry literals (`SELECT id,version ...` for the appointment and the
//! `UNION ALL` attendee/creator probe for the recipient). The
//! identity/organization audience statements stay composition delegates
//! and fail closed when no delegate is supplied, exactly as the retained
//! cross-owner ports do.

use crate::adapters::command_ledger::{self, LedgerRows};
use crate::application::inbox_write::{
    CandidateFacts, CommitNotice, InboxWriteError, InboxWriteFuture, InboxWriteRepository,
    InsertEvent, InsertNotice,
};
use crate::domain::inbox_write::{AudienceNode, InboxActor, NoticeReceipt};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};
use std::sync::Arc;

type Error = InboxWriteError;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "INBOX_WRITE_UNAVAILABLE",
        "The native Inbox write is unavailable.",
    )
    .into()
}

fn pinned_assignment(actor: &InboxActor) -> Option<&str> {
    if actor.assignment_id.is_empty() {
        None
    } else {
        Some(actor.assignment_id.as_str())
    }
}

fn audience_unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "INBOX_AUDIENCE_PORT_UNAVAILABLE",
        "This notice audience requires its owning workspace.",
    )
    .into()
}

/// Retained `inbox_recent_notice_count`: the `::int n` count the retained
/// application compares against the hourly limit of 20.
const RECENT_NOTICE_COUNT_SQL: &str = "SELECT count(*)::int n FROM inbox_notices WHERE company_id=$1 AND sender_user_id=$2 AND created_at>$3";

const INSERT_NOTICE_SQL: &str = "INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at) SELECT $1,$2,$3,$4,$5,$6::jsonb,$7,$8 WHERE EXISTS(SELECT 1 FROM assignments a WHERE ($9::text IS NULL OR a.id=$9) AND a.user_id=$3 AND a.company_id=$2 AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active'))";

/// Retained `inbox_event_insert`. The notice publish binds its retained
/// constants (`source_type='notice'`, version 1, `category='notice'`) in
/// the planner's placeholder positions.
const INSERT_EVENT_SQL: &str = "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(company_id,event_key) DO NOTHING";

/// Retained `inbox_event_by_key`.
const EVENT_BY_KEY_SQL: &str = "SELECT id FROM inbox_events WHERE company_id=$1 AND event_key=$2";

/// Retained `inbox_delivery_insert`.
const INSERT_DELIVERY_SQL: &str = "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(event_id,user_id) DO NOTHING";

/// Retained `inbox_notice_target_insert`.
const INSERT_TARGET_SQL: &str =
    "INSERT INTO inbox_notice_targets(notice_id,company_id,user_id) VALUES($1,$2,$3)";

const CANDIDATE_SQL: &str = "SELECT d.*,e.source_type,e.source_id,e.source_version,e.category,e.preview FROM inbox_deliveries d\n    JOIN inbox_events e ON e.id=d.event_id WHERE d.id=$1 AND d.company_id=$2 AND d.user_id=$3 AND EXISTS(SELECT 1 FROM assignments a WHERE a.id=$4 AND a.user_id=$3 AND a.company_id=$2 AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active'))";

const DELIVERY_NATIVE_OWNED_SQL: &str = "SELECT e.source_type,CASE WHEN e.source_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(e.source_type,e.source_id,e.company_id) THEN 1 ELSE 0 END native_owned FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE d.id=$1 AND d.company_id=$2 AND d.user_id=$3 AND EXISTS(SELECT 1 FROM assignments a WHERE a.id=$4 AND a.user_id=$3 AND a.company_id=$2 AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active'))";

/// Retained `inbox_notice_exists`.
const NOTICE_EXISTS_SQL: &str = "SELECT id FROM inbox_notices WHERE id=$1 AND company_id=$2";

/// Retained `wp_rd_collaboration_calendar_appointment` read.
const CALENDAR_APPOINTMENT_SQL: &str =
    "SELECT id,version FROM calendar_appointments WHERE id=$1 AND company_id=$2";

/// Retained `wp_rd_collaboration_calendar_recipient` read: an attendee
/// row, or the appointment row itself when the actor created it.
const CALENDAR_RECIPIENT_SQL: &str = "SELECT 1 FROM calendar_attendees WHERE appointment_id=$1 AND company_id=$2 AND user_id=$3\n        UNION ALL SELECT 1 FROM calendar_appointments WHERE id=$4 AND company_id=$5 AND created_by=$6 LIMIT 1";

const DELIVERY_STATE_SQL: &str = "UPDATE inbox_deliveries SET read_at=$1,archived_at=$2 WHERE id=$3 AND company_id=$4 AND user_id=$5 AND EXISTS(SELECT 1 FROM assignments a WHERE a.id=$6 AND a.user_id=$5 AND a.company_id=$4 AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active'))";

const STAFF_NOTIFICATION_READ_SQL: &str =
    "UPDATE staff_notifications SET read_at=$1 WHERE id=$2 AND company_id=$3 AND user_id=$4 AND EXISTS(SELECT 1 FROM assignments a WHERE a.id=$5 AND a.user_id=$4 AND a.company_id=$3 AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active'))";

/// Identity/organization audience delegate, supplied by composition over
/// the retained native control-read plans (`pc_role_allows_query`,
/// `pc_inbox_audience_recipients`, `pc_active_recipients_json`) and the
/// organization node read. The owner never copies those statements.
pub trait InboxAudienceDelegate: Send + Sync {
    fn broadcast_permission<'a>(
        &'a self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
    ) -> InboxWriteFuture<'a, bool>;

    fn audience_node<'a>(
        &'a self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        id: &'a str,
    ) -> InboxWriteFuture<'a, Option<AudienceNode>>;

    fn audience_recipients<'a>(
        &'a self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        kind: &'static str,
        id: &'a str,
        now: i64,
    ) -> InboxWriteFuture<'a, Vec<String>>;

    fn active_recipients<'a>(
        &'a self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        ids: &'a [String],
        now: i64,
    ) -> InboxWriteFuture<'a, Vec<String>>;
}

/// Fail-closed delegate used when composition has not supplied the
/// identity/organization audience ports.
pub struct UnavailableInboxAudience;

impl InboxAudienceDelegate for UnavailableInboxAudience {
    fn broadcast_permission<'a>(
        &'a self,
        _connection: Option<&'a mut PgConnection>,
        _actor: &'a InboxActor,
    ) -> InboxWriteFuture<'a, bool> {
        Box::pin(async move { Err(audience_unavailable()) })
    }

    fn audience_node<'a>(
        &'a self,
        _connection: Option<&'a mut PgConnection>,
        _actor: &'a InboxActor,
        _id: &'a str,
    ) -> InboxWriteFuture<'a, Option<AudienceNode>> {
        Box::pin(async move { Err(audience_unavailable()) })
    }

    fn audience_recipients<'a>(
        &'a self,
        _connection: Option<&'a mut PgConnection>,
        _actor: &'a InboxActor,
        _kind: &'static str,
        _id: &'a str,
        _now: i64,
    ) -> InboxWriteFuture<'a, Vec<String>> {
        Box::pin(async move { Err(audience_unavailable()) })
    }

    fn active_recipients<'a>(
        &'a self,
        _connection: Option<&'a mut PgConnection>,
        _actor: &'a InboxActor,
        _ids: &'a [String],
        _now: i64,
    ) -> InboxWriteFuture<'a, Vec<String>> {
        Box::pin(async move { Err(audience_unavailable()) })
    }
}

/// Postgres-backed Inbox write repository on the caller's serializable
/// unit. Composition supplies the audience delegate; visibility and
/// field-state ports stay with the composition backend that opens the
/// unit, mirroring the retained adapter split.
pub struct PgInboxWriteRepository {
    audience: Arc<dyn InboxAudienceDelegate>,
}

impl PgInboxWriteRepository {
    pub fn new(audience: Arc<dyn InboxAudienceDelegate>) -> Self {
        Self { audience }
    }

    pub fn without_audience() -> Self {
        Self {
            audience: Arc::new(UnavailableInboxAudience),
        }
    }
}

impl Default for PgInboxWriteRepository {
    fn default() -> Self {
        Self::without_audience()
    }
}

impl InboxWriteRepository for PgInboxWriteRepository {
    fn replay<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        fingerprint: &'a str,
    ) -> InboxWriteFuture<'a, Option<NoticeReceipt>> {
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            let value = command_ledger::replay(
                connection,
                key,
                operation,
                &actor.user_id,
                record_id,
                fingerprint,
                &actor.company_id,
            )
            .await?;
            match value {
                None => Ok(None),
                Some(value) => {
                    let receipt: NoticeReceipt = serde_json::from_value(value)
                        .map_err(|_| unavailable())?;
                    Ok(Some(receipt))
                }
            }
        })
    }

    fn commit_notice<'a>(
        &'a mut self,
        commit: CommitNotice<'a>,
    ) -> InboxWriteFuture<'a, ()> {
        let CommitNotice {
            connection,
            actor,
            key,
            operation,
            fingerprint,
            result,
            now,
        } = commit;
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            let value = serde_json::to_value(result).map_err(|_| unavailable())?;
            command_ledger::write_ledger(
                connection,
                LedgerRows {
                    key,
                    operation,
                    actor: &actor.user_id,
                    company: &actor.company_id,
                    assignment: &actor.assignment_id,
                    record_id: &result.id,
                    record_version: 1,
                    fingerprint,
                    result: &value,
                    record_type: "inbox_notice",
                    purpose: "Send notice",
                    event_type: "inbox.notice.sent",
                    now,
                },
            )
            .await?;
            Ok(())
        })
    }

    fn broadcast_permission<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
    ) -> InboxWriteFuture<'a, bool> {
        self.audience.broadcast_permission(connection, actor)
    }

    fn audience_node<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        id: &'a str,
    ) -> InboxWriteFuture<'a, Option<AudienceNode>> {
        self.audience.audience_node(connection, actor, id)
    }

    fn recent_notice_count<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        after: i64,
    ) -> InboxWriteFuture<'a, i64> {
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            // Retained `SELECT count(*)::int n ...`: exactly one row.
            let count: i32 = sqlx::query_scalar(RECENT_NOTICE_COUNT_SQL)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(after)
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(i64::from(count))
        })
    }

    fn audience_recipients<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        kind: &'static str,
        id: &'a str,
        now: i64,
    ) -> InboxWriteFuture<'a, Vec<String>> {
        self.audience
            .audience_recipients(connection, actor, kind, id, now)
    }

    fn active_recipients<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        ids: &'a [String],
        now: i64,
    ) -> InboxWriteFuture<'a, Vec<String>> {
        self.audience.active_recipients(connection, actor, ids, now)
    }

    fn insert_notice<'a>(
        &'a mut self,
        insert: InsertNotice<'a>,
    ) -> InboxWriteFuture<'a, ()> {
        let InsertNotice {
            connection,
            notice_id,
            actor,
            title,
            body,
            audience_json,
            recipient_count,
            now,
        } = insert;
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            let inserted = sqlx::query(INSERT_NOTICE_SQL)
                .bind(notice_id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(title)
                .bind(body)
                .bind(audience_json)
                .bind(recipient_count)
                .bind(now)
                .bind(pinned_assignment(actor))
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            if inserted.rows_affected() != 1 {
                return Err(unavailable());
            }
            Ok(())
        })
    }

    fn insert_event<'a>(
        &'a mut self,
        insert: InsertEvent<'a>,
    ) -> InboxWriteFuture<'a, ()> {
        let InsertEvent {
            connection,
            event_id,
            actor,
            key,
            source_id,
            preview,
            now,
        } = insert;
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            sqlx::query(INSERT_EVENT_SQL)
                .bind(event_id)
                .bind(&actor.company_id)
                .bind(key)
                .bind("notice")
                .bind(source_id)
                .bind(1_i64)
                .bind(&actor.user_id)
                .bind("notice")
                .bind(preview)
                .bind(now)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn event_id_by_key<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        key: &'a str,
    ) -> InboxWriteFuture<'a, Option<String>> {
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            let id: Option<String> = sqlx::query_scalar(EVENT_BY_KEY_SQL)
                .bind(&actor.company_id)
                .bind(key)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(id)
        })
    }

    fn insert_delivery<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        delivery_id: &'a str,
        event_id: &'a str,
        actor: &'a InboxActor,
        user_id: &'a str,
        now: i64,
    ) -> InboxWriteFuture<'a, ()> {
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            sqlx::query(INSERT_DELIVERY_SQL)
                .bind(delivery_id)
                .bind(event_id)
                .bind(&actor.company_id)
                .bind(user_id)
                .bind(now)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn insert_target<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        notice_id: &'a str,
        actor: &'a InboxActor,
        user_id: &'a str,
    ) -> InboxWriteFuture<'a, ()> {
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            sqlx::query(INSERT_TARGET_SQL)
                .bind(notice_id)
                .bind(&actor.company_id)
                .bind(user_id)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn candidate<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        id: &'a str,
    ) -> InboxWriteFuture<'a, Option<CandidateFacts>> {
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            let row = sqlx::query(CANDIDATE_SQL)
                .bind(id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(&actor.assignment_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            match row {
                None => Ok(None),
                Some(row) => Ok(Some(CandidateFacts {
                    id: row.try_get("id").map_err(|_| unavailable())?,
                    event_id: row.try_get("event_id").map_err(|_| unavailable())?,
                    read_at: row.try_get("read_at").map_err(|_| unavailable())?,
                    archived_at: row.try_get("archived_at").map_err(|_| unavailable())?,
                    source_type: row.try_get("source_type").map_err(|_| unavailable())?,
                    source_id: row.try_get("source_id").map_err(|_| unavailable())?,
                })),
            }
        })
    }

    fn delivery_native_owned<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        id: &'a str,
    ) -> InboxWriteFuture<'a, bool> {
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            let row = sqlx::query(DELIVERY_NATIVE_OWNED_SQL)
                .bind(id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(&actor.assignment_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            match row {
                None => Ok(false),
                Some(row) => {
                    let owned: i32 = row.try_get("native_owned").map_err(|_| unavailable())?;
                    Ok(owned == 1)
                }
            }
        })
    }

    fn notice_exists<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        source_id: &'a str,
    ) -> InboxWriteFuture<'a, bool> {
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            let hit: Option<String> = sqlx::query_scalar(NOTICE_EXISTS_SQL)
                .bind(source_id)
                .bind(&actor.company_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(hit.is_some())
        })
    }

    fn calendar_appointment_exists<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        source_id: &'a str,
    ) -> InboxWriteFuture<'a, bool> {
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            let hit: Option<String> = sqlx::query_scalar(CALENDAR_APPOINTMENT_SQL)
                .bind(source_id)
                .bind(&actor.company_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(hit.is_some())
        })
    }

    fn calendar_recipient_exists<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        source_id: &'a str,
    ) -> InboxWriteFuture<'a, bool> {
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            let hit: Option<i32> = sqlx::query_scalar(CALENDAR_RECIPIENT_SQL)
                .bind(source_id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(source_id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(hit.is_some())
        })
    }

    fn change_delivery_state<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        id: &'a str,
        read_at: Option<i64>,
        archived_at: Option<i64>,
    ) -> InboxWriteFuture<'a, ()> {
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            sqlx::query(DELIVERY_STATE_SQL)
                .bind(read_at)
                .bind(archived_at)
                .bind(id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(&actor.assignment_id)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn change_legacy_state<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        id: &'a str,
        read_at: Option<i64>,
    ) -> InboxWriteFuture<'a, ()> {
        Box::pin(async move {
            let connection = connection.ok_or_else(unavailable)?;
            sqlx::query(STAFF_NOTIFICATION_READ_SQL)
                .bind(read_at)
                .bind(id)
                .bind(&actor.company_id)
                .bind(&actor.user_id)
                .bind(&actor.assignment_id)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;

    fn business(error: Error) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            other => panic!("expected business error, got {other:?}"),
        }
    }

    fn assert_unavailable(error: Error) {
        let error = business(error);
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "INBOX_WRITE_UNAVAILABLE");
        assert_eq!(error.message, "The native Inbox write is unavailable.");
    }

    fn assert_audience_unavailable(error: Error) {
        let error = business(error);
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "INBOX_AUDIENCE_PORT_UNAVAILABLE");
        assert_eq!(
            error.message,
            "This notice audience requires its owning workspace."
        );
    }

    fn actor() -> InboxActor {
        InboxActor {
            company_id: "c-1".into(),
            user_id: "u-1".into(),
            role: "manager".into(),
            branch_id: None,
            department_id: None,
            can_broadcast: true,
            assignment_id: "a-1".into(),
        }
    }

    #[test]
    fn pinned_assignment_keeps_explicit_pins_and_unpins_empty_actors() {
        let mut unpinned = actor();
        assert_eq!(pinned_assignment(&unpinned), Some("a-1"));
        unpinned.assignment_id = String::new();
        assert_eq!(pinned_assignment(&unpinned), None);
    }

    #[test]
    fn audience_kind_labels_match_the_retained_vocabulary() {
        use crate::domain::inbox_write::AudienceKind;
        assert_eq!(AudienceKind::Company.as_str(), "company");
        assert_eq!(AudienceKind::Branch.as_str(), "branch");
        assert_eq!(AudienceKind::Department.as_str(), "department");
    }

    #[test]
    fn sql_constants_match_the_retained_owner_literals_byte_for_byte() {
        // `notification_statement.rs` inbox kinds, with `?` rendered to
        // sqlx `$n` in bind order.
        assert_eq!(
            RECENT_NOTICE_COUNT_SQL,
            "SELECT count(*)::int n FROM inbox_notices WHERE company_id=$1 AND sender_user_id=$2 AND created_at>$3"
        );
        assert_eq!(
            INSERT_NOTICE_SQL,
            "INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at) SELECT $1,$2,$3,$4,$5,$6::jsonb,$7,$8 WHERE EXISTS(SELECT 1 FROM assignments a WHERE ($9::text IS NULL OR a.id=$9) AND a.user_id=$3 AND a.company_id=$2 AND a.revoked_at IS NULL AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active'))"
        );
        assert_eq!(
            INSERT_EVENT_SQL,
            "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(company_id,event_key) DO NOTHING"
        );
        assert_eq!(
            EVENT_BY_KEY_SQL,
            "SELECT id FROM inbox_events WHERE company_id=$1 AND event_key=$2"
        );
        assert_eq!(
            INSERT_DELIVERY_SQL,
            "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(event_id,user_id) DO NOTHING"
        );
        assert_eq!(
            INSERT_TARGET_SQL,
            "INSERT INTO inbox_notice_targets(notice_id,company_id,user_id) VALUES($1,$2,$3)"
        );
        assert!(CANDIDATE_SQL.starts_with(
            "SELECT d.*,e.source_type,e.source_id,e.source_version,e.category,e.preview FROM inbox_deliveries d\n    JOIN inbox_events e ON e.id=d.event_id WHERE d.id=$1 AND d.company_id=$2 AND d.user_id=$3 AND EXISTS(SELECT 1 FROM assignments a WHERE a.id=$4"
        ));
        assert!(DELIVERY_NATIVE_OWNED_SQL.starts_with(
            "SELECT e.source_type,CASE WHEN e.source_type IN('field_service_order','operational_exception','collaboration_action','support_ticket','stock_count','invoice','journal') AND erpx_field_push_source(e.source_type,e.source_id,e.company_id) THEN 1 ELSE 0 END native_owned FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id WHERE d.id=$1 AND d.company_id=$2 AND d.user_id=$3 AND EXISTS(SELECT 1 FROM assignments a WHERE a.id=$4"
        ));
        assert_eq!(
            NOTICE_EXISTS_SQL,
            "SELECT id FROM inbox_notices WHERE id=$1 AND company_id=$2"
        );
        assert!(DELIVERY_STATE_SQL.starts_with(
            "UPDATE inbox_deliveries SET read_at=$1,archived_at=$2 WHERE id=$3 AND company_id=$4 AND user_id=$5 AND EXISTS(SELECT 1 FROM assignments a WHERE a.id=$6"
        ));
        assert!(STAFF_NOTIFICATION_READ_SQL.starts_with(
            "UPDATE staff_notifications SET read_at=$1 WHERE id=$2 AND company_id=$3 AND user_id=$4 AND EXISTS(SELECT 1 FROM assignments a WHERE a.id=$5"
        ));
        // Work-projection native read registry calendar literals.
        assert_eq!(
            CALENDAR_APPOINTMENT_SQL,
            "SELECT id,version FROM calendar_appointments WHERE id=$1 AND company_id=$2"
        );
        assert_eq!(
            CALENDAR_RECIPIENT_SQL,
            "SELECT 1 FROM calendar_attendees WHERE appointment_id=$1 AND company_id=$2 AND user_id=$3\n        UNION ALL SELECT 1 FROM calendar_appointments WHERE id=$4 AND company_id=$5 AND created_by=$6 LIMIT 1"
        );
    }

    #[test]
    fn state_change_sql_requires_a_current_assignment_and_active_role() {
        for sql in [
            CANDIDATE_SQL,
            DELIVERY_NATIVE_OWNED_SQL,
            DELIVERY_STATE_SQL,
            STAFF_NOTIFICATION_READ_SQL,
            INSERT_NOTICE_SQL,
        ] {
            assert!(sql.contains("a.revoked_at IS NULL"), "{sql}");
            assert!(sql.contains("iam_assignment_active(a.id,"), "{sql}");
            assert!(sql.contains("r.id=a.role"), "{sql}");
            assert!(sql.contains("r.status='active'"), "{sql}");
            assert!(sql.contains("AND a.user_id="), "{sql}");
            assert!(sql.contains("AND a.company_id="), "{sql}");
        }
        assert!(INSERT_NOTICE_SQL.contains("($9::text IS NULL OR a.id=$9)"));
        assert!(CANDIDATE_SQL.contains("d.user_id=$3"));
        assert!(DELIVERY_STATE_SQL.contains("user_id=$5"));
        assert!(STAFF_NOTIFICATION_READ_SQL.contains("user_id=$4"));
    }

    #[test]
    fn fail_closed_errors_keep_their_exact_shapes() {
        assert_unavailable(unavailable());
        assert_audience_unavailable(audience_unavailable());
    }

    #[tokio::test]
    async fn unavailable_audience_delegate_fails_closed_without_a_connection() {
        let actor = actor();
        let mut repository = PgInboxWriteRepository::without_audience();
        assert_audience_unavailable(
            repository
                .broadcast_permission(None, &actor)
                .await
                .unwrap_err(),
        );
        assert_audience_unavailable(
            repository
                .audience_node(None, &actor, "node-1")
                .await
                .unwrap_err(),
        );
        assert_audience_unavailable(
            repository
                .audience_recipients(None, &actor, "company", "c-1", 0)
                .await
                .unwrap_err(),
        );
        assert_audience_unavailable(
            repository
                .active_recipients(None, &actor, &["u-2".to_owned()], 0)
                .await
                .unwrap_err(),
        );
        // The default repository carries the same fail-closed delegate.
        let mut default_repository = PgInboxWriteRepository::default();
        assert_audience_unavailable(
            default_repository
                .broadcast_permission(None, &actor)
                .await
                .unwrap_err(),
        );
    }

    #[tokio::test]
    async fn connection_statements_fail_closed_without_a_connection() {
        let actor = actor();
        let mut repository = PgInboxWriteRepository::without_audience();
        assert_unavailable(
            repository
                .recent_notice_count(None, &actor, 0)
                .await
                .unwrap_err(),
        );
        assert_unavailable(
            repository
                .insert_notice(InsertNotice {
                    connection: None,
                    notice_id: "notice-k",
                    actor: &actor,
                    title: "t",
                    body: "b",
                    audience_json: "{}",
                    recipient_count: 1,
                    now: 0,
                })
                .await
                .unwrap_err(),
        );
        assert_unavailable(
            repository
                .insert_event(InsertEvent {
                    connection: None,
                    event_id: "e-1",
                    actor: &actor,
                    key: "notice:notice-k",
                    source_id: "notice-k",
                    preview: "preview",
                    now: 0,
                })
                .await
                .unwrap_err(),
        );
        assert_unavailable(
            repository
                .event_id_by_key(None, &actor, "notice:notice-k")
                .await
                .unwrap_err(),
        );
        assert_unavailable(
            repository
                .insert_delivery(None, "d-1", "e-1", &actor, "u-2", 0)
                .await
                .unwrap_err(),
        );
        assert_unavailable(
            repository
                .insert_target(None, "notice-k", &actor, "u-2")
                .await
                .unwrap_err(),
        );
        assert_unavailable(repository.candidate(None, &actor, "d-1").await.unwrap_err());
        assert_unavailable(
            repository
                .delivery_native_owned(None, &actor, "d-1")
                .await
                .unwrap_err(),
        );
        assert_unavailable(
            repository
                .notice_exists(None, &actor, "notice-k")
                .await
                .unwrap_err(),
        );
        assert_unavailable(
            repository
                .calendar_appointment_exists(None, &actor, "a-1")
                .await
                .unwrap_err(),
        );
        assert_unavailable(
            repository
                .calendar_recipient_exists(None, &actor, "a-1")
                .await
                .unwrap_err(),
        );
        assert_unavailable(
            repository
                .change_delivery_state(None, &actor, "d-1", Some(1), None)
                .await
                .unwrap_err(),
        );
        assert_unavailable(
            repository
                .change_legacy_state(None, &actor, "d-1", Some(1))
                .await
                .unwrap_err(),
        );
        assert_unavailable(
            repository
                .replay(
                    None,
                    &actor,
                    "key-1",
                    "inbox.notice.send",
                    "notice-key-1",
                    "fp",
                )
                .await
                .unwrap_err(),
        );
        let receipt = NoticeReceipt {
            id: "notice-key-1".into(),
            recipient_count: 1,
        };
        assert_unavailable(
            repository
                .commit_notice(CommitNotice {
                    connection: None,
                    actor: &actor,
                    key: "key-1",
                    operation: "inbox.notice.send",
                    fingerprint: "fp",
                    result: &receipt,
                    now: 0,
                })
                .await
                .unwrap_err(),
        );
    }
}
