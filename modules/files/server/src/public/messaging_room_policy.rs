//! Files-owned messaging-room attachment policy and port.
//!
//! Pure decisions live in `domain::messaging_room_policy`; the
//! owner fact read is the application port below, supplied by
//! composition on the caller's connection. Nothing here grants
//! authority by itself: the port implementation must run the
//! Messaging purchase gate (`history` purpose, full retained
//! actor) and execute the registered plan `messaging_room_read`
//! verbatim binding `[target_id, company_id, user_id x5]`, the
//! caller must still validate the registered Files policy entry,
//! and the post-scope Messaging purchase witness remains
//! composition's responsibility.
//! `authorize_messaging_room_attachment_target` returns `Ok(None)`
//! outside `messaging_room` so composition can fall through to the
//! next branch, exactly as in TypeScript.
use crate::application::messaging_room_policy::{MessagingRoomFactsReadPort, MessagingRoomFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::messaging_room_policy::{
    MessagingRoomQuery, authorize_messaging_room_attachment_target,
    messaging_room_query,
};
pub use crate::domain::messaging_room_policy::Operation as MessagingRoomOperation;
pub use crate::domain::messaging_room_policy::{
    MessagingRoomActor, MessagingRoomFacts, MessagingRoomScope, MessagingRoomTargetKind,
    messaging_room_scope, target_kind,
};

pub trait MessagingRoomFactsPort: Sync {
    fn read_messaging_room<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a MessagingRoomQuery,
    ) -> PgWorkFuture<'a, MessagingRoomFacts, BusinessError>;
    fn bind_messaging_room_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundMessagingRoomFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundMessagingRoomFacts { port: self, c }
    }

}

pub struct BoundMessagingRoomFacts<'c, T: MessagingRoomFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: MessagingRoomFactsPort> MessagingRoomFactsReadPort<PgTransactionError<BusinessError>> for BoundMessagingRoomFacts<'_, T> {
    fn read_messaging_room<'a>(
        &'a mut self,
        query: &'a MessagingRoomQuery,
    ) -> MessagingRoomFactsReadFuture<'a, MessagingRoomFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_messaging_room(connection, query)
                .await
        })
    }
}
