//! Generic standalone record bind ports and result contract.
//!
//! Rust port of the retained TypeScript generic branch in
//! `bindRecordAttachmentSet` (`application/attachments/service.ts`):
//! the route's `generic` decision executes the Files service on the
//! Holding write unit, which (1) gates on the write surface, native
//! project/support refusals, brand/component gate and set staleness,
//! (2) replays an exact prior command receipt after read
//! authorization, (3) authorizes the target through the policy
//! registry (`authorizeTarget` = policy lookup + target
//! permission/scope + owner-row existence), (4) freezes binding
//! during storage reconciliation, (5) prepares the set (draft,
//! context, links available, required count, sanitization
//! attestation), (6) stages the owner version guard, and (7)
//! executes the record version step plus the Files set/link/event
//! writes under the one command receipt; finance version targets
//! skip the guard/step and delegate to the native Finance binder.
//!
//! This module owns only the port traits, the typed result and the
//! pure helpers. Composition implements the ports on its Holding
//! unit: authorize via [`GenericBindAuthorizePort`] (blanket over
//! [`AttachmentDispatcherPorts`]), version guard/step via
//! [`GenericBindVersionPort`], and the Workflow command authority
//! via the workflow crate's `PgCommandAuthority`. The executor in
//! `adapters::generic_attachment_bind` never opens a pool, commits
//! or mints a second command identity. Unbound compositions fail
//! closed through [`NoGenericBindVersionPort`] with the retained
//! terminal refusals.
use crate::application::attachment_dispatcher::{
    AttachmentDispatchActor, AttachmentDispatcherPorts, DispatchedAttachmentScope,
    authorize_attachment_target,
};
use crate::domain::attachment_features::{
    AttachmentEnvironment, attachments_v2_read_only, require_attachments_v2,
};
use crate::domain::field_visit_bind::{FieldBindManifestItem, FieldBindSet};
use crate::domain::quality_hold_policy::Operation;
use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;

/// Target authorization for one generic bind (retained
/// `authorizeTarget`): policy-registry purpose/permission checks,
/// current assignment scope, and owning-record existence/version.
/// Composition supplies the dispatcher facts ports; the blanket
/// impl makes every [`AttachmentDispatcherPorts`] composition an
/// authorize port without a second trait to implement.
pub trait GenericBindAuthorizePort: Send + Sync {
    #[allow(clippy::too_many_arguments)]
    fn authorize<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        target_type: &'a str,
        purpose_key: &'a str,
        target_id: &'a str,
        operation: Operation,
        now: i64,
        catalogue: &'a [&'a str],
        role_modules: &'a [String],
    ) -> PgWorkFuture<'a, DispatchedAttachmentScope, BusinessError>;
}

impl<P: AttachmentDispatcherPorts> GenericBindAuthorizePort for P {
    #[allow(clippy::too_many_arguments)]
    fn authorize<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        target_type: &'a str,
        purpose_key: &'a str,
        target_id: &'a str,
        operation: Operation,
        now: i64,
        catalogue: &'a [&'a str],
        role_modules: &'a [String],
    ) -> PgWorkFuture<'a, DispatchedAttachmentScope, BusinessError> {
        Box::pin(authorize_attachment_target(
            c,
            self,
            actor,
            target_type,
            purpose_key,
            target_id,
            operation,
            now,
            catalogue,
            role_modules,
        ))
    }
}

/// Owner version guard/step execution for generic record binds
/// (retained `ownerVersionGuard` / `ownerVersionStep` chain).
/// Every method borrows the caller's connection inside its
/// serializable unit. `assert_version` is the atomic freshness
/// guard evaluated after preparation; `bump_version` is the single
/// record version step (skipped for publication sources, whose
/// owner version never changes); `retain_version` re-verifies the
/// stepped version after the Files writes commit in-unit. An
/// implementation must fail closed on a target type it does not
/// own instead of no-oping.
pub trait GenericBindVersionPort: Send + Sync {
    fn assert_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        set: &'a FieldBindSet,
        expected_version: i64,
        command_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    #[allow(clippy::too_many_arguments)]
    fn bump_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        set: &'a FieldBindSet,
        expected_version: i64,
        next_version: i64,
        now: i64,
        command_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn retain_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        set: &'a FieldBindSet,
        version: i64,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

fn guard_unavailable() -> BusinessError {
    BusinessError::invalid(
        "ATTACHMENT_TARGET_UNSUPPORTED",
        "This file target has no atomic version guard.",
    )
}

fn step_unavailable() -> BusinessError {
    BusinessError::invalid(
        "RECORD_ATTACHMENT_BIND_UNSUPPORTED",
        "This record does not support standalone document binding.",
    )
}

/// Fail-closed version port for unbound compositions. The codes
/// mirror the retained terminal refusals when a target has no
/// atomic version guard / standalone record bind step.
pub struct NoGenericBindVersionPort;

impl GenericBindVersionPort for NoGenericBindVersionPort {
    fn assert_version<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a AttachmentDispatchActor,
        _: &'a FieldBindSet,
        _: i64,
        _: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(guard_unavailable().into()) })
    }

    #[allow(clippy::too_many_arguments)]
    fn bump_version<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a AttachmentDispatchActor,
        _: &'a FieldBindSet,
        _: i64,
        _: i64,
        _: i64,
        _: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(step_unavailable().into()) })
    }

    fn retain_version<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a AttachmentDispatchActor,
        _: &'a FieldBindSet,
        _: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(guard_unavailable().into()) })
    }
}

/// The one generic bind result (retained `bindRecordAttachmentSet`
/// return and the native `GenericBindResult` wire shape):
/// `{ setId, version, manifest }`. `version` is the stepped owner
/// version (`expected + 1` for record documents, unchanged for
/// publication sources).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenericBindResult {
    pub set_id: String,
    pub version: i64,
    pub manifest: Vec<FieldBindManifestItem>,
}

/// Retained replay-vanished refusal: an exact receipt was found
/// outside the unit but not inside it, or the bound Files image no
/// longer matches the receipt manifest.
pub fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_SET_CHANGED",
        "The original file binding changed. Refresh before retrying.",
    )
}

/// The exact retained receipt input
/// (`{setId, expectedTargetVersion}`), byte-identical to the
/// TypeScript `executeCommand` input and command fingerprint.
pub fn command_input(set_id: &str, expected_target_version: i64) -> Result<String, BusinessError> {
    let quoted = serde_json::to_string(set_id).map_err(|_| changed())?;
    Ok(format!(
        "{{\"setId\":{quoted},\"expectedTargetVersion\":{expected_target_version}}}"
    ))
}

/// Retained `requireAttachmentWrite` admission for the generic
/// bind branch: compatibility-adapter binds are admitted unless
/// the platform is in emergency read-only rollback; every other
/// bind requires attachments v2.
pub fn require_generic_bind_write(
    compatibility_adapter: bool,
    environment: AttachmentEnvironment<'_>,
) -> Result<(), BusinessError> {
    if !compatibility_adapter {
        require_attachments_v2(environment)
    } else if attachments_v2_read_only(environment) {
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "ATTACHMENTS_READ_ONLY",
            "Attachment intake is disabled during rollback. Existing clean bound evidence remains readable.",
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unbound_version_port_fails_closed_with_retained_terminals() {
        // The fail-closed port carries the exact retained codes and
        // messages; a bound composition replaces it per family.
        assert_eq!(guard_unavailable().code, "ATTACHMENT_TARGET_UNSUPPORTED");
        assert_eq!(
            guard_unavailable().message,
            "This file target has no atomic version guard."
        );
        assert_eq!(guard_unavailable().kind, FailureKind::InvalidInput);
        assert_eq!(
            step_unavailable().code,
            "RECORD_ATTACHMENT_BIND_UNSUPPORTED"
        );
        assert_eq!(
            step_unavailable().message,
            "This record does not support standalone document binding."
        );
        assert_eq!(step_unavailable().kind, FailureKind::InvalidInput);
    }

    #[test]
    fn result_wire_shape_is_the_retained_bind_result() {
        let result = GenericBindResult {
            set_id: "set-1".into(),
            version: 4,
            manifest: vec![FieldBindManifestItem {
                link_id: "link-1".into(),
                source_id: "file-1".into(),
                purpose_key: "manual".into(),
                checksum_sha256: "a".repeat(64),
                media_type: "application/pdf".into(),
                bytes: 10,
            }],
        };
        let value = serde_json::to_value(&result).unwrap();
        assert_eq!(value["setId"], "set-1");
        assert_eq!(value["version"], 4);
        assert_eq!(value["manifest"][0]["linkId"], "link-1");
        assert_eq!(value["manifest"][0]["sourceId"], "file-1");
        assert_eq!(value["manifest"][0]["purposeKey"], "manual");
        assert_eq!(value["manifest"][0]["checksumSha256"], "a".repeat(64));
        assert_eq!(value["manifest"][0]["mediaType"], "application/pdf");
        assert_eq!(value["manifest"][0]["bytes"], 10);
        // Round-trips as the receipt result the ledger stores.
        let back: GenericBindResult = serde_json::from_value(value).unwrap();
        assert_eq!(back, result);
    }

    #[test]
    fn command_input_is_byte_identical_to_the_retained_receipt_input() {
        assert_eq!(
            command_input("set-1", 3).unwrap(),
            r#"{"setId":"set-1","expectedTargetVersion":3}"#
        );
        // Quotes/backslashes in the set id stay JSON-escaped.
        assert_eq!(
            command_input("we\"ird\\set", 1).unwrap(),
            r#"{"setId":"we\"ird\\set","expectedTargetVersion":1}"#
        );
    }

    #[test]
    fn write_gate_matches_retained_compatibility_admission() {
        let live = |key: &str| match key {
            "ERPX_ATTACHMENTS_V2" => Some("true".to_owned()),
            _ => None,
        };
        let rollback = |key: &str| match key {
            "ERPX_ATTACHMENTS_READ_ONLY" => Some("true".to_owned()),
            _ => None,
        };
        let off = |_: &str| None;
        // Plain bind requires v2; compatibility bind is admitted live.
        assert!(require_generic_bind_write(false, &live).is_ok());
        assert!(require_generic_bind_write(true, &live).is_ok());
        assert_eq!(
            require_generic_bind_write(false, &rollback)
                .err()
                .unwrap()
                .code,
            "ATTACHMENTS_DISABLED"
        );
        let refused = require_generic_bind_write(true, &rollback).unwrap_err();
        assert_eq!(refused.code, "ATTACHMENTS_READ_ONLY");
        assert_eq!(refused.kind, FailureKind::Unavailable);
        assert!(require_generic_bind_write(false, &off).is_err());
        assert!(require_generic_bind_write(true, &off).is_ok());
    }

    #[test]
    fn changed_carries_the_retained_conflict() {
        let error = changed();
        assert_eq!(error.code, "ATTACHMENT_SET_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            error.message,
            "The original file binding changed. Refresh before retrying."
        );
    }
}
