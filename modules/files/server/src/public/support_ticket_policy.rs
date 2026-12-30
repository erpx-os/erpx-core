//! Native Files Support-ticket attachment policy ports: the pure
//! branch/guard decisions and the composition facts port +
//! authorize entry point. See the domain/application module docs
//! for provenance and the composition wiring contract.

use crate::application::support_ticket_policy::{SupportTicketFactsReadPort, SupportTicketFactsReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;
pub use crate::application::support_ticket_policy::{
    authorize_support_ticket_attachment_target, };
pub use crate::domain::support_ticket_policy::{
    Operation, SupportTicketActor, SupportTicketFacts, SupportTicketScope, SupportTicketTargetKind,
    support_evidence_active, support_evidence_guard_decision, support_ticket_scope, target_kind,
};

pub trait SupportTicketFactsPort: Sync {
    fn read_ticket<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a SupportTicketActor,
        target_id: &'a str,
    ) -> PgWorkFuture<'a, Option<SupportTicketFacts>, BusinessError>;

    fn evidence_eligible<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        user_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError>;

    fn evidence_guard<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a SupportTicketActor,
        target_id: &'a str,
        expected_version: i64,
        key: &'a str,
        manager: bool,
    ) -> PgWorkFuture<'a, (), BusinessError>;
    fn bind_support_ticket_facts<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundSupportTicketFacts<'c, Self>
    where
        Self: Sized,
    {
        BoundSupportTicketFacts { port: self, c }
    }

}

pub struct BoundSupportTicketFacts<'c, T: SupportTicketFactsPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: SupportTicketFactsPort> SupportTicketFactsReadPort<PgTransactionError<BusinessError>> for BoundSupportTicketFacts<'_, T> {
    fn read_ticket<'a>(
        &'a mut self,
        actor: &'a SupportTicketActor,
        target_id: &'a str,
    ) -> SupportTicketFactsReadFuture<'a, Option<SupportTicketFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.read_ticket(connection, actor, target_id)
                .await
        })
    }
    fn evidence_eligible<'a>(
        &'a mut self,
        target_id: &'a str,
        user_id: &'a str,
    ) -> SupportTicketFactsReadFuture<'a, bool, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.evidence_eligible(connection, target_id, user_id)
                .await
        })
    }
    fn evidence_guard<'a>(
        &'a mut self,
        actor: &'a SupportTicketActor,
        target_id: &'a str,
        expected_version: i64,
        key: &'a str,
        manager: bool,
    ) -> SupportTicketFactsReadFuture<'a, (), PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.evidence_guard(connection, actor, target_id, expected_version, key, manager)
                .await
        })
    }
}

/// Exact D1 refusal for the unresolved Support ticket context
/// (code and message mirror the drafted composition bind,
/// `support_ticket_files_bind::context_unresolved`).
pub fn support_ticket_context_unresolved() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPORT_TICKET_FILES_CONTEXT_UNRESOLVED",
        "Support Ticket Files facts require the resolved Ticket context, which composition has not mounted.",
    )
}

/// Fail-closed Support ticket facts port until composition mounts
/// the D1 bind (`resolve_ticket_context`): every method refuses
/// with [`support_ticket_context_unresolved`] — never a grant and
/// never fabricated facts. This owner-side seam has no Support
/// delegate, so it refuses `evidence_eligible` too; the drafted
/// composition bind delegates that one live. The authorize entry
/// below never reaches eligibility here because `read_ticket`
/// refuses first.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnresolvedSupportTicketFacts;

impl SupportTicketFactsPort for UnresolvedSupportTicketFacts {
    fn read_ticket<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a SupportTicketActor,
        _target_id: &'a str,
    ) -> PgWorkFuture<'a, Option<SupportTicketFacts>, BusinessError> {
        Box::pin(async move {
            Err(PgTransactionError::Business(
                support_ticket_context_unresolved(),
            ))
        })
    }

    fn evidence_eligible<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _target_id: &'a str,
        _user_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            Err(PgTransactionError::Business(
                support_ticket_context_unresolved(),
            ))
        })
    }

    fn evidence_guard<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a SupportTicketActor,
        _target_id: &'a str,
        _expected_version: i64,
        _key: &'a str,
        _manager: bool,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            Err(PgTransactionError::Business(
                support_ticket_context_unresolved(),
            ))
        })
    }
}
