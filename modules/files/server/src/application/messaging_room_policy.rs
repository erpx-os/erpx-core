//! Composition port for messaging-room attachment authorization.
//!
//! Files owns only the scope projection in
//! `crate::domain::messaging_room_policy`; the Collaboration owner
//! owns the whole access decision. The TypeScript seam is the thick
//! owner fn `messagingRoom(actor, id)`: the adapter runs the
//! Messaging purchase gate (`requireMessagingPurchase` with purpose
//! `history`, on the full retained actor) and then the registered
//! plan `messaging_room_read` (active-assignment plus member / team
//! / organization visibility, binds
//! `[room_id, company_id, user_id x5]`); a missing or inaccessible
//! room throws `404 CHAT_NOT_FOUND` instead of returning null. The
//! port below mirrors that fn's exact inputs (actor facts + target)
//! and its relevant output (the proven `company_id`/`version` row);
//! the purchase gate and the post-scope Messaging purchase witness
//! stay composition duties. The port is called on the caller's
//! already-open connection inside its transaction — it opens no
//! pool, commits nothing, and returns no SQL; this module never
//! depends on composition types.
use crate::domain::messaging_room_policy::{
    MessagingRoomActor, MessagingRoomFacts, MessagingRoomScope, Operation, messaging_room_scope,
    target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Owner query for the Messaging room read, mirroring the
/// TypeScript `messagingRoom(actor, id)` inputs the Files branch
/// supplies: the room id plus the actor's company and user (the
/// plan binds the user five times).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessagingRoomQuery {
    pub target_id: String,
    pub company_id: String,
    pub user_id: String,
}

/// Build the access query for one call. Pure and purpose-free: the
/// TypeScript branch hands the owner fn no purpose or permission.
pub fn messaging_room_query(actor: &MessagingRoomActor, target_id: &str) -> MessagingRoomQuery {
    MessagingRoomQuery {
        target_id: target_id.to_owned(),
        company_id: actor.company_id.clone(),
        user_id: actor.user_id.clone(),
    }
}

/// Messaging room access read (TypeScript `messagingRoom`). The
/// implementation runs the purchase gate on the full retained actor
/// and executes the registered `messaging_room_read` plan verbatim
/// on the caller's connection, returning the proven row or the
/// owner's exact denial (`404 CHAT_NOT_FOUND`, purchase/release
/// refusals) unchanged. There is no missing-row/`None` outcome: the
/// owner fn throws instead of returning null, and the port mirrors
/// that.
pub type MessagingRoomFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait MessagingRoomFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_messaging_room<'a>(
        &'a mut self,
        query: &'a MessagingRoomQuery,
    ) -> MessagingRoomFactsReadFuture<'a, MessagingRoomFacts, E>;
}

/// Authorize one messaging-room attachment target, mirroring the
/// `messaging_room` branch of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any target
/// type outside `messaging_room` so the caller can fall through to
/// the next branch. Otherwise the owner access read runs first and
/// its denials propagate unchanged; on allow the proven row
/// projects onto the Files scope.
pub async fn authorize_messaging_room_attachment_target<E, F>(
    facts: &mut F,
    actor: &MessagingRoomActor,
    target_type: &str,
    operation: Operation,
    target_id: &str,
) -> Result<Option<MessagingRoomScope>, E>
where
    E: From<BusinessError>,
    F: MessagingRoomFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let query = messaging_room_query(actor, target_id);
    let row = facts.read_messaging_room(&query).await?;
    Ok(Some(messaging_room_scope(operation, &row)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_mirrors_actor_and_target_exactly() {
        let actor = MessagingRoomActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
        };
        let query = messaging_room_query(&actor, "room-1");
        assert_eq!(query.target_id, "room-1");
        assert_eq!(query.company_id, "company");
        assert_eq!(query.user_id, "user-1");
    }
}
