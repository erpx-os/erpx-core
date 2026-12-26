//! Application use cases for the native Inbox write commands.
//!
//! Mirrors the retained `sendPreparedNotice` and `changeInboxState`
//! sequencing (native `send_notice` / `change_inbox_state` below)
//! statement for statement: ledger replay first, then broadcast
//! permission/scope, the hourly rate limit, audience resolution,
//! active-recipient validation, the notice/event/delivery/target
//! writes and the ledger commit; and for state changes, the
//! native-owned field branch, candidate visibility resolution, the
//! timestamp projection and the delivery (+ legacy) updates. The caller
//! owns the serializable transaction; repositories execute owner SQL on
//! it and never commit.

use crate::adapters::command_ledger::fingerprint;
use crate::domain::inbox_write::{
    Audience, AudienceNode, InboxActor, InboxStateInput, InboxStateReceipt, NoticeInput,
    NoticeReceipt, STAFF_NOTIFICATION_SOURCE_TYPES, broadcast_scope_allowed, field_required,
    item_not_found, normalize_recipients, notice_preview, project_timestamps,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type InboxWriteError = PgTransactionError<BusinessError>;
pub type InboxWriteResult<T> = Result<T, InboxWriteError>;
pub type InboxWriteFuture<'a, T> = Pin<Box<dyn Future<Output = InboxWriteResult<T>> + Send + 'a>>;

fn business<T>(kind: FailureKind, code: &'static str, message: &'static str) -> InboxWriteResult<T> {
    Err(BusinessError::new(kind, code, message).into())
}

fn json_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// Retained `JSON.stringify(input.audience ?? { kind: "named", ids })`
/// text, in the retained key order (`kind` first). Rendering through
/// the domain helpers would sort the keys (`id`/`ids` before `kind`);
/// the persisted jsonb canonicalizes either text, but the string
/// crossing the repository port mirrors the retained one exactly.
fn audience_text(audience: &Audience) -> String {
    format!(
        "{{\"kind\":{},\"id\":{}}}",
        json_string(audience.kind.as_str()),
        json_string(&audience.id)
    )
}

fn named_audience_text(recipients: &[String]) -> String {
    let ids: Vec<String> = recipients.iter().map(|id| json_string(id)).collect();
    format!("{{\"kind\":\"named\",\"ids\":[{}]}}", ids.join(","))
}

/// One delivery candidate row as the retained `candidate` read returns it.
#[derive(Clone, Debug)]
pub struct CandidateFacts {
    pub id: String,
    pub event_id: String,
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
    pub source_type: String,
    pub source_id: String,
}

pub struct CommitNotice<'a> {
    pub connection: Option<&'a mut PgConnection>,
    pub actor: &'a InboxActor,
    pub key: &'a str,
    pub operation: &'a str,
    pub fingerprint: &'a str,
    pub result: &'a NoticeReceipt,
    pub now: i64,
}

pub struct InsertNotice<'a> {
    pub connection: Option<&'a mut PgConnection>,
    pub notice_id: &'a str,
    pub actor: &'a InboxActor,
    pub title: &'a str,
    pub body: &'a str,
    pub audience_json: &'a str,
    pub recipient_count: i64,
    pub now: i64,
}

pub struct InsertEvent<'a> {
    pub connection: Option<&'a mut PgConnection>,
    pub event_id: &'a str,
    pub actor: &'a InboxActor,
    pub key: &'a str,
    pub source_id: &'a str,
    pub preview: &'a str,
    pub now: i64,
}

/// Owner repository port. The Postgres adapter in this crate implements
/// the collaboration-owned statements and the ledger rows; the identity /
/// organization statements stay composition ports reached through the
/// audience methods below, exactly as the retained adapter split them
/// (identity-access owner1, organization owner2).
pub trait InboxWriteRepository: Send {
    fn replay<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        fingerprint: &'a str,
    ) -> InboxWriteFuture<'a, Option<NoticeReceipt>>;

    fn commit_notice<'a>(
        &'a mut self,
        commit: CommitNotice<'a>,
    ) -> InboxWriteFuture<'a, ()>;

    /// `pc_role_allows_query(role, company, "inbox.notice.broadcast")`.
    fn broadcast_permission<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
    ) -> InboxWriteFuture<'a, bool>;

    /// Organization node read for the broadcast audience.
    fn audience_node<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        id: &'a str,
    ) -> InboxWriteFuture<'a, Option<AudienceNode>>;

    fn recent_notice_count<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        after: i64,
    ) -> InboxWriteFuture<'a, i64>;

    /// `pc_inbox_audience_recipients` for one audience kind/id.
    fn audience_recipients<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        kind: &'static str,
        id: &'a str,
        now: i64,
    ) -> InboxWriteFuture<'a, Vec<String>>;

    /// `pc_active_recipients_json`: the active subset of `ids`.
    fn active_recipients<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        ids: &'a [String],
        now: i64,
    ) -> InboxWriteFuture<'a, Vec<String>>;

    fn insert_notice<'a>(
        &'a mut self,
        insert: InsertNotice<'a>,
    ) -> InboxWriteFuture<'a, ()>;

    fn insert_event<'a>(
        &'a mut self,
        insert: InsertEvent<'a>,
    ) -> InboxWriteFuture<'a, ()>;

    fn event_id_by_key<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        key: &'a str,
    ) -> InboxWriteFuture<'a, Option<String>>;

    fn insert_delivery<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        delivery_id: &'a str,
        event_id: &'a str,
        actor: &'a InboxActor,
        user_id: &'a str,
        now: i64,
    ) -> InboxWriteFuture<'a, ()>;

    fn insert_target<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        notice_id: &'a str,
        actor: &'a InboxActor,
        user_id: &'a str,
    ) -> InboxWriteFuture<'a, ()>;

    fn candidate<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        id: &'a str,
    ) -> InboxWriteFuture<'a, Option<CandidateFacts>>;

    /// The retained `deliveryNativeOwned` probe (field-owned sources).
    fn delivery_native_owned<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        id: &'a str,
    ) -> InboxWriteFuture<'a, bool>;

    fn notice_exists<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        source_id: &'a str,
    ) -> InboxWriteFuture<'a, bool>;

    fn calendar_appointment_exists<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        source_id: &'a str,
    ) -> InboxWriteFuture<'a, bool>;

    fn calendar_recipient_exists<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        source_id: &'a str,
    ) -> InboxWriteFuture<'a, bool>;

    fn change_delivery_state<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        id: &'a str,
        read_at: Option<i64>,
        archived_at: Option<i64>,
    ) -> InboxWriteFuture<'a, ()>;

    fn change_legacy_state<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        id: &'a str,
        read_at: Option<i64>,
    ) -> InboxWriteFuture<'a, ()>;
}

/// Cross-owner visibility for legacy staff-notification sources
/// (`visibleNotifications` in the retained application). Composition
/// supplies the owning resolvers; this port only answers "is this
/// candidate visible to the actor".
pub trait InboxVisibilityPort: Send {
    fn staff_visible<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        candidate: &'a CandidateFacts,
    ) -> InboxWriteFuture<'a, bool>;
}

/// Native-owned Field Inbox state command (`nativeFieldInboxState`).
/// Composition supplies the field-service native client; an unconfigured
/// port fails closed exactly as the retained client does.
pub trait InboxFieldStatePort: Send {
    fn change_field_state<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a InboxActor,
        id: &'a str,
        state: InboxStateInput,
        key: &'a str,
    ) -> InboxWriteFuture<'a, InboxStateReceipt>;
}

pub const NOTICE_SEND_OPERATION: &str = "inbox.notice.send";

/// Retained `sendPreparedNotice` sequencing. `now` is the caller's clock
/// read, matching `ports.clock.now()` in the retained application.
pub async fn send_notice<R: InboxWriteRepository>(
    mut connection: Option<&mut PgConnection>,
    repository: &mut R,
    actor: &InboxActor,
    input: &NoticeInput,
    key: &str,
    now: i64,
) -> InboxWriteResult<NoticeReceipt> {
    let id = format!("notice-{key}");
    let fingerprint = fingerprint(NOTICE_SEND_OPERATION, &input);
    if let Some(replay) = repository
        .replay(connection.as_deref_mut(), actor, key, NOTICE_SEND_OPERATION, &id, &fingerprint)
        .await?
    {
        return Ok(replay);
    }

    if let Some(audience) = &input.audience {
        let allowed = actor.can_broadcast
            && repository.broadcast_permission(connection.as_deref_mut(), actor).await?;
        if !allowed {
            return business(
                FailureKind::Forbidden,
                "BROADCAST_FORBIDDEN",
                "Your role cannot broadcast notices.",
            );
        }
        let node = repository
            .audience_node(connection.as_deref_mut(), actor, &audience.id)
            .await?;
        if !broadcast_scope_allowed(actor, audience.clone(), node.as_ref()) {
            return business(
                FailureKind::Forbidden,
                "BROADCAST_SCOPE",
                "Choose an audience inside your current scope.",
            );
        }
    }

    let recent = repository
        .recent_notice_count(connection.as_deref_mut(), actor, now - 3_600_000)
        .await?;
    if recent >= 20 {
        // 429 in the retained envelope; the HTTP layer maps this code.
        return business(
            FailureKind::InvalidInput,
            "NOTICE_RATE_LIMIT",
            "Try again after your notice limit resets.",
        );
    }

    let mut ids: Vec<String> = if let Some(audience) = &input.audience {
        let resolved = repository
            .audience_recipients(connection.as_deref_mut(), actor, audience.kind.as_str(), &audience.id, now)
            .await?;
        if resolved.len() > 10_000 {
            return business(
                FailureKind::InvalidInput,
                "AUDIENCE_TOO_LARGE",
                "Choose a smaller audience.",
            );
        }
        resolved
    } else {
        input.recipients.clone()
    };
    ids = normalize_recipients(&actor.user_id, &ids);
    if ids.is_empty() {
        return business(
            FailureKind::InvalidInput,
            "NO_RECIPIENTS",
            "Choose at least one colleague.",
        );
    }
    let active = repository
        .active_recipients(connection.as_deref_mut(), actor, &ids, now)
        .await?;
    if active.len() != ids.len() {
        return business(
            FailureKind::InvalidInput,
            "RECIPIENT_UNAVAILABLE",
            "Choose active accounts in this Company.",
        );
    }

    let result = NoticeReceipt {
        id: id.clone(),
        recipient_count: ids.len() as i64,
    };
    let audience_json = match &input.audience {
        Some(audience) => audience_text(audience),
        None => named_audience_text(&ids),
    };
    repository
        .insert_notice(InsertNotice {
            connection: connection.as_deref_mut(),
            notice_id: &id,
            actor,
            title: &input.title,
            body: &input.body,
            audience_json: &audience_json,
            recipient_count: ids.len() as i64,
            now,
        })
        .await?;

    // Retained publishInboxEvent for the notice row: one event keyed
    // `notice:{id}`, direct deliveries for named sends, pending targets
    // for broadcasts (drained later by drainInboxNotices).
    let event_key = format!("notice:{id}");
    let provisional_event_id = format!("notice-event-{id}");
    repository
        .insert_event(InsertEvent {
            connection: connection.as_deref_mut(),
            event_id: &provisional_event_id,
            actor,
            key: &event_key,
            source_id: &id,
            preview: &notice_preview(&input.title, &input.body),
            now,
        })
        .await?;
    let event_id = repository
        .event_id_by_key(connection.as_deref_mut(), actor, &event_key)
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unavailable,
                "INBOX_EVENT_MISSING",
                "The notice event is unavailable.",
            )
        })?;
    if input.audience.is_some() {
        for user_id in &ids {
            repository.insert_target(connection.as_deref_mut(), &id, actor, user_id).await?;
        }
    } else {
        for user_id in &ids {
            let delivery_id = format!("{event_id}-{user_id}");
            repository
                .insert_delivery(connection.as_deref_mut(), &delivery_id, &event_id, actor, user_id, now)
                .await?;
        }
    }

    repository
        .commit_notice(CommitNotice {
            connection,
            actor,
            key,
            operation: NOTICE_SEND_OPERATION,
            fingerprint: &fingerprint,
            result: &result,
            now,
        })
        .await?;
    Ok(result)
}

/// Retained candidate visibility resolution for state changes.
async fn resolve_visible<R: InboxWriteRepository, V: InboxVisibilityPort>(
    mut connection: Option<&mut PgConnection>,
    repository: &mut R,
    visibility: &mut V,
    actor: &InboxActor,
    candidate: &CandidateFacts,
) -> InboxWriteResult<bool> {
    match candidate.source_type.as_str() {
        "notice" => repository
            .notice_exists(connection.as_deref_mut(), actor, &candidate.source_id)
            .await,
        "calendar_appointment" => {
            if !repository
                .calendar_appointment_exists(connection.as_deref_mut(), actor, &candidate.source_id)
                .await?
            {
                return Ok(false);
            }
            repository
                .calendar_recipient_exists(connection.as_deref_mut(), actor, &candidate.source_id)
                .await
        }
        "calendar_removed" => {
            repository
                .calendar_appointment_exists(connection.as_deref_mut(), actor, &candidate.source_id)
                .await
        }
        "field_service_order" => Err(field_required().into()),
        other => {
            if !STAFF_NOTIFICATION_SOURCE_TYPES.contains(&other) {
                return Ok(false);
            }
            visibility
                .staff_visible(connection, actor, candidate)
                .await
        }
    }
}

pub struct StateChange<'a> {
    pub actor: &'a InboxActor,
    pub id: &'a str,
    pub state: InboxStateInput,
    pub key: &'a str,
    pub now: i64,
}

/// Retained `changeInboxState` including the adapter's native-owned
/// field branch, which runs before the candidate read.
pub async fn change_inbox_state<R: InboxWriteRepository, V: InboxVisibilityPort, F: InboxFieldStatePort>(
    mut connection: Option<&mut PgConnection>,
    repository: &mut R,
    visibility: &mut V,
    field: &mut F,
    change: StateChange<'_>,
) -> InboxWriteResult<InboxStateReceipt> {
    let StateChange {
        actor,
        id,
        state,
        key,
        now,
    } = change;
    if repository
        .delivery_native_owned(connection.as_deref_mut(), actor, id)
        .await?
    {
        return field
            .change_field_state(connection.as_deref_mut(), actor, id, state, key)
            .await;
    }
    let candidate = repository.candidate(connection.as_deref_mut(), actor, id).await?;
    let Some(candidate) = candidate else {
        return Err(item_not_found().into());
    };
    if !resolve_visible(connection.as_deref_mut(), repository, visibility, actor, &candidate).await? {
        return Err(item_not_found().into());
    }
    let (read_at, archived_at) = project_timestamps(
        state,
        candidate.read_at,
        candidate.archived_at,
        now,
    );
    repository
        .change_delivery_state(connection.as_deref_mut(), actor, id, read_at, archived_at)
        .await?;
    if candidate.event_id.starts_with("legacy:") {
        repository
            .change_legacy_state(connection, actor, id, read_at)
            .await?;
    }
    Ok(InboxStateReceipt {
        id: id.to_owned(),
        read_at,
        archived_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> InboxActor {
        InboxActor {
            company_id: "c-1".into(),
            user_id: "u-1".into(),
            role: "member".into(),
            branch_id: None,
            department_id: None,
            can_broadcast: false,
            assignment_id: "a-1".into(),
        }
    }

    fn candidate(source_type: &str, event_id: &str) -> CandidateFacts {
        CandidateFacts {
            id: "d-1".into(),
            event_id: event_id.into(),
            read_at: None,
            archived_at: Some(9),
            source_type: source_type.into(),
            source_id: "s-1".into(),
        }
    }

    #[derive(Default)]
    struct FakeRepo {
        native_owned: bool,
        candidate: Option<CandidateFacts>,
        notice: bool,
        appointment: bool,
        recipient: bool,
        candidate_reads: usize,
        recipient_reads: usize,
        delivery_writes: Vec<(Option<i64>, Option<i64>)>,
        legacy_writes: Vec<Option<i64>>,
    }

    impl InboxWriteRepository for FakeRepo {
        fn replay<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _k: &'a str,
            _o: &'a str,
            _r: &'a str,
            _f: &'a str,
        ) -> InboxWriteFuture<'a, Option<NoticeReceipt>> {
            Box::pin(async move { unreachable!("send path is not exercised here") })
        }
        fn commit_notice<'a>(
            &'a mut self,
            _commit: CommitNotice<'a>,
        ) -> InboxWriteFuture<'a, ()> {
            Box::pin(async move { unreachable!("send path is not exercised here") })
        }
        fn broadcast_permission<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
        ) -> InboxWriteFuture<'a, bool> {
            Box::pin(async move { unreachable!("send path is not exercised here") })
        }
        fn audience_node<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _id: &'a str,
        ) -> InboxWriteFuture<'a, Option<AudienceNode>> {
            Box::pin(async move { unreachable!("send path is not exercised here") })
        }
        fn recent_notice_count<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _after: i64,
        ) -> InboxWriteFuture<'a, i64> {
            Box::pin(async move { unreachable!("send path is not exercised here") })
        }
        fn audience_recipients<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _kind: &'static str,
            _id: &'a str,
            _now: i64,
        ) -> InboxWriteFuture<'a, Vec<String>> {
            Box::pin(async move { unreachable!("send path is not exercised here") })
        }
        fn active_recipients<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _ids: &'a [String],
            _now: i64,
        ) -> InboxWriteFuture<'a, Vec<String>> {
            Box::pin(async move { unreachable!("send path is not exercised here") })
        }
        fn insert_notice<'a>(
            &'a mut self,
            _insert: InsertNotice<'a>,
        ) -> InboxWriteFuture<'a, ()> {
            Box::pin(async move { unreachable!("send path is not exercised here") })
        }
        fn insert_event<'a>(
            &'a mut self,
            _insert: InsertEvent<'a>,
        ) -> InboxWriteFuture<'a, ()> {
            Box::pin(async move { unreachable!("send path is not exercised here") })
        }
        fn event_id_by_key<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _k: &'a str,
        ) -> InboxWriteFuture<'a, Option<String>> {
            Box::pin(async move { unreachable!("send path is not exercised here") })
        }
        fn insert_delivery<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _did: &'a str,
            _eid: &'a str,
            _a: &'a InboxActor,
            _uid: &'a str,
            _now: i64,
        ) -> InboxWriteFuture<'a, ()> {
            Box::pin(async move { unreachable!("send path is not exercised here") })
        }
        fn insert_target<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _nid: &'a str,
            _a: &'a InboxActor,
            _uid: &'a str,
        ) -> InboxWriteFuture<'a, ()> {
            Box::pin(async move { unreachable!("send path is not exercised here") })
        }
        fn candidate<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _id: &'a str,
        ) -> InboxWriteFuture<'a, Option<CandidateFacts>> {
            Box::pin(async move {
                self.candidate_reads += 1;
                Ok(self.candidate.clone())
            })
        }
        fn delivery_native_owned<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _id: &'a str,
        ) -> InboxWriteFuture<'a, bool> {
            Box::pin(async move { Ok(self.native_owned) })
        }
        fn notice_exists<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _sid: &'a str,
        ) -> InboxWriteFuture<'a, bool> {
            Box::pin(async move { Ok(self.notice) })
        }
        fn calendar_appointment_exists<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _sid: &'a str,
        ) -> InboxWriteFuture<'a, bool> {
            Box::pin(async move { Ok(self.appointment) })
        }
        fn calendar_recipient_exists<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _sid: &'a str,
        ) -> InboxWriteFuture<'a, bool> {
            Box::pin(async move {
                self.recipient_reads += 1;
                Ok(self.recipient)
            })
        }
        fn change_delivery_state<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _id: &'a str,
            read_at: Option<i64>,
            archived_at: Option<i64>,
        ) -> InboxWriteFuture<'a, ()> {
            Box::pin(async move {
                self.delivery_writes.push((read_at, archived_at));
                Ok(())
            })
        }
        fn change_legacy_state<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _id: &'a str,
            read_at: Option<i64>,
        ) -> InboxWriteFuture<'a, ()> {
            Box::pin(async move {
                self.legacy_writes.push(read_at);
                Ok(())
            })
        }
    }

    struct FakeVisibility {
        visible: bool,
        calls: usize,
    }

    impl InboxVisibilityPort for FakeVisibility {
        fn staff_visible<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _cand: &'a CandidateFacts,
        ) -> InboxWriteFuture<'a, bool> {
            Box::pin(async move {
                self.calls += 1;
                Ok(self.visible)
            })
        }
    }

    struct FakeField {
        receipt: InboxStateReceipt,
        seen: Vec<(String, InboxStateInput, String)>,
    }

    impl InboxFieldStatePort for FakeField {
        fn change_field_state<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            id: &'a str,
            state: InboxStateInput,
            key: &'a str,
        ) -> InboxWriteFuture<'a, InboxStateReceipt> {
            Box::pin(async move {
                self.seen.push((id.to_owned(), state, key.to_owned()));
                Ok(self.receipt.clone())
            })
        }
    }

    fn fakes() -> (FakeRepo, FakeVisibility, FakeField) {
        (
            FakeRepo::default(),
            FakeVisibility {
                visible: true,
                calls: 0,
            },
            FakeField {
                receipt: InboxStateReceipt {
                    id: "d-1".into(),
                    read_at: Some(7),
                    archived_at: None,
                },
                seen: Vec::new(),
            },
        )
    }

    fn business(error: InboxWriteError) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("expected a business error"),
        }
    }

    #[tokio::test]
    async fn native_owned_delivery_delegates_to_the_field_port_first() {
        let (mut repo, mut visibility, mut field) = fakes();
        repo.native_owned = true;
        repo.candidate = Some(candidate("task", "ev-1"));
        let receipt = change_inbox_state(
            None,
            &mut repo,
            &mut visibility,
            &mut field,
            StateChange {
                actor: &actor(),
                id: "d-1",
                state: InboxStateInput {
                    read: Some(true),
                    archived: None,
                },
                key: "key-1",
                now: 100,
            },
        )
        .await
        .unwrap();
        assert_eq!(receipt.read_at, Some(7));
        assert_eq!(repo.candidate_reads, 0);
        assert!(repo.delivery_writes.is_empty());
        assert_eq!(
            field.seen,
            [(
                "d-1".to_owned(),
                InboxStateInput {
                    read: Some(true),
                    archived: None
                },
                "key-1".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn missing_candidate_is_not_found_without_writes() {
        let (mut repo, mut visibility, mut field) = fakes();
        let error = business(
            change_inbox_state(
                None,
                &mut repo,
                &mut visibility,
                &mut field,
                StateChange {
                    actor: &actor(),
                    id: "d-1",
                    state: InboxStateInput {
                        read: Some(true),
                        archived: None,
                    },
                    key: "key-1",
                    now: 100,
                },
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "INBOX_ITEM_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert!(repo.delivery_writes.is_empty());
        assert!(field.seen.is_empty());
    }

    #[tokio::test]
    async fn invisible_sources_are_not_found() {
        // Notice source whose notice row is gone.
        let (mut repo, mut visibility, mut field) = fakes();
        repo.candidate = Some(candidate("notice", "ev-1"));
        let error = business(
            change_inbox_state(
                None,
                &mut repo,
                &mut visibility,
                &mut field,
                StateChange {
                    actor: &actor(),
                    id: "d-1",
                    state: InboxStateInput {
                        read: Some(true),
                        archived: None,
                    },
                    key: "key-1",
                    now: 100,
                },
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "INBOX_ITEM_NOT_FOUND");
        assert!(repo.delivery_writes.is_empty());

        // Unknown source type: not a staff type, visibility never consulted.
        let (mut repo, mut visibility, mut field) = fakes();
        repo.candidate = Some(candidate("mystery", "ev-1"));
        let error = business(
            change_inbox_state(
                None,
                &mut repo,
                &mut visibility,
                &mut field,
                StateChange {
                    actor: &actor(),
                    id: "d-1",
                    state: InboxStateInput {
                        read: Some(true),
                        archived: None,
                    },
                    key: "key-1",
                    now: 100,
                },
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "INBOX_ITEM_NOT_FOUND");
        assert_eq!(visibility.calls, 0);
    }

    #[tokio::test]
    async fn staff_visible_projects_timestamps_and_skips_the_legacy_tail() {
        let (mut repo, mut visibility, mut field) = fakes();
        repo.candidate = Some(candidate("task", "ev-1"));
        let receipt = change_inbox_state(
            None,
            &mut repo,
            &mut visibility,
            &mut field,
            StateChange {
                actor: &actor(),
                id: "d-1",
                state: InboxStateInput {
                    read: Some(true),
                    archived: None,
                },
                key: "key-1",
                now: 100,
            },
        )
        .await
        .unwrap();
        // read stamps `now` (was unset); archived keeps its current value.
        assert_eq!(receipt.read_at, Some(100));
        assert_eq!(receipt.archived_at, Some(9));
        assert_eq!(repo.delivery_writes, [(Some(100), Some(9))]);
        assert!(repo.legacy_writes.is_empty());
        assert_eq!(visibility.calls, 1);
    }

    #[tokio::test]
    async fn legacy_event_also_updates_the_staff_notification_read_at() {
        let (mut repo, mut visibility, mut field) = fakes();
        let mut row = candidate("task", "legacy:d-1");
        row.read_at = Some(5);
        repo.candidate = Some(row);
        let receipt = change_inbox_state(
            None,
            &mut repo,
            &mut visibility,
            &mut field,
            StateChange {
                actor: &actor(),
                id: "d-1",
                state: InboxStateInput {
                    read: Some(false),
                    archived: Some(false),
                },
                key: "key-1",
                now: 100,
            },
        )
        .await
        .unwrap();
        assert_eq!(receipt.read_at, None);
        assert_eq!(receipt.archived_at, None);
        assert_eq!(repo.delivery_writes, [(None, None)]);
        assert_eq!(repo.legacy_writes, [None]);
    }

    #[tokio::test]
    async fn calendar_appointment_needs_appointment_and_recipient() {
        let (mut repo, mut visibility, mut field) = fakes();
        repo.candidate = Some(candidate("calendar_appointment", "ev-1"));
        let state = InboxStateInput {
            read: Some(true),
            archived: None,
        };
        let error = business(
            change_inbox_state(
                None,
                &mut repo,
                &mut visibility,
                &mut field,
                StateChange {
                    actor: &actor(),
                    id: "d-1",
                    state,
                    key: "key-1",
                    now: 100,
                },
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "INBOX_ITEM_NOT_FOUND");

        repo.appointment = true;
        let error = business(
            change_inbox_state(
                None,
                &mut repo,
                &mut visibility,
                &mut field,
                StateChange {
                    actor: &actor(),
                    id: "d-1",
                    state,
                    key: "key-1",
                    now: 100,
                },
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "INBOX_ITEM_NOT_FOUND");
        assert!(repo.delivery_writes.is_empty());
    }

    #[tokio::test]
    async fn field_service_order_without_native_owner_requires_the_field_owner() {
        let (mut repo, mut visibility, mut field) = fakes();
        repo.candidate = Some(candidate("field_service_order", "ev-1"));
        let error = business(
            change_inbox_state(
                None,
                &mut repo,
                &mut visibility,
                &mut field,
                StateChange {
                    actor: &actor(),
                    id: "d-1",
                    state: InboxStateInput {
                        read: Some(true),
                        archived: None,
                    },
                    key: "key-1",
                    now: 100,
                },
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "NATIVE_FIELD_INBOX_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert!(repo.delivery_writes.is_empty());
        assert!(field.seen.is_empty());
    }

    #[tokio::test]
    async fn calendar_removed_needs_the_appointment_only() {
        let (mut repo, mut visibility, mut field) = fakes();
        repo.candidate = Some(candidate("calendar_removed", "ev-1"));
        let state = InboxStateInput {
            read: Some(true),
            archived: None,
        };
        let error = business(
            change_inbox_state(
                None,
                &mut repo,
                &mut visibility,
                &mut field,
                StateChange {
                    actor: &actor(),
                    id: "d-1",
                    state,
                    key: "key-1",
                    now: 100,
                },
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "INBOX_ITEM_NOT_FOUND");
        assert_eq!(repo.recipient_reads, 0);

        // The recipient row stays absent: a removed appointment resolves
        // on the appointment read alone, unlike calendar_appointment.
        repo.appointment = true;
        let receipt = change_inbox_state(
            None,
            &mut repo,
            &mut visibility,
            &mut field,
            StateChange {
                actor: &actor(),
                id: "d-1",
                state,
                key: "key-1",
                now: 100,
            },
        )
        .await
        .unwrap();
        assert_eq!(receipt.read_at, Some(100));
        assert_eq!(receipt.archived_at, Some(9));
        assert_eq!(repo.delivery_writes, [(Some(100), Some(9))]);
        assert_eq!(repo.recipient_reads, 0);
    }

    #[tokio::test]
    async fn calendar_appointment_with_recipient_changes_state() {
        let (mut repo, mut visibility, mut field) = fakes();
        repo.candidate = Some(candidate("calendar_appointment", "ev-1"));
        repo.appointment = true;
        repo.recipient = true;
        let receipt = change_inbox_state(
            None,
            &mut repo,
            &mut visibility,
            &mut field,
            StateChange {
                actor: &actor(),
                id: "d-1",
                state: InboxStateInput {
                    read: Some(true),
                    archived: None,
                },
                key: "key-1",
                now: 100,
            },
        )
        .await
        .unwrap();
        assert_eq!(receipt.read_at, Some(100));
        assert_eq!(repo.delivery_writes, [(Some(100), Some(9))]);
        assert_eq!(repo.recipient_reads, 1);
    }

    #[tokio::test]
    async fn existing_notice_source_changes_state() {
        let (mut repo, mut visibility, mut field) = fakes();
        repo.candidate = Some(candidate("notice", "ev-1"));
        repo.notice = true;
        let receipt = change_inbox_state(
            None,
            &mut repo,
            &mut visibility,
            &mut field,
            StateChange {
                actor: &actor(),
                id: "d-1",
                state: InboxStateInput {
                    read: Some(false),
                    archived: Some(true),
                },
                key: "key-1",
                now: 100,
            },
        )
        .await
        .unwrap();
        // read clears; archived was already stamped at 9 and keeps it.
        assert_eq!(receipt.read_at, None);
        assert_eq!(receipt.archived_at, Some(9));
        assert_eq!(repo.delivery_writes, [(None, Some(9))]);
        assert_eq!(visibility.calls, 0);
    }

    #[tokio::test]
    async fn staff_source_the_resolver_cannot_see_is_not_found() {
        let (mut repo, mut visibility, mut field) = fakes();
        visibility.visible = false;
        repo.candidate = Some(candidate("task", "ev-1"));
        let error = business(
            change_inbox_state(
                None,
                &mut repo,
                &mut visibility,
                &mut field,
                StateChange {
                    actor: &actor(),
                    id: "d-1",
                    state: InboxStateInput {
                        read: Some(true),
                        archived: None,
                    },
                    key: "key-1",
                    now: 100,
                },
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "INBOX_ITEM_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(visibility.calls, 1);
        assert!(repo.delivery_writes.is_empty());
        assert!(field.seen.is_empty());
    }

    fn broadcast_actor() -> InboxActor {
        InboxActor {
            can_broadcast: true,
            ..actor()
        }
    }

    fn named_input(recipients: &[&str]) -> NoticeInput {
        NoticeInput {
            title: "Hi".into(),
            body: "Body".into(),
            recipients: recipients.iter().map(|id| id.to_string()).collect(),
            audience: None,
        }
    }

    fn branch_input() -> NoticeInput {
        use crate::domain::inbox_write::{Audience, AudienceKind};
        NoticeInput {
            title: "Hi".into(),
            body: "Body".into(),
            recipients: Vec::new(),
            audience: Some(Audience {
                kind: AudienceKind::Branch,
                id: "b-1".into(),
            }),
        }
    }

    /// Recording repository for the `send_notice` path. The state-only
    /// reads stay unreachable, as in `FakeRepo`.
    #[derive(Default)]
    struct SendRepo {
        replay: Option<NoticeReceipt>,
        broadcast_allowed: bool,
        node: Option<AudienceNode>,
        recent: i64,
        audience: Vec<String>,
        active: Vec<String>,
        event_id: Option<String>,
        replay_calls: usize,
        permission_calls: usize,
        node_calls: usize,
        recent_after: Vec<i64>,
        audience_calls: usize,
        active_calls: Vec<Vec<String>>,
        notices: Vec<(String, String, String, String, i64, i64)>,
        events: Vec<(String, String, String, String, i64)>,
        deliveries: Vec<(String, String, String, i64)>,
        targets: Vec<(String, String)>,
        commits: Vec<(String, String, String, i64, i64)>,
    }

    impl SendRepo {
        fn ready_named() -> Self {
            Self {
                recent: 0,
                active: vec!["u-2".into(), "u-3".into()],
                event_id: Some("ev-1".into()),
                ..Self::default()
            }
        }
    }

    impl InboxWriteRepository for SendRepo {
        fn replay<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _k: &'a str,
            _o: &'a str,
            _r: &'a str,
            _f: &'a str,
        ) -> InboxWriteFuture<'a, Option<NoticeReceipt>> {
            Box::pin(async move {
                self.replay_calls += 1;
                Ok(self.replay.clone())
            })
        }
        fn commit_notice<'a>(
            &'a mut self,
            commit: CommitNotice<'a>,
        ) -> InboxWriteFuture<'a, ()> {
            let CommitNotice {
                key,
                operation,
                result,
                now,
                ..
            } = commit;
            Box::pin(async move {
                self.commits.push((
                    key.to_owned(),
                    operation.to_owned(),
                    result.id.clone(),
                    result.recipient_count,
                    now,
                ));
                Ok(())
            })
        }
        fn broadcast_permission<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
        ) -> InboxWriteFuture<'a, bool> {
            Box::pin(async move {
                self.permission_calls += 1;
                Ok(self.broadcast_allowed)
            })
        }
        fn audience_node<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _id: &'a str,
        ) -> InboxWriteFuture<'a, Option<AudienceNode>> {
            Box::pin(async move {
                self.node_calls += 1;
                Ok(self.node.clone())
            })
        }
        fn recent_notice_count<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            after: i64,
        ) -> InboxWriteFuture<'a, i64> {
            Box::pin(async move {
                self.recent_after.push(after);
                Ok(self.recent)
            })
        }
        fn audience_recipients<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _kind: &'static str,
            _id: &'a str,
            _now: i64,
        ) -> InboxWriteFuture<'a, Vec<String>> {
            Box::pin(async move {
                self.audience_calls += 1;
                Ok(self.audience.clone())
            })
        }
        fn active_recipients<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            ids: &'a [String],
            _now: i64,
        ) -> InboxWriteFuture<'a, Vec<String>> {
            Box::pin(async move {
                self.active_calls.push(ids.to_vec());
                Ok(self.active.clone())
            })
        }
        fn insert_notice<'a>(
            &'a mut self,
            insert: InsertNotice<'a>,
        ) -> InboxWriteFuture<'a, ()> {
            let InsertNotice {
                notice_id: id,
                title,
                body,
                audience_json,
                recipient_count,
                now,
                ..
            } = insert;
            Box::pin(async move {
                self.notices.push((
                    id.to_owned(),
                    title.to_owned(),
                    body.to_owned(),
                    audience_json.to_owned(),
                    recipient_count,
                    now,
                ));
                Ok(())
            })
        }
        fn insert_event<'a>(
            &'a mut self,
            insert: InsertEvent<'a>,
        ) -> InboxWriteFuture<'a, ()> {
            let InsertEvent {
                event_id,
                key,
                source_id,
                preview,
                now,
                ..
            } = insert;
            Box::pin(async move {
                self.events.push((
                    event_id.to_owned(),
                    key.to_owned(),
                    source_id.to_owned(),
                    preview.to_owned(),
                    now,
                ));
                Ok(())
            })
        }
        fn event_id_by_key<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _k: &'a str,
        ) -> InboxWriteFuture<'a, Option<String>> {
            Box::pin(async move { Ok(self.event_id.clone()) })
        }
        fn insert_delivery<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            delivery_id: &'a str,
            event_id: &'a str,
            _a: &'a InboxActor,
            user_id: &'a str,
            now: i64,
        ) -> InboxWriteFuture<'a, ()> {
            Box::pin(async move {
                self.deliveries.push((
                    delivery_id.to_owned(),
                    event_id.to_owned(),
                    user_id.to_owned(),
                    now,
                ));
                Ok(())
            })
        }
        fn insert_target<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            notice_id: &'a str,
            _a: &'a InboxActor,
            user_id: &'a str,
        ) -> InboxWriteFuture<'a, ()> {
            Box::pin(async move {
                self.targets
                    .push((notice_id.to_owned(), user_id.to_owned()));
                Ok(())
            })
        }
        fn candidate<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _id: &'a str,
        ) -> InboxWriteFuture<'a, Option<CandidateFacts>> {
            Box::pin(async move { unreachable!("state path is not exercised here") })
        }
        fn delivery_native_owned<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _id: &'a str,
        ) -> InboxWriteFuture<'a, bool> {
            Box::pin(async move { unreachable!("state path is not exercised here") })
        }
        fn notice_exists<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _sid: &'a str,
        ) -> InboxWriteFuture<'a, bool> {
            Box::pin(async move { unreachable!("state path is not exercised here") })
        }
        fn calendar_appointment_exists<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _sid: &'a str,
        ) -> InboxWriteFuture<'a, bool> {
            Box::pin(async move { unreachable!("state path is not exercised here") })
        }
        fn calendar_recipient_exists<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _sid: &'a str,
        ) -> InboxWriteFuture<'a, bool> {
            Box::pin(async move { unreachable!("state path is not exercised here") })
        }
        fn change_delivery_state<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _id: &'a str,
            _read_at: Option<i64>,
            _archived_at: Option<i64>,
        ) -> InboxWriteFuture<'a, ()> {
            Box::pin(async move { unreachable!("state path is not exercised here") })
        }
        fn change_legacy_state<'a>(
            &'a mut self,
            _c: Option<&'a mut PgConnection>,
            _a: &'a InboxActor,
            _id: &'a str,
            _read_at: Option<i64>,
        ) -> InboxWriteFuture<'a, ()> {
            Box::pin(async move { unreachable!("state path is not exercised here") })
        }
    }

    #[test]
    fn audience_text_mirrors_json_stringify_including_escapes() {
        assert_eq!(
            named_audience_text(&["a\"b".to_owned(), "c\\d".to_owned()]),
            "{\"kind\":\"named\",\"ids\":[\"a\\\"b\",\"c\\\\d\"]}"
        );
        assert_eq!(named_audience_text(&[]), "{\"kind\":\"named\",\"ids\":[]}");
        use crate::domain::inbox_write::{Audience, AudienceKind};
        assert_eq!(
            audience_text(&Audience {
                kind: AudienceKind::Company,
                id: "c\"1".into(),
            }),
            "{\"kind\":\"company\",\"id\":\"c\\\"1\"}"
        );
    }

    #[tokio::test]
    async fn send_replay_returns_the_committed_receipt_first() {
        let mut repo = SendRepo::default();
        repo.replay = Some(NoticeReceipt {
            id: "notice-key-1".into(),
            recipient_count: 7,
        });
        let receipt = send_notice(
            None,
            &mut repo,
            &broadcast_actor(),
            &branch_input(),
            "key-1",
            10_000_000,
        )
        .await
        .unwrap();
        assert_eq!(receipt, repo.replay.clone().unwrap());
        assert_eq!(repo.replay_calls, 1);
        assert_eq!(repo.permission_calls, 0);
        assert!(repo.recent_after.is_empty());
        assert!(repo.notices.is_empty());
        assert!(repo.commits.is_empty());
    }

    #[tokio::test]
    async fn broadcast_without_the_role_permission_is_forbidden() {
        // `actor()` lacks the broadcast permission flag: the retained
        // `hasPermission(...) && broadcastPermission(...)` conjunction
        // short-circuits, so the role-allow read is never consulted.
        let mut repo = SendRepo::default();
        let error = business(
            send_notice(None, &mut repo, &actor(), &branch_input(), "key-1", 10_000_000)
                .await
                .unwrap_err(),
        );
        assert_eq!(error.code, "BROADCAST_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.message, "Your role cannot broadcast notices.");
        assert_eq!(repo.permission_calls, 0);
        assert_eq!(repo.node_calls, 0);
        assert!(repo.recent_after.is_empty());
        assert!(repo.notices.is_empty());

        // The signed context carries the permission but the role-allow
        // read denies it: same code, read consulted exactly once.
        let mut repo = SendRepo::default();
        let error = business(
            send_notice(
                None,
                &mut repo,
                &broadcast_actor(),
                &branch_input(),
                "key-1",
                10_000_000,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "BROADCAST_FORBIDDEN");
        assert_eq!(repo.permission_calls, 1);
        assert_eq!(repo.node_calls, 0);
    }

    #[tokio::test]
    async fn broadcast_outside_the_actor_scope_is_forbidden() {
        let mut repo = SendRepo {
            broadcast_allowed: true,
            ..SendRepo::default()
        };
        let error = business(
            send_notice(
                None,
                &mut repo,
                &broadcast_actor(),
                &branch_input(),
                "key-1",
                10_000_000,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "BROADCAST_SCOPE");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(
            error.message,
            "Choose an audience inside your current scope."
        );
        assert_eq!(repo.permission_calls, 1);
        assert_eq!(repo.node_calls, 1);
        assert!(repo.recent_after.is_empty());
        assert!(repo.notices.is_empty());
        assert!(repo.commits.is_empty());
    }

    #[tokio::test]
    async fn hourly_notice_limit_trips_at_twenty() {
        let mut repo = SendRepo::ready_named();
        repo.recent = 20;
        let error = business(
            send_notice(
                None,
                &mut repo,
                &actor(),
                &named_input(&["u-2"]),
                "key-1",
                10_000_000,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "NOTICE_RATE_LIMIT");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(
            error.message,
            "Try again after your notice limit resets."
        );
        // The retained window reads notices after `now - 3600000`.
        assert_eq!(repo.recent_after, [10_000_000 - 3_600_000]);
        assert_eq!(repo.audience_calls, 0);
        assert!(repo.active_calls.is_empty());
        assert!(repo.notices.is_empty());
        assert!(repo.commits.is_empty());

        // Nineteen recent notices still send.
        let mut repo = SendRepo::ready_named();
        repo.recent = 19;
        repo.active = vec!["u-2".into()];
        let receipt = send_notice(
            None,
            &mut repo,
            &actor(),
            &named_input(&["u-2"]),
            "key-1",
            10_000_000,
        )
        .await
        .unwrap();
        assert_eq!(receipt.recipient_count, 1);
    }

    #[tokio::test]
    async fn audience_over_ten_thousand_is_rejected_before_any_write() {
        let mut repo = SendRepo {
            broadcast_allowed: true,
            node: Some(AudienceNode {
                kind: "branch".into(),
                branch_id: None,
            }),
            audience: (0..10_001).map(|n| format!("u-{n}")).collect(),
            ..SendRepo::default()
        };
        let error = business(
            send_notice(
                None,
                &mut repo,
                &broadcast_actor(),
                &branch_input(),
                "key-1",
                10_000_000,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "AUDIENCE_TOO_LARGE");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.message, "Choose a smaller audience.");
        assert_eq!(repo.audience_calls, 1);
        assert!(repo.active_calls.is_empty());
        assert!(repo.notices.is_empty());
        assert!(repo.commits.is_empty());
    }

    #[tokio::test]
    async fn no_recipients_left_after_dropping_the_sender() {
        let mut repo = SendRepo::ready_named();
        let error = business(
            send_notice(
                None,
                &mut repo,
                &actor(),
                &named_input(&["u-1", "u-1"]),
                "key-1",
                10_000_000,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "NO_RECIPIENTS");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.message, "Choose at least one colleague.");
        assert!(repo.active_calls.is_empty());
        assert!(repo.notices.is_empty());
    }

    #[tokio::test]
    async fn an_inactive_recipient_is_unavailable() {
        let mut repo = SendRepo::ready_named();
        repo.active = vec!["u-2".into()];
        let error = business(
            send_notice(
                None,
                &mut repo,
                &actor(),
                &named_input(&["u-2", "u-3"]),
                "key-1",
                10_000_000,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "RECIPIENT_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(
            error.message,
            "Choose active accounts in this Company."
        );
        assert_eq!(
            repo.active_calls,
            [[ "u-2".to_owned(), "u-3".to_owned() ]]
        );
        assert!(repo.notices.is_empty());
        assert!(repo.events.is_empty());
        assert!(repo.commits.is_empty());
    }

    #[tokio::test]
    async fn named_send_writes_notice_event_and_direct_deliveries() {
        let mut repo = SendRepo::ready_named();
        let receipt = send_notice(
            None,
            &mut repo,
            &actor(),
            &named_input(&["u-2", "u-3", "u-2", "u-1"]),
            "key-1",
            10_000_000,
        )
        .await
        .unwrap();
        assert_eq!(
            receipt,
            NoticeReceipt {
                id: "notice-key-1".into(),
                recipient_count: 2,
            }
        );
        // Sender dropped and the duplicate collapsed before validation.
        assert_eq!(
            repo.active_calls,
            [[ "u-2".to_owned(), "u-3".to_owned() ]]
        );
        assert_eq!(
            repo.notices,
            [(
                "notice-key-1".to_owned(),
                "Hi".to_owned(),
                "Body".to_owned(),
                "{\"kind\":\"named\",\"ids\":[\"u-2\",\"u-3\"]}".to_owned(),
                2,
                10_000_000,
            )]
        );
        assert_eq!(
            repo.events,
            [(
                "notice-event-notice-key-1".to_owned(),
                "notice:notice-key-1".to_owned(),
                "notice-key-1".to_owned(),
                "Hi \u{2014} Body".to_owned(),
                10_000_000,
            )]
        );
        assert_eq!(
            repo.deliveries,
            [
                (
                    "ev-1-u-2".to_owned(),
                    "ev-1".to_owned(),
                    "u-2".to_owned(),
                    10_000_000,
                ),
                (
                    "ev-1-u-3".to_owned(),
                    "ev-1".to_owned(),
                    "u-3".to_owned(),
                    10_000_000,
                ),
            ]
        );
        assert!(repo.targets.is_empty());
        assert_eq!(
            repo.commits,
            [(
                "key-1".to_owned(),
                "inbox.notice.send".to_owned(),
                "notice-key-1".to_owned(),
                2,
                10_000_000,
            )]
        );
    }

    #[tokio::test]
    async fn broadcast_send_writes_pending_targets_not_deliveries() {
        let mut repo = SendRepo {
            broadcast_allowed: true,
            node: Some(AudienceNode {
                kind: "branch".into(),
                branch_id: None,
            }),
            audience: vec![
                "u-2".into(),
                "u-1".into(),
                "u-3".into(),
                "u-2".into(),
            ],
            active: vec!["u-2".into(), "u-3".into()],
            event_id: Some("ev-1".into()),
            ..SendRepo::default()
        };
        let receipt = send_notice(
            None,
            &mut repo,
            &broadcast_actor(),
            &branch_input(),
            "key-1",
            10_000_000,
        )
        .await
        .unwrap();
        assert_eq!(receipt.recipient_count, 2);
        assert_eq!(
            repo.notices,
            [(
                "notice-key-1".to_owned(),
                "Hi".to_owned(),
                "Body".to_owned(),
                "{\"kind\":\"branch\",\"id\":\"b-1\"}".to_owned(),
                2,
                10_000_000,
            )]
        );
        assert_eq!(
            repo.targets,
            [
                ("notice-key-1".to_owned(), "u-2".to_owned()),
                ("notice-key-1".to_owned(), "u-3".to_owned()),
            ]
        );
        assert!(repo.deliveries.is_empty());
        assert_eq!(repo.commits.len(), 1);
        assert_eq!(repo.commits[0].3, 2);
    }

    #[tokio::test]
    async fn missing_published_event_stops_before_deliveries_and_commit() {
        let mut repo = SendRepo::ready_named();
        repo.active = vec!["u-2".into()];
        repo.event_id = None;
        let error = business(
            send_notice(
                None,
                &mut repo,
                &actor(),
                &named_input(&["u-2"]),
                "key-1",
                10_000_000,
            )
            .await
            .unwrap_err(),
        );
        assert_eq!(error.code, "INBOX_EVENT_MISSING");
        assert_eq!(error.kind, FailureKind::Unavailable);
        // The notice and event inserts already ran, exactly as the
        // retained publish step inserts before its lookup; nothing
        // downstream of the lookup is written.
        assert_eq!(repo.notices.len(), 1);
        assert_eq!(repo.events.len(), 1);
        assert!(repo.deliveries.is_empty());
        assert!(repo.targets.is_empty());
        assert!(repo.commits.is_empty());
    }
}
