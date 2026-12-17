//! Pure Files-owned attachment command policy.
//!
//! These rules are transport- and persistence-independent. Owner/record
//! authorization remains a composition port; this module only validates the
//! request shape and the Files-owned link lifecycle.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::Digest;

pub const MIN_WITHDRAWAL_REASON_UNITS: usize = 3;
pub const MAX_WITHDRAWAL_REASON_UNITS: usize = 1000;
pub const MIN_COMMAND_KEY_BYTES: usize = 8;
pub const MAX_COMMAND_KEY_BYTES: usize = 180;

/// Owners that already expose a native intake/command surface. The generic
/// Files command must never become a second writer for those lifecycles.
pub fn has_native_owner_command(target_type: &str) -> bool {
    matches!(
        target_type,
        "field_service_visit" | "project" | "finance_journal" | "finance_payment"
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenericRecordBindKind {
    RecordDocument,
    PublicationSource,
}

impl GenericRecordBindKind {
    /// Classify the legacy operation after owner dispatch. The caller still
    /// authorizes the selected actor against the current target policy.
    /// `compatibility_adapter` selects the retained compatibility-bind
    /// dialect (TS `bindCompatibilityAttachmentSet`): `action` components
    /// are admitted as record-document kind and a non-brand `publication`
    /// component is the distinct 422 `PUBLICATION_SOURCE_UNSUPPORTED`.
    pub fn for_target_compat(
        target_type: &str,
        component_kind: &str,
        compatibility_adapter: bool,
    ) -> Result<Self, BusinessError> {
        if target_type == "project" {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "NATIVE_PROJECT_FILES_REQUIRED",
                "Project files are served by the native project file service.",
            ));
        }
        if target_type == "support_ticket" {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "SUPPORT_FILES_NATIVE_REQUIRED",
                "Support evidence is bound by the native Support command.",
            ));
        }
        match component_kind {
            "record" => Ok(Self::RecordDocument),
            "action" if compatibility_adapter => Ok(Self::RecordDocument),
            "publication" if compatibility_adapter => {
                if matches!(
                    target_type,
                    "holding_brand" | "branch_brand" | "company_storefront_brand"
                ) {
                    Ok(Self::PublicationSource)
                } else {
                    Err(BusinessError::invalid(
                        "PUBLICATION_SOURCE_UNSUPPORTED",
                        "This publication source requires an explicit domain binding workflow.",
                    ))
                }
            }
            "publication"
                if matches!(
                    target_type,
                    "holding_brand"
                        | "branch_brand"
                        | "company_storefront_brand"
                        | "pms_property"
                        | "pms_room_type"
                ) =>
            {
                Ok(Self::PublicationSource)
            }
            _ => Err(BusinessError::invalid(
                "ACTION_EVIDENCE_DOMAIN_BIND_REQUIRED",
                "Action, line and event evidence must bind inside its domain command.",
            )),
        }
    }

    /// Non-compatibility classification (the standalone record bind).
    pub fn for_target(target_type: &str, component_kind: &str) -> Result<Self, BusinessError> {
        Self::for_target_compat(target_type, component_kind, false)
    }

    pub fn binding_type_compat(self, compatibility_adapter: bool) -> &'static str {
        match self {
            Self::RecordDocument if compatibility_adapter => "legacy_upload_adapter",
            Self::RecordDocument => "record_document",
            Self::PublicationSource => "publication_source",
        }
    }

    pub fn binding_type(self) -> &'static str {
        self.binding_type_compat(false)
    }

    pub fn operation_compat(self, compatibility_adapter: bool) -> &'static str {
        match self {
            Self::RecordDocument if compatibility_adapter => "attachment.compatibility.bind",
            Self::RecordDocument => "attachment.record.bind",
            Self::PublicationSource if compatibility_adapter => {
                "attachment.publication-source.compatibility-bind"
            }
            Self::PublicationSource => "attachment.publication-source.bind",
        }
    }

    pub fn operation(self) -> &'static str {
        self.operation_compat(false)
    }

    pub fn bind_version(
        self,
        set_version: i64,
        expected_version: i64,
    ) -> Result<i64, BusinessError> {
        if set_version != expected_version {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "ATTACHMENT_SET_STALE",
                "Create a record-document set for the current record version.",
            ));
        }
        match self {
            Self::PublicationSource => Ok(expected_version),
            Self::RecordDocument => expected_version.checked_add(1).ok_or_else(|| {
                BusinessError::invalid("VALIDATION_FAILED", "Invalid record document bind.")
            }),
        }
    }
}

#[cfg(test)]
mod generic_binding_tests {
    use super::GenericRecordBindKind as Kind;

    #[test]
    fn keeps_publication_source_receipt_and_version_distinct_from_record_bind() {
        for target in [
            "holding_brand",
            "branch_brand",
            "company_storefront_brand",
            "pms_property",
            "pms_room_type",
        ] {
            let publication = Kind::for_target(target, "publication").unwrap();
            assert_eq!(
                publication.operation(),
                "attachment.publication-source.bind"
            );
            assert_eq!(publication.binding_type(), "publication_source");
            assert_eq!(publication.bind_version(7, 7).unwrap(), 7);
        }
        let record = Kind::for_target("legal_item", "record").unwrap();
        assert_eq!(record.operation(), "attachment.record.bind");
        assert_eq!(record.binding_type(), "record_document");
        assert_eq!(record.bind_version(7, 7).unwrap(), 8);
        assert_eq!(
            record.bind_version(7, 6).unwrap_err().code,
            "ATTACHMENT_SET_STALE"
        );
    }

    #[test]
    fn denies_support_and_requires_domain_binding_for_other_components() {
        assert_eq!(
            Kind::for_target("project", "record").unwrap_err().code,
            "NATIVE_PROJECT_FILES_REQUIRED"
        );
        assert_eq!(
            Kind::for_target("support_ticket", "record")
                .unwrap_err()
                .code,
            "SUPPORT_FILES_NATIVE_REQUIRED"
        );
        for component in ["action", "event", "line", "message", "publication"] {
            assert_eq!(
                Kind::for_target("legal_item", component).unwrap_err().code,
                "ACTION_EVIDENCE_DOMAIN_BIND_REQUIRED"
            );
        }
    }

    #[test]
    fn compat_adapter_selects_the_retained_compatibility_dialect() {
        // All four operation/binding-type cells (TS service.ts:674,681 vs
        // :706,713).
        let record = Kind::for_target_compat("legal_item", "record", true).unwrap();
        assert_eq!(
            record.operation_compat(true),
            "attachment.compatibility.bind"
        );
        assert_eq!(record.binding_type_compat(true), "legacy_upload_adapter");
        assert_eq!(record.operation_compat(false), "attachment.record.bind");
        assert_eq!(record.binding_type_compat(false), "record_document");
        assert_eq!(record.bind_version(7, 7).unwrap(), 8);
        for target in ["holding_brand", "branch_brand", "company_storefront_brand"] {
            let publication = Kind::for_target_compat(target, "publication", true).unwrap();
            assert_eq!(
                publication.operation_compat(true),
                "attachment.publication-source.compatibility-bind"
            );
            assert_eq!(publication.binding_type_compat(true), "publication_source");
            assert_eq!(
                publication.operation_compat(false),
                "attachment.publication-source.bind"
            );
            assert_eq!(publication.bind_version(7, 7).unwrap(), 7);
        }
        // The non-compat wrappers keep the standalone-bind dialect.
        assert_eq!(
            Kind::for_target("legal_item", "record")
                .unwrap()
                .operation(),
            "attachment.record.bind"
        );
    }

    #[test]
    fn compat_gate_admits_action_and_refuses_non_brand_publication() {
        // Legacy BIND rows include employee_request action sets.
        assert_eq!(
            Kind::for_target_compat("employee_request", "action", true).unwrap(),
            Kind::RecordDocument
        );
        // Non-brand publication is the distinct compat code, not the
        // action-evidence code — including PMS targets the record bind
        // admits as publication sources.
        for target in ["legal_item", "pms_property", "pms_room_type"] {
            let error = Kind::for_target_compat(target, "publication", true).unwrap_err();
            assert_eq!(error.code, "PUBLICATION_SOURCE_UNSUPPORTED", "{target}");
            assert_eq!(
                error.message,
                "This publication source requires an explicit domain binding workflow."
            );
            assert_eq!(
                error.kind,
                erpx_platform_shared_server::public::FailureKind::InvalidInput
            );
        }
        // Native-owner refusals are unchanged in compat mode.
        assert_eq!(
            Kind::for_target_compat("project", "record", true)
                .unwrap_err()
                .code,
            "NATIVE_PROJECT_FILES_REQUIRED"
        );
        assert_eq!(
            Kind::for_target_compat("support_ticket", "action", true)
                .unwrap_err()
                .code,
            "SUPPORT_FILES_NATIVE_REQUIRED"
        );
        // Line/event/message components stay domain-bound in both dialects.
        for component in ["event", "line", "message"] {
            assert_eq!(
                Kind::for_target_compat("legal_item", component, true)
                    .unwrap_err()
                    .code,
                "ACTION_EVIDENCE_DOMAIN_BIND_REQUIRED",
                "{component}"
            );
        }
    }
}

/// Read authority category of a non-native-command attachment target. The
/// composition root maps each category to the owner's current read port; this
/// is only the stable Files-side classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WithdrawOwnerAccess {
    /// The generic Files descriptor read gate (`records.read` plus the current
    /// Company/branch/department selection).
    RecordsRead,
    /// Branding read: `records.read`, the `brand` module and the exact
    /// holding/company/branch target identity.
    Brand,
    /// Legal read: `legal.read` and the current Files scope. Legal item
    /// membership/classification remains owned by the Legal record policy and
    /// is not duplicated by Files.
    Legal,
    /// Messaging read: `records.read`, the `collaboration` module and current
    /// conversation membership.
    Messaging,
    /// Customer portal read: the current staff customer-file permission. The
    /// external customer session authority remains owned by Customer Authority.
    Portal,
}

/// Classify a generic target for the owner read check. Unknown targets stay on
/// the generic Files descriptor gate rather than becoming owner-native writes.
pub fn withdraw_owner_access(target_type: &str) -> WithdrawOwnerAccess {
    match target_type {
        "holding_brand" | "branch_brand" | "company_storefront_brand" => WithdrawOwnerAccess::Brand,
        "legal_item" | "legal_external" => WithdrawOwnerAccess::Legal,
        "messaging_room" => WithdrawOwnerAccess::Messaging,
        "customer_access_binding" => WithdrawOwnerAccess::Portal,
        _ => WithdrawOwnerAccess::RecordsRead,
    }
}

/// JavaScript `String.prototype.trim` whitespace and line terminators.
fn is_js_whitespace(value: char) -> bool {
    matches!(
        value,
        '\u{0009}'..='\u{000d}'
            | '\u{0020}'
            | '\u{00a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

/// Match the TypeScript writer's `reason.trim()` and Unicode-scalar length policy so a
/// native retry is byte-for-byte the same audit payload.
pub fn normalize_withdrawal_reason(raw: &str) -> Result<String, BusinessError> {
    let text = raw.trim_matches(is_js_whitespace);
    let units = text.chars().count();
    if !(MIN_WITHDRAWAL_REASON_UNITS..=MAX_WITHDRAWAL_REASON_UNITS).contains(&units) {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "WITHDRAWAL_REASON_REQUIRED",
            "Explain why this file is being withdrawn.",
        ));
    }
    Ok(text.to_owned())
}

pub fn valid_command_key(key: &str) -> bool {
    (MIN_COMMAND_KEY_BYTES..=MAX_COMMAND_KEY_BYTES).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

/// Stable audit/replay identity, identical to the retained TypeScript writer.
pub fn withdrawal_event_id(company_id: &str, link_id: &str, key: &str) -> String {
    let hash = hex::encode(sha2::Sha256::digest(
        format!("{company_id}\0{link_id}\0{key}").as_bytes(),
    ));
    format!("attachment-withdraw-{}", &hash[..32])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WithdrawalDecision {
    Apply,
    Replay,
}

/// Files-owned link lifecycle. The caller proves current owner/holding/company
/// authority separately; draft links stay private to their creator.
pub fn withdrawal_decision(
    state: &str,
    creator: &str,
    withdrawn_by: Option<&str>,
    previous_reason: Option<&str>,
    actor: &str,
    reason: &str,
) -> Result<WithdrawalDecision, BusinessError> {
    if state == "bound" {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "BOUND_ATTACHMENT_IMMUTABLE",
            "Bound evidence cannot be withdrawn. Add a correction instead.",
        ));
    }
    if creator != actor {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ATTACHMENT_WITHDRAW_FORBIDDEN",
            "Only the person who staged this file may withdraw it.",
        ));
    }
    match state {
        "draft" => Ok(WithdrawalDecision::Apply),
        "withdrawn" if withdrawn_by == Some(actor) && previous_reason == Some(reason) => {
            Ok(WithdrawalDecision::Replay)
        }
        "withdrawn" => Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This file was withdrawn with a different command.",
        )),
        _ => Err(BusinessError::new(
            FailureKind::Conflict,
            "ATTACHMENT_LINK_LOCKED",
            "This file link is closed.",
        )),
    }
}
