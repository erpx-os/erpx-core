//! Private Messaging source witness for a Files attachment link.
use erpx_organization_server::public::organization_nodes::messaging_room_organization_sql;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, RecordId, UserId};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

/// Exact PostgreSQL image for equality checks inside the owning read unit.
#[derive(Eq, PartialEq)]
pub struct MessagingAttachmentSource(String);

/// Freeze Messaging-owned relations before any data snapshot. The enclosing
/// Files transaction adds the common authority, release and purchase fences.
pub async fn lock_messaging_attachment_owner_sources(
    connection: &mut PgConnection,
) -> Result<(), PgTransactionError<BusinessError>> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("MESSAGING_TRANSACTION_REQUIRED").into());
    }
    sqlx::query(
        "LOCK TABLE messaging_teams,messaging_team_members,messaging_rooms,messaging_room_members,\
         messaging_messages,messaging_reads,messaging_files IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    )
    .execute(connection)
    .await
    .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(())
}

/// Check the original file audience in the same source-leased transaction.
/// Organization channels use the Organization policy exclusively. The caller
/// separately checks the selected account and Messaging purchase.
pub async fn may_read_messaging_attachment_room(
    connection: &mut PgConnection,
    company: &CompanyId,
    room: &RecordId,
    user: &UserId,
) -> Result<bool, sqlx::Error> {
    let organization = messaging_room_organization_sql("r", "$3");
    sqlx::query_scalar(AssertSqlSafe(format!(
        "SELECT EXISTS(
           SELECT 1 FROM messaging_rooms r WHERE r.company_id=$1 AND r.id=$2
             AND EXISTS(
               SELECT 1 FROM assignments a
               WHERE a.company_id=r.company_id AND a.user_id=$3 AND a.revoked_at IS NULL
                 AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
                 AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
             )
             AND (
               (r.organization_node_id IS NULL AND (
                 (r.kind IN ('direct','group') AND EXISTS(
                   SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=$3
                 ))
                 OR (r.kind='channel' AND EXISTS(
                   SELECT 1 FROM messaging_team_members t WHERE t.team_id=r.team_id AND t.user_id=$3
                 ) AND (NOT r.private OR EXISTS(
                   SELECT 1 FROM messaging_room_members m WHERE m.room_id=r.id AND m.user_id=$3
                 )))
               ))
               OR (r.organization_node_id IS NOT NULL AND {organization})
             )
         )"
    )))
    .bind(company.as_str())
    .bind(room.as_str())
    .bind(user.as_str())
    .fetch_one(connection)
    .await
}

/// Observe the current Company room and the Messaging evidence for this link.
/// The caller acquires the owner source leases before its first snapshot and
/// separately verifies account, room membership, and purchase authority.
pub async fn read_messaging_attachment_source(
    connection: &mut PgConnection,
    company: &CompanyId,
    room: &RecordId,
    link: &RecordId,
) -> Result<Option<MessagingAttachmentSource>, sqlx::Error> {
    let image = sqlx::query_scalar(
        r#"
SELECT jsonb_build_object(
    'room', to_jsonb(r),
    'members', (
        SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id)
        FROM messaging_room_members m WHERE m.room_id=r.id
    ),
    'team', (
        SELECT to_jsonb(t) FROM messaging_teams t WHERE t.id=r.team_id AND t.company_id=r.company_id
    ),
    'teamMembers', (
        SELECT jsonb_agg(to_jsonb(m) ORDER BY m.user_id)
        FROM messaging_team_members m WHERE m.team_id=r.team_id
    ),
    'file', (
        SELECT jsonb_agg(
            jsonb_build_object(
                'file', to_jsonb(f),
                'message', (
                    SELECT to_jsonb(msg) FROM messaging_messages msg
                    WHERE msg.id=f.message_id AND msg.room_id=r.id
                )
            )
            ORDER BY f.id
        )
        FROM messaging_files f WHERE f.room_id=r.id AND f.attachment_link_id=$1
    )
)::text AS image
FROM messaging_rooms r WHERE r.id=$2 AND r.company_id=$3
"#,
    )
    .bind(link.as_str())
    .bind(room.as_str())
    .bind(company.as_str())
    .fetch_optional(connection)
    .await?;
    Ok(image.map(MessagingAttachmentSource))
}
