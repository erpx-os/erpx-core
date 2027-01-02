//! Files-owned portal/collaboration attachment policy and composition ports.
//!
//! Pure decisions live in `domain::portal_collaboration_policy`; owner fact
//! reads and version guard/step execution are the application ports below,
//! supplied by composition on the caller's connection. Nothing here grants
//! authority by itself: each port implementation must retain its owner's
//! visibility/purchase witness, and the caller must still validate the
//! registered Files policy entry.
use crate::application::portal_collaboration_policy::{PortalBindingFactsReadPort, PortalBindingFactsReadFuture, ReadableSocialPostReadPort, ReadableSocialPostReadFuture, SupportIncidentFactsReadPort, SupportIncidentFactsReadFuture, PortalCollaborationVersionReadPort, PortalCollaborationVersionReadFuture};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError};
use sqlx::PgConnection;
pub use crate::application::portal_collaboration_policy::{
    PortalBindingQuery, VersionGuard,
    authorize_portal_collaboration_attachment_target, portal_binding_query,
    portal_collaboration_attachment_record_version_step,
    portal_collaboration_attachment_target_version_guard,
};
pub use crate::domain::portal_collaboration_policy::{
    Operation, PortalBindingFacts, PortalCollaborationActor, PortalCollaborationPolicy,
    PortalCollaborationScope, PortalTargetKind, SocialPostFacts, SupportIncidentFacts,
    expected_social_purpose, is_external_customer, owns_version_guard, owns_version_step,
    portal_binding_precheck, portal_binding_scope, portal_collaboration_policies,
    social_post_scope, support_incident_scope, target_kind,
};

pub trait PortalCollaborationVersionPort: Sync {
    fn version_guard<'a>(
        &'a self,
        c: &'a mut PgConnection,
        command_id: &'a str,
        call: VersionGuard<'a>,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn version_step<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError>;
    fn bind_portal_collaboration_version<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> BoundPortalCollaborationVersion<'c, Self>
    where
        Self: Sized,
    {
        BoundPortalCollaborationVersion { port: self, c }
    }

}

pub struct BoundPortalCollaborationVersion<'c, T: PortalCollaborationVersionPort> {
    port: &'c T,
    c: &'c mut PgConnection,
}

impl<T: PortalCollaborationVersionPort> PortalCollaborationVersionReadPort<PgTransactionError<BusinessError>> for BoundPortalCollaborationVersion<'_, T> {
    fn version_guard<'a>(
        &'a mut self,
        command_id: &'a str,
        call: VersionGuard<'a>,
    ) -> PortalCollaborationVersionReadFuture<'a, (), PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.version_guard(connection, command_id, call)
                .await
        })
    }
    fn version_step<'a>(
        &'a mut self,
        target_type: &'a str,
        target_id: &'a str,
        expected_version: i64,
        now: i64,
    ) -> PortalCollaborationVersionReadFuture<'a, (), PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.port;
            let connection = &mut *self.c;
            port.version_step(connection, target_type, target_id, expected_version, now)
                .await
        })
    }
}

pub struct BoundPortalCollaboration<'c, A: PortalBindingFactsPort, B: ReadableSocialPostPort, C: SupportIncidentFactsPort> {
    portal_binding_facts: &'c A,
    readable_social_post: &'c B,
    support_incident_facts: &'c C,
    c: &'c mut PgConnection,
}

impl<'c, A: PortalBindingFactsPort, B: ReadableSocialPostPort, C: SupportIncidentFactsPort> BoundPortalCollaboration<'c, A, B, C> {
    pub fn new(portal_binding_facts: &'c A, readable_social_post: &'c B, support_incident_facts: &'c C, c: &'c mut PgConnection) -> Self {
        Self { portal_binding_facts, readable_social_post, support_incident_facts, c }
    }
}

impl<A: PortalBindingFactsPort, B: ReadableSocialPostPort, C: SupportIncidentFactsPort> PortalBindingFactsReadPort<PgTransactionError<BusinessError>> for BoundPortalCollaboration<'_, A, B, C> {
    fn read_portal_binding<'a>(
        &'a mut self,
        query: &'a PortalBindingQuery,
    ) -> PortalBindingFactsReadFuture<'a, Option<PortalBindingFacts>, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.portal_binding_facts;
            let connection = &mut *self.c;
            port.read_portal_binding(connection, query)
                .await
        })
    }
}

impl<A: PortalBindingFactsPort, B: ReadableSocialPostPort, C: SupportIncidentFactsPort> ReadableSocialPostReadPort<PgTransactionError<BusinessError>> for BoundPortalCollaboration<'_, A, B, C> {
    fn readable_post<'a>(
        &'a mut self,
        actor: &'a PortalCollaborationActor,
        post_id: &'a str,
        now: i64,
    ) -> ReadableSocialPostReadFuture<'a, SocialPostFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.readable_social_post;
            let connection = &mut *self.c;
            port.readable_post(connection, actor, post_id, now)
                .await
        })
    }
}

impl<A: PortalBindingFactsPort, B: ReadableSocialPostPort, C: SupportIncidentFactsPort> SupportIncidentFactsReadPort<PgTransactionError<BusinessError>> for BoundPortalCollaboration<'_, A, B, C> {
    fn support_incident<'a>(
        &'a mut self,
        actor: &'a PortalCollaborationActor,
        target_id: &'a str,
    ) -> SupportIncidentFactsReadFuture<'a, SupportIncidentFacts, PgTransactionError<BusinessError>> {
        Box::pin(async move {
            let port = self.support_incident_facts;
            let connection = &mut *self.c;
            port.support_incident(connection, actor, target_id)
                .await
        })
    }
}

pub trait PortalBindingFactsPort: Sync {
    fn read_portal_binding<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a PortalBindingQuery,
    ) -> PgWorkFuture<'a, Option<PortalBindingFacts>, BusinessError>;
}

pub trait ReadableSocialPostPort: Sync {
    fn readable_post<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a PortalCollaborationActor,
        post_id: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, SocialPostFacts, BusinessError>;
}

pub trait SupportIncidentFactsPort: Sync {
    fn support_incident<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a PortalCollaborationActor,
        target_id: &'a str,
    ) -> PgWorkFuture<'a, SupportIncidentFacts, BusinessError>;
}
