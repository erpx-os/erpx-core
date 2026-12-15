//! Files attachment-prepare port for the native system-evidence bind.
//!
//! Owner-local seam mirroring the retained TypeScript
//! `prepareAttachmentBinding(tx, work, input)` call in
//! `adapters/system-evidence.ts`: the composition files layer prepares
//! the sanitized binding on the caller's transaction connection and
//! returns the manifest; `commit_prepared` then flushes the prepared
//! guards/steps on that same connection, before the owner version
//! advance. Prepared state must be attempt-local or keyed by
//! `binding_id` (the commit carries it), so one shared port serves
//! concurrent binds. Without a wired port the bind fails closed with
//! `ATTACHMENT_BINDING_COMPOSITION_REQUIRED` and never advances.

use crate::adapters::native_system_evidence::application::SystemEvidenceFuture;
use crate::adapters::native_system_evidence::domain::{
    SystemEvidenceActor, SystemEvidenceInput, SystemEvidenceTarget, SystemEvidenceWorkFacts,
    attachment_binding_required,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::PgConnection;

/// One `prepareAttachmentBinding` input, derived from the retained
/// evidence-bind facts: attachment sets, binding contract
/// (`targetType`, `<targetType>_evidence`, the single sanitized
/// purpose context), target id/version, command id (the transported
/// idempotency key) and binding id (`<id>:evidence:<next version>`).
#[derive(Clone, Debug)]
pub struct FilesPrepareRequest {
    pub actor: SystemEvidenceActor,
    /// D2 widened WorkContext facts, copied from `actor.work` at
    /// construction so the composition adapter builds the files
    /// dispatcher actor from this request alone.
    pub work: SystemEvidenceWorkFacts,
    pub target_type: String,
    pub binding_type: String,
    pub purpose: String,
    pub component_ref: String,
    pub target_id: String,
    pub attachment_set_ids: Vec<String>,
    pub expected_target_version: i64,
    pub version: i64,
    pub command_id: String,
    pub binding_id: String,
}

impl FilesPrepareRequest {
    pub fn new(
        actor: &SystemEvidenceActor,
        target: SystemEvidenceTarget,
        id: &str,
        input: &SystemEvidenceInput,
        version: i64,
        key: &str,
    ) -> Self {
        Self {
            actor: actor.clone(),
            work: actor.work.clone(),
            target_type: target.target_type().to_owned(),
            binding_type: target.binding_type(),
            purpose: target.purpose().to_owned(),
            component_ref: target.component_ref(),
            target_id: id.to_owned(),
            attachment_set_ids: input.attachment_set_ids.clone(),
            expected_target_version: input.expected_version,
            version,
            command_id: key.to_owned(),
            binding_id: format!("{id}:evidence:{version}"),
        }
    }
}

/// Files-owned preparation behind the evidence bind, executed on the
/// bind transaction connection.
pub trait SystemEvidenceFilesPrepare: Send + Sync {
    fn prepare<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: &'a FilesPrepareRequest,
    ) -> SystemEvidenceFuture<'a, Value>;
    fn commit_prepared<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        binding_id: &'a str,
    ) -> SystemEvidenceFuture<'a, ()>;
}

/// Fail-closed port used until composition wires the files layer.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableFilesPrepare;

impl SystemEvidenceFilesPrepare for UnavailableFilesPrepare {
    fn prepare<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _request: &'a FilesPrepareRequest,
    ) -> SystemEvidenceFuture<'a, Value> {
        Box::pin(async move { Err(attachment_binding_required()) })
    }

    fn commit_prepared<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _binding_id: &'a str,
    ) -> SystemEvidenceFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }
}

pub fn unavailable_error() -> BusinessError {
    attachment_binding_required()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_system_evidence::domain::SystemEvidenceTarget;

    #[test]
    fn prepare_request_derives_the_retained_binding_contract() {
        let actor = SystemEvidenceActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            permissions: vec!["iam.directory.apply".into()],
            fresh_until: Some(10),
            work: SystemEvidenceWorkFacts {
                holding_id: "holding-1".into(),
                branch_id: Some("branch-1".into()),
                department_id: None,
                role: "holding_owner".into(),
                modules: vec!["admin".into()],
                assignment_scope: "branch".into(),
                scope_kind: "branch".into(),
                person_user_ids: vec!["user-1".into(), "user-alias".into()],
                session_id: "session-1".into(),
            },
        };
        let input = SystemEvidenceInput {
            expected_version: 3,
            attachment_set_ids: vec!["set-1".into()],
            reason: "Sanitized evidence attached.".into(),
        };
        let request = FilesPrepareRequest::new(
            &actor,
            SystemEvidenceTarget::PeopleProvisionOperation,
            "operation-1",
            &input,
            4,
            "evidence-bind-key-1",
        );
        assert_eq!(request.target_type, "people_provision_operation");
        assert_eq!(request.binding_type, "people_provision_operation_evidence");
        assert_eq!(request.purpose, "sanitized_provisioning_evidence");
        assert_eq!(request.component_ref, "people_provision_operation:evidence");
        assert_eq!(request.target_id, "operation-1");
        assert_eq!(request.expected_target_version, 3);
        assert_eq!(request.version, 4);
        assert_eq!(request.command_id, "evidence-bind-key-1");
        assert_eq!(request.binding_id, "operation-1:evidence:4");
        assert_eq!(request.actor.user_id, "user-1");
        assert_eq!(request.actor.assignment_id, "assignment-1");
        // D2: widened facts ride the request for the dispatcher actor.
        assert_eq!(request.work.holding_id, "holding-1");
        assert_eq!(request.work.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(request.work.assignment_scope, "branch");
        assert_eq!(request.work.session_id, "session-1");
        assert_eq!(request.work.person_user_ids.len(), 2);
        assert_eq!(request.work, request.actor.work);
    }
}
