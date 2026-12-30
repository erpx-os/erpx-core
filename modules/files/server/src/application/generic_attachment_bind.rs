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
//! unit: authorize via `GenericBindAuthorizePort` (blanket over
//! `AttachmentDispatcherPorts`), version guard/step via
//! `GenericBindVersionPort`, and the Workflow command authority
//! via the workflow crate's `PgCommandAuthority`. The executor in
//! `adapters::generic_attachment_bind` never opens a pool, commits
//! or mints a second command identity. Unbound compositions fail
//! closed through `NoGenericBindVersionPort` with the retained
//! terminal refusals.
use crate::domain::attachment_features::{
    AttachmentEnvironment, attachments_v2_read_only, require_attachments_v2,
};
use crate::domain::field_visit_bind::FieldBindManifestItem;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};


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
