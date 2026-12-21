use erpx_identity_access_server::public::field_sharing::{
    CommandEnvelope, CommandIntent, FieldClass, FieldSharingKey, ProjectedField,
    PublicationRegistry, PublishedField, SharingDisposition, cross_company_forbidden,
    field_not_registered, field_not_shareable, field_policy_not_effective,
    field_publication_invalid, field_purpose_denied, publication_binding_invalid,
    snapshot_invalid, snapshot_stale, transport_invalid,
};
use crate::pair_command_transport::{
    PairChargeTargetWire, PairCommandEnvelopeWire, charge_payload_hash, charge_target_domain,
    domain_target_wire, envelope_from_wire, envelope_wire_with_target,
};
use erpx_catalog::{RingSeal, SealKey, SealPort, VerifyingKey};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, RecordId};

pub const MASKED_VALUE: i64 = 0;
pub const SEAL_DOMAIN: &[u8] = b"erpx-pair-envelope-v1";

pub fn mask_fields(
    registry: &PublicationRegistry,
    purpose: &str,
    now: i64,
    fields: &[ProjectedField<i64>],
) -> Result<Vec<ProjectedField<i64>>, BusinessError> {
    if fields.is_empty() {
        return Err(field_not_registered());
    }
    require_current_registry(registry, now)?;
    let mut seen = Vec::with_capacity(fields.len());
    let mut masked = Vec::with_capacity(fields.len());
    for field in fields {
        if seen.contains(&field.key) {
            return Err(field_publication_invalid());
        }
        seen.push(field.key.clone());
        let entry = registry_entry(registry, &field.key, purpose, now)?;
        let shareable_masked = entry.sharing == SharingDisposition::ShareableMasked;
        if field.masked != shareable_masked {
            return Err(field_publication_invalid());
        }
        masked.push(ProjectedField {
            key: field.key.clone(),
            value: if shareable_masked {
                MASKED_VALUE
            } else {
                field.value
            },
            masked: shareable_masked,
        });
    }
    Ok(masked)
}

pub fn mask_envelope(
    registry: &PublicationRegistry,
    envelope: &CommandEnvelope,
    now: i64,
) -> Result<CommandEnvelope, BusinessError> {
    envelope.validate()?;
    require_registry_binding(
        registry,
        &envelope.pair_id,
        &envelope.company_id,
        &envelope.grant_revision,
    )?;
    let fields = mask_fields(registry, &envelope.purpose, now, &envelope.fields)?;
    let target_wire = envelope.target.as_ref().map(domain_target_wire);
    let payload_hash = charge_payload_hash(
        &envelope.pair_id,
        &envelope.package_id,
        &envelope.kind,
        &envelope.purpose,
        &fields,
        target_wire.as_ref(),
    )?;
    let mut masked = envelope.clone();
    masked.payload_hash = payload_hash;
    masked.fields = fields;
    masked.validate()?;
    Ok(masked)
}

pub fn mask_intent(
    registry: &PublicationRegistry,
    intent: &CommandIntent,
    now: i64,
) -> Result<CommandIntent, BusinessError> {
    intent.validate()?;
    require_registry_binding(
        registry,
        &intent.pair_id,
        &intent.company_id,
        &intent.grant_revision,
    )?;
    let fields = mask_fields(registry, &intent.purpose, now, &intent.fields)?;
    let target_wire = intent.target.as_ref().map(domain_target_wire);
    let payload_hash = charge_payload_hash(
        &intent.pair_id,
        &intent.package_id,
        &intent.kind,
        &intent.purpose,
        &fields,
        target_wire.as_ref(),
    )?;
    let mut masked = intent.clone();
    masked.payload_hash = payload_hash;
    masked.fields = fields;
    masked.validate()?;
    Ok(masked)
}

pub fn seal_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PAIR_ENVELOPE_SEAL_INVALID",
        "The sealed pair envelope is invalid.",
    )
}

fn canonical_wire(wire: &PairCommandEnvelopeWire) -> Result<Vec<u8>, BusinessError> {
    let mut bare = wire.clone();
    bare.seal = None;
    serde_json::to_vec(&bare).map_err(|_| seal_invalid())
}

pub fn seal_envelope(
    registry: &PublicationRegistry,
    envelope: &CommandEnvelope,
    now: i64,
    key: &SealKey,
) -> Result<PairCommandEnvelopeWire, BusinessError> {
    seal_envelope_targeted(registry, envelope, now, key, None)
}

pub fn seal_envelope_targeted(
    registry: &PublicationRegistry,
    envelope: &CommandEnvelope,
    now: i64,
    key: &SealKey,
    target: Option<&PairChargeTargetWire>,
) -> Result<PairCommandEnvelopeWire, BusinessError> {
    if let Some(target) = target {
        target.validate()?;
    }
    let mut source = envelope.clone();
    if let Some(param) = target {
        let env_wire = source.target.as_ref().map(domain_target_wire);
        if let Some(env_wire) = env_wire {
            if env_wire != *param {
                return Err(transport_invalid());
            }
        } else {
            source.target = Some(charge_target_domain(param));
        }
    }
    let masked = mask_envelope(registry, &source, now)?;
    let mut wire = envelope_wire_with_target(&masked, target);
    let bytes = canonical_wire(&wire)?;
    let signature = RingSeal
        .sign(key, SEAL_DOMAIN, &bytes)
        .map_err(|_| seal_invalid())?;
    wire.seal = Some(hex::encode(signature));
    Ok(wire)
}

pub fn seal_wire_targeted(
    registry: &PublicationRegistry,
    envelope: &CommandEnvelope,
    now: i64,
    target: Option<&PairChargeTargetWire>,
    key: &SealKey,
) -> Result<PairCommandEnvelopeWire, BusinessError> {
    seal_envelope_targeted(registry, envelope, now, key, target)
}

pub fn verify_sealed_envelope(
    registry: &PublicationRegistry,
    wire: &PairCommandEnvelopeWire,
    now: i64,
    verifying: &VerifyingKey,
) -> Result<CommandEnvelope, BusinessError> {
    Ok(verify_sealed_envelope_targeted(registry, wire, now, verifying)?.0)
}

pub fn verify_sealed_envelope_targeted(
    registry: &PublicationRegistry,
    wire: &PairCommandEnvelopeWire,
    now: i64,
    verifying: &VerifyingKey,
) -> Result<(CommandEnvelope, Option<PairChargeTargetWire>), BusinessError> {
    let seal = wire.seal.as_ref().ok_or_else(seal_invalid)?;
    let signature = hex::decode(seal).map_err(|_| seal_invalid())?;
    if signature.len() != 64 {
        return Err(seal_invalid());
    }
    let bytes = canonical_wire(wire)?;
    RingSeal
        .verify(verifying, SEAL_DOMAIN, &bytes, &signature)
        .map_err(|_| seal_invalid())?;
    let envelope = envelope_from_wire(wire)?;
    envelope.validate()?;
    verify_masked_envelope(registry, &envelope, now)?;
    if let Some(target) = &wire.target {
        target.validate()?;
    }
    Ok((envelope, wire.target.clone()))
}

pub fn verify_masked_envelope(
    registry: &PublicationRegistry,
    envelope: &CommandEnvelope,
    now: i64,
) -> Result<(), BusinessError> {
    envelope.validate()?;
    require_current_registry(registry, now)?;
    require_registry_binding(
        registry,
        &envelope.pair_id,
        &envelope.company_id,
        &envelope.grant_revision,
    )?;
    if envelope.fields.is_empty() {
        return Err(field_not_registered());
    }
    if has_duplicate_fields(&envelope.fields) {
        return Err(field_publication_invalid());
    }
    for field in &envelope.fields {
        let entry = registry_entry(registry, &field.key, &envelope.purpose, now)?;
        let shareable_masked = entry.sharing == SharingDisposition::ShareableMasked;
        if field.masked != shareable_masked {
            return Err(field_publication_invalid());
        }
        if field.masked && field.value != MASKED_VALUE {
            return Err(field_publication_invalid());
        }
    }
    let target_wire = envelope.target.as_ref().map(domain_target_wire);
    let recomputed = charge_payload_hash(
        &envelope.pair_id,
        &envelope.package_id,
        &envelope.kind,
        &envelope.purpose,
        &envelope.fields,
        target_wire.as_ref(),
    )?;
    if recomputed != envelope.payload_hash {
        return Err(field_publication_invalid());
    }
    Ok(())
}

fn require_current_registry(
    registry: &PublicationRegistry,
    now: i64,
) -> Result<(), BusinessError> {
    registry.freshness.validate()?;
    if registry.freshness.source_installation_id != registry.source_installation_id {
        return Err(publication_binding_invalid());
    }
    if now >= registry.freshness.fresh_until {
        return Err(snapshot_stale());
    }
    if registry.freshness.captured_at > now {
        return Err(snapshot_invalid());
    }
    Ok(())
}

fn require_registry_binding(
    registry: &PublicationRegistry,
    pair_id: &RecordId,
    company_id: &CompanyId,
    grant_revision: &str,
) -> Result<(), BusinessError> {
    if registry.pair_id != *pair_id {
        return Err(publication_binding_invalid());
    }
    if registry.company_id != *company_id {
        return Err(cross_company_forbidden());
    }
    if registry.grant_revision != grant_revision {
        return Err(policy_stale());
    }
    Ok(())
}

fn policy_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SHARING_POLICY_STALE",
        "This field sharing policy is not at the current grant revision.",
    )
}

fn has_duplicate_fields(fields: &[ProjectedField<i64>]) -> bool {
    let mut seen = Vec::with_capacity(fields.len());
    for field in fields {
        if seen.contains(&field.key) {
            return true;
        }
        seen.push(field.key.clone());
    }
    false
}

fn registry_entry<'a>(
    registry: &'a PublicationRegistry,
    key: &FieldSharingKey,
    purpose: &str,
    now: i64,
) -> Result<&'a PublishedField, BusinessError> {
    let mut matched: Option<&PublishedField> = None;
    for entry in &registry.fields {
        if entry.key == *key {
            if matched.is_some() {
                return Err(field_not_registered());
            }
            matched = Some(entry);
        }
    }
    let entry = matched.ok_or_else(field_not_registered)?;
    if entry.kind != FieldClass::Normal {
        return Err(field_not_shareable());
    }
    if entry.sharing == SharingDisposition::NotShareable {
        return Err(field_not_shareable());
    }
    if entry.purpose != purpose {
        return Err(field_purpose_denied());
    }
    if entry.effective_at > now {
        return Err(field_policy_not_effective());
    }
    entry.validate()?;
    Ok(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::field_sharing::{
        InstallationId, SnapshotFreshness, command_payload_hash,
    };
    use erpx_platform_shared_server::public::{CompanyId, RecordId};
    use serde::Serialize;

    const RAW: i64 = 987_654_321;
    const SHARED: i64 = 424_242;

    fn key(field_id: &str) -> FieldSharingKey {
        FieldSharingKey {
            app_id: "crm".to_owned(),
            module_id: "crm".to_owned(),
            record_type: "lead".to_owned(),
            field_id: field_id.to_owned(),
        }
    }

    fn entry(
        field_id: &str,
        sharing: SharingDisposition,
        kind: FieldClass,
    ) -> PublishedField {
        PublishedField {
            key: key(field_id),
            sharing,
            purpose: "contact".to_owned(),
            kind,
            effective_at: 150,
        }
    }

    fn registry(fields: Vec<PublishedField>) -> PublicationRegistry {
        PublicationRegistry {
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            source_installation_id: InstallationId::new("install-a").unwrap(),
            target_installation_id: InstallationId::new("install-b").unwrap(),
            grant_revision: "a".repeat(64),
            freshness: SnapshotFreshness {
                source_installation_id: InstallationId::new("install-a").unwrap(),
                version: 1,
                captured_at: 100,
                fresh_until: i64::MAX / 2,
                digest: "e".repeat(64),
            },
            fields,
        }
    }

    fn field(field_id: &str, value: i64, masked: bool) -> ProjectedField<i64> {
        ProjectedField {
            key: key(field_id),
            value,
            masked,
        }
    }

    fn pair_fields() -> Vec<ProjectedField<i64>> {
        vec![
            field("lead.contact_name", SHARED, false),
            field("lead.contact_detail", RAW, true),
        ]
    }

    fn pair_registry() -> PublicationRegistry {
        registry(vec![
            entry(
                "lead.contact_name",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_detail",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ])
    }

    fn envelope(fields: Vec<ProjectedField<i64>>) -> CommandEnvelope {
        CommandEnvelope {
            command_id: "cmd-0001".to_owned(),
            pair_id: RecordId::new("pair-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            package_id: "crm".to_owned(),
            kind: "sync_lead".to_owned(),
            purpose: "contact".to_owned(),
            payload_hash: command_payload_hash(
                &RecordId::new("pair-1").unwrap(),
                "crm",
                "sync_lead",
                "contact",
                &fields,
            )
            .unwrap(),
            grant_revision: "a".repeat(64),
            prepared_at: 200,
            fields,
            target: None,
        }
    }

    fn intent(fields: Vec<ProjectedField<i64>>) -> CommandIntent {
        let source = envelope(fields);
        CommandIntent {
            command_id: source.command_id,
            pair_id: source.pair_id,
            company_id: source.company_id,
            package_id: source.package_id,
            kind: source.kind,
            purpose: source.purpose,
            payload_hash: source.payload_hash,
            grant_revision: source.grant_revision,
            prepared_at: source.prepared_at,
            sent_at: Some(210),
            target: source.target.clone(),
            fields: source.fields,
        }
    }

    fn addressed(
        fields: Vec<ProjectedField<i64>>,
        target: &PairChargeTargetWire,
    ) -> CommandEnvelope {
        let mut addressed = envelope(fields);
        addressed.target = Some(crate::pair_command_transport::charge_target_domain(target));
        addressed.payload_hash = crate::pair_command_transport::charge_payload_hash(
            &addressed.pair_id,
            &addressed.package_id,
            &addressed.kind,
            &addressed.purpose,
            &addressed.fields,
            Some(target),
        )
        .unwrap();
        addressed
    }

    #[derive(Serialize)]
    struct StoredField {
        app_id: String,
        module_id: String,
        record_type: String,
        field_id: String,
        value: i64,
        masked: bool,
    }

    fn queue_row(masked: &CommandIntent) -> String {
        let stored: Vec<StoredField> = masked
            .fields
            .iter()
            .map(|field| StoredField {
                app_id: field.key.app_id.clone(),
                module_id: field.key.module_id.clone(),
                record_type: field.key.record_type.clone(),
                field_id: field.key.field_id.clone(),
                value: field.value,
                masked: field.masked,
            })
            .collect();
        serde_json::to_string(&stored).unwrap()
    }

    fn err_text(error: &BusinessError) -> String {
        format!("{error:?} {error}")
    }

    #[test]
    fn masked_field_crosses_only_as_redacted_marker_and_shareable_verbatim() {
        let fields = pair_fields();
        let masked = mask_fields(&pair_registry(), "contact", 200, &fields).unwrap();
        assert_eq!(masked.len(), 2);
        assert_eq!(masked[0].key.field_id, "lead.contact_name");
        assert_eq!(masked[0].value, SHARED);
        assert!(!masked[0].masked);
        assert_eq!(masked[1].key.field_id, "lead.contact_detail");
        assert_eq!(masked[1].value, MASKED_VALUE);
        assert!(masked[1].masked);
        assert_eq!(fields[1].value, RAW);
        let logged = format!("{masked:?}");
        assert!(!logged.contains(&RAW.to_string()), "{logged}");
        assert!(logged.contains(&SHARED.to_string()), "{logged}");
    }

    #[test]
    fn envelope_wire_and_queue_row_carry_no_raw_masked_bytes() {
        let source = envelope(pair_fields());
        let masked = mask_envelope(&pair_registry(), &source, 200).unwrap();
        assert_ne!(masked.payload_hash, source.payload_hash);
        assert_eq!(
            masked.payload_hash,
            command_payload_hash(
                &masked.pair_id,
                &masked.package_id,
                &masked.kind,
                &masked.purpose,
                &masked.fields,
            )
            .unwrap()
        );
        masked.validate().unwrap();
        let wire = serde_json::to_string(&crate::pair_command_transport::envelope_wire(&masked))
            .unwrap();
        assert!(!wire.contains(&RAW.to_string()), "{wire}");
        assert!(wire.contains(&SHARED.to_string()), "{wire}");
        assert!(wire.contains("\"value\":0,\"masked\":true"), "{wire}");
        let masked_intent = mask_intent(&pair_registry(), &intent(pair_fields()), 200).unwrap();
        let row = queue_row(&masked_intent);
        assert!(!row.contains(&RAW.to_string()), "{row}");
        assert!(row.contains(&SHARED.to_string()), "{row}");
        assert!(row.contains("\"value\":0,\"masked\":true"), "{row}");
        assert!(!format!("{masked:?}").contains(&RAW.to_string()));
        assert!(!format!("{masked_intent:?}").contains(&RAW.to_string()));
        assert_eq!(mask_envelope(&pair_registry(), &masked, 200).unwrap(), masked);
    }

    #[test]
    fn masked_intent_recomputes_hash_and_preserves_identity() {
        let masked = mask_intent(&pair_registry(), &intent(pair_fields()), 200).unwrap();
        assert_eq!(masked.command_id, "cmd-0001");
        assert_eq!(masked.pair_id.as_str(), "pair-1");
        assert_eq!(masked.company_id.as_str(), "company-1");
        assert_eq!(masked.package_id, "crm");
        assert_eq!(masked.kind, "sync_lead");
        assert_eq!(masked.purpose, "contact");
        assert_eq!(masked.grant_revision, "a".repeat(64));
        assert_eq!(masked.prepared_at, 200);
        assert_eq!(masked.sent_at, Some(210));
        assert_eq!(masked.fields[0].value, SHARED);
        assert_eq!(masked.fields[1].value, MASKED_VALUE);
        assert!(masked.fields[1].masked);
        assert_eq!(
            masked.payload_hash,
            command_payload_hash(
                &masked.pair_id,
                &masked.package_id,
                &masked.kind,
                &masked.purpose,
                &masked.fields,
            )
            .unwrap()
        );
        masked.validate().unwrap();
    }

    #[test]
    fn unregistered_field_is_denied_at_mask_step_without_raw_in_error() {
        let registry = registry(vec![entry(
            "lead.contact_name",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        let error = mask_fields(
            &registry,
            "contact",
            200,
            &[field("lead.contact_detail", RAW, true)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = mask_fields(&registry, "contact", 200, &[]).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
    }

    #[test]
    fn private_core_and_not_shareable_fields_are_denied_at_mask_step() {
        for (field_id, sharing, kind) in [
            (
                "lead.brief",
                SharingDisposition::Shareable,
                FieldClass::Private,
            ),
            (
                "lead.system_key",
                SharingDisposition::Shareable,
                FieldClass::Core,
            ),
            (
                "lead.contact_detail",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            ),
        ] {
            let registry = registry(vec![entry(field_id, sharing, kind)]);
            let error =
                mask_fields(&registry, "contact", 200, &[field(field_id, RAW, false)])
                    .unwrap_err();
            assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE", "{field_id}");
            assert!(!err_text(&error).contains(&RAW.to_string()), "{field_id}");
        }
    }

    #[test]
    fn purpose_and_effective_date_mismatches_are_denied_at_mask_step() {
        let error = mask_fields(
            &pair_registry(),
            "marketing",
            200,
            &[field("lead.contact_name", SHARED, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_PURPOSE_DENIED");
        assert!(!err_text(&error).contains(&SHARED.to_string()));
        let mut future = entry(
            "lead.contact_name",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        );
        future.effective_at = 300;
        let registry = registry(vec![future]);
        let error = mask_fields(
            &registry,
            "contact",
            200,
            &[field("lead.contact_name", SHARED, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_NOT_EFFECTIVE");
        let masked = mask_fields(
            &registry,
            "contact",
            300,
            &[field("lead.contact_name", SHARED, false)],
        )
        .unwrap();
        assert_eq!(masked[0].value, SHARED);
    }

    #[test]
    fn inconsistent_ambiguous_and_duplicate_fields_are_denied_at_mask_step() {
        let error = mask_fields(
            &pair_registry(),
            "contact",
            200,
            &[field("lead.contact_detail", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = mask_fields(
            &pair_registry(),
            "contact",
            200,
            &[field("lead.contact_name", SHARED, true)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        let ambiguous = registry(vec![
            entry(
                "lead.contact_name",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_name",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &ambiguous,
            "contact",
            200,
            &[field("lead.contact_name", SHARED, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        let error = mask_fields(
            &pair_registry(),
            "contact",
            200,
            &[
                field("lead.contact_name", SHARED, false),
                field("lead.contact_name", SHARED, false),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
    }

    fn sender_key() -> erpx_catalog::SealKey {
        RingSeal.from_seed(&[7u8; 32]).unwrap()
    }

    #[test]
    fn sealed_wire_masks_raw_and_verifies_round_trip() {
        let source = envelope(pair_fields());
        let key = sender_key();
        let wire = seal_envelope(&pair_registry(), &source, 200, &key).unwrap();
        let seal = wire.seal.clone().unwrap();
        assert_eq!(seal.len(), 128);
        let body = serde_json::to_string(&wire).unwrap();
        assert!(!body.contains(&RAW.to_string()), "{body}");
        assert!(body.contains(&SHARED.to_string()), "{body}");
        assert!(body.contains("\"value\":0,\"masked\":true"), "{body}");
        let admitted =
            verify_sealed_envelope(&pair_registry(), &wire, 200, &key.verifying_key()).unwrap();
        assert_eq!(admitted.fields[0].value, SHARED);
        assert!(!admitted.fields[0].masked);
        assert_eq!(admitted.fields[1].value, MASKED_VALUE);
        assert!(admitted.fields[1].masked);
        assert_eq!(admitted, mask_envelope(&pair_registry(), &source, 200).unwrap());
        let again = seal_envelope(&pair_registry(), &source, 200, &key).unwrap();
        assert_eq!(again, wire);
    }

    #[test]
    fn sealed_wire_rejects_tamper_wrong_key_and_unsigned() {
        let key = sender_key();
        let mut wire = seal_envelope(&pair_registry(), &envelope(pair_fields()), 200, &key).unwrap();
        let mut tampered = wire.clone();
        tampered.fields[0].value = SHARED + 1;
        let error =
            verify_sealed_envelope(&pair_registry(), &tampered, 200, &key.verifying_key())
                .unwrap_err();
        assert_eq!(error.code, "PAIR_ENVELOPE_SEAL_INVALID");
        let attacker = RingSeal.from_seed(&[8u8; 32]).unwrap();
        let error =
            verify_sealed_envelope(&pair_registry(), &wire, 200, &attacker.verifying_key())
                .unwrap_err();
        assert_eq!(error.code, "PAIR_ENVELOPE_SEAL_INVALID");
        wire.seal = None;
        let error = verify_sealed_envelope(&pair_registry(), &wire, 200, &key.verifying_key())
            .unwrap_err();
        assert_eq!(error.code, "PAIR_ENVELOPE_SEAL_INVALID");
        let mut forged = seal_envelope(&pair_registry(), &envelope(pair_fields()), 200, &key).unwrap();
        let seal = forged.seal.clone().unwrap();
        let mut bytes = hex::decode(&seal).unwrap();
        bytes[0] ^= 1;
        forged.seal = Some(hex::encode(bytes));
        let error =
            verify_sealed_envelope(&pair_registry(), &forged, 200, &key.verifying_key())
                .unwrap_err();
        assert_eq!(error.code, "PAIR_ENVELOPE_SEAL_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn sealed_wire_rejects_signed_plaintext_masked_value() {
        let key = sender_key();
        let mut wire = crate::pair_command_transport::envelope_wire(&envelope(pair_fields()));
        let bytes = canonical_wire(&wire).unwrap();
        wire.seal = Some(hex::encode(
            RingSeal.sign(&key, SEAL_DOMAIN, &bytes).unwrap(),
        ));
        let error = verify_sealed_envelope(&pair_registry(), &wire, 200, &key.verifying_key())
            .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn sealed_targeted_wire_verifies_and_tampered_target_fails() {
        let key = sender_key();
        let target = PairChargeTargetWire {
            property_id: "property-1".to_owned(),
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
        };
        let wire = seal_envelope_targeted(
            &pair_registry(),
            &addressed(pair_fields(), &target),
            200,
            &key,
            Some(&target),
        )
        .unwrap();
        let (admitted, admitted_target) = verify_sealed_envelope_targeted(
            &pair_registry(),
            &wire,
            200,
            &key.verifying_key(),
        )
        .unwrap();
        assert_eq!(admitted_target, Some(target.clone()));
        assert_eq!(
            verify_sealed_envelope(&pair_registry(), &wire, 200, &key.verifying_key()).unwrap(),
            admitted
        );
        let mut tampered = wire.clone();
        tampered.target.as_mut().unwrap().account_id = "account-3".to_owned();
        let error = verify_sealed_envelope_targeted(
            &pair_registry(),
            &tampered,
            200,
            &key.verifying_key(),
        )
        .unwrap_err();
        assert_eq!(error.code, "PAIR_ENVELOPE_SEAL_INVALID");
        let legacy = seal_envelope(&pair_registry(), &envelope(pair_fields()), 200, &key).unwrap();
        let json = serde_json::to_string(&legacy).unwrap();
        assert!(!json.contains("\"target\""), "{json}");
        let (_, legacy_target) = verify_sealed_envelope_targeted(
            &pair_registry(),
            &legacy,
            200,
            &key.verifying_key(),
        )
        .unwrap();
        assert_eq!(legacy_target, None);
    }

    #[test]
    fn sealed_wire_targeted_round_trips_without_registry_and_rejects_tamper() {
        let key = sender_key();
        let target = PairChargeTargetWire {
            property_id: "property-1".to_owned(),
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
        };
        let source = addressed(vec![field("lead.contact_name", SHARED, false)], &target);
        let wire =
            seal_wire_targeted(&pair_registry(), &source, 200, Some(&target), &key).unwrap();
        assert_eq!(wire.target, Some(target.clone()));
        assert_eq!(wire.seal.as_ref().unwrap().len(), 128);
        let (admitted, admitted_target) = verify_sealed_envelope_targeted(
            &pair_registry(),
            &wire,
            200,
            &key.verifying_key(),
        )
        .unwrap();
        assert_eq!(admitted, source);
        assert_eq!(admitted_target, Some(target));
        let mut tampered = wire.clone();
        tampered.target.as_mut().unwrap().stay_id = "stay-3".to_owned();
        assert_eq!(
            verify_sealed_envelope_targeted(
                &pair_registry(),
                &tampered,
                200,
                &key.verifying_key()
            )
            .unwrap_err()
            .code,
            "PAIR_ENVELOPE_SEAL_INVALID"
        );
    }

    #[test]
    fn sealed_wire_targeted_masks_projected_raw_value() {
        let key = sender_key();
        let wire =
            seal_wire_targeted(&pair_registry(), &envelope(pair_fields()), 200, None, &key)
                .unwrap();
        let body = serde_json::to_string(&wire).unwrap();
        assert!(!body.contains(&RAW.to_string()), "{body}");
        assert!(body.contains("\"value\":0,\"masked\":true"), "{body}");
        let admitted =
            verify_sealed_envelope(&pair_registry(), &wire, 200, &key.verifying_key()).unwrap();
        assert_eq!(admitted.fields[1].value, MASKED_VALUE);
        assert!(admitted.fields[1].masked);
    }

    #[test]
    fn seal_step_denies_unregistered_without_raw_in_error() {
        let registry = registry(vec![entry(
            "lead.contact_name",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        let error = seal_envelope(
            &registry,
            &envelope(vec![field("lead.contact_detail", RAW, true)]),
            200,
            &sender_key(),
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn masked_envelope_admission_accepts_zero_and_rejects_raw() {
        let masked = mask_envelope(&pair_registry(), &envelope(pair_fields()), 200).unwrap();
        verify_masked_envelope(&pair_registry(), &masked, 200).unwrap();
        let error = verify_masked_envelope(&pair_registry(), &envelope(pair_fields()), 200).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn stale_snapshot_is_denied_at_mask_and_seal_steps() {
        let mut stale = pair_registry();
        stale.freshness.fresh_until = 200;
        let error = mask_fields(&stale, "contact", 200, &pair_fields()).unwrap_err();
        assert_eq!(error.code, "SNAPSHOT_STALE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let masked = mask_envelope(&pair_registry(), &envelope(pair_fields()), 200).unwrap();
        assert_eq!(masked.fields[0].value, SHARED);
        assert_eq!(
            verify_masked_envelope(&stale, &masked, 200).unwrap_err().code,
            "SNAPSHOT_STALE"
        );
        assert_eq!(
            seal_envelope(&stale, &envelope(pair_fields()), 200, &sender_key())
                .unwrap_err()
                .code,
            "SNAPSHOT_STALE"
        );
        let mut future = pair_registry();
        future.freshness.captured_at = 250;
        let error = mask_fields(&future, "contact", 200, &pair_fields()).unwrap_err();
        assert_eq!(error.code, "SNAPSHOT_FRESHNESS_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn mismatched_grant_pair_and_company_are_denied_at_masking_boundary() {
        let mut stale_grant = envelope(pair_fields());
        stale_grant.grant_revision = "b".repeat(64);
        let error = mask_envelope(&pair_registry(), &stale_grant, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_STALE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let mut stale_intent = intent(pair_fields());
        stale_intent.grant_revision = "b".repeat(64);
        assert_eq!(
            mask_intent(&pair_registry(), &stale_intent, 200)
                .unwrap_err()
                .code,
            "FIELD_SHARING_POLICY_STALE"
        );
        let mut other_pair = envelope(pair_fields());
        other_pair.pair_id = RecordId::new("pair-2").unwrap();
        assert_eq!(
            mask_envelope(&pair_registry(), &other_pair, 200)
                .unwrap_err()
                .code,
            "FIELD_PUBLICATION_BINDING_INVALID"
        );
        let mut other_company = envelope(pair_fields());
        other_company.company_id = CompanyId::new("company-2").unwrap();
        assert_eq!(
            mask_envelope(&pair_registry(), &other_company, 200)
                .unwrap_err()
                .code,
            "CROSS_COMPANY_PAIRING_FORBIDDEN"
        );
        let mut rebound = mask_envelope(&pair_registry(), &envelope(pair_fields()), 200).unwrap();
        rebound.grant_revision = "b".repeat(64);
        assert_eq!(
            verify_masked_envelope(&pair_registry(), &rebound, 200)
                .unwrap_err()
                .code,
            "FIELD_SHARING_POLICY_STALE"
        );
    }

    #[test]
    fn masked_admission_rejects_duplicate_fields_and_mismatched_hash() {
        let mut duplicated =
            mask_envelope(&pair_registry(), &envelope(pair_fields()), 200).unwrap();
        duplicated
            .fields
            .push(field("lead.contact_name", SHARED, false));
        assert_eq!(
            verify_masked_envelope(&pair_registry(), &duplicated, 200)
                .unwrap_err()
                .code,
            "FIELD_PUBLICATION_INVALID"
        );
        let mut raw_hash = mask_envelope(&pair_registry(), &envelope(pair_fields()), 200).unwrap();
        raw_hash.payload_hash = "f".repeat(64);
        let error = verify_masked_envelope(&pair_registry(), &raw_hash, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn sealed_wire_paths_reject_duplicate_field_keys() {
        let key = sender_key();
        let duplicated = envelope(vec![
            field("lead.contact_detail", MASKED_VALUE, true),
            field("lead.contact_detail", RAW, false),
        ]);
        let error =
            seal_wire_targeted(&pair_registry(), &duplicated, 200, None, &key).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let mut wire = crate::pair_command_transport::envelope_wire(&duplicated);
        let bytes = canonical_wire(&wire).unwrap();
        wire.seal = Some(hex::encode(
            RingSeal.sign(&key, SEAL_DOMAIN, &bytes).unwrap(),
        ));
        let error = verify_sealed_envelope(&pair_registry(), &wire, 200, &key.verifying_key())
            .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn targeted_seal_binds_supplied_target_when_envelope_target_absent() {
        let key = sender_key();
        let target = PairChargeTargetWire {
            property_id: "property-1".to_owned(),
            account_id: "account-2".to_owned(),
            stay_id: "stay-2".to_owned(),
        };
        let source = envelope(vec![field("lead.contact_name", SHARED, false)]);
        let wire =
            seal_envelope_targeted(&pair_registry(), &source, 200, &key, Some(&target)).unwrap();
        assert_eq!(wire.target, Some(target.clone()));
        let (admitted, admitted_target) = verify_sealed_envelope_targeted(
            &pair_registry(),
            &wire,
            200,
            &key.verifying_key(),
        )
        .unwrap();
        assert_eq!(admitted_target, Some(target.clone()));
        assert_eq!(
            admitted.target,
            Some(crate::pair_command_transport::charge_target_domain(&target))
        );
        assert_eq!(admitted.fields[0].value, SHARED);
        assert!(!admitted.fields[0].masked);
    }

    #[test]
    fn wire_seal_denies_stale_unmasked_value_after_policy_flip() {
        let key = sender_key();
        let stale = envelope(vec![field("lead.contact_detail", RAW, false)]);
        let error =
            seal_wire_targeted(&pair_registry(), &stale, 200, None, &key).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = seal_envelope(&pair_registry(), &stale, 200, &key).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn sealed_wire_signed_under_old_policy_fails_current_registry() {
        let key = sender_key();
        let old_registry = registry(vec![entry(
            "lead.contact_detail",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        let stale = envelope(vec![field("lead.contact_detail", RAW, false)]);
        let wire = seal_envelope(&old_registry, &stale, 200, &key).unwrap();
        assert!(serde_json::to_string(&wire)
            .unwrap()
            .contains(&RAW.to_string()));
        verify_sealed_envelope(&old_registry, &wire, 200, &key.verifying_key()).unwrap();
        let error =
            verify_sealed_envelope(&pair_registry(), &wire, 200, &key.verifying_key())
                .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }
}
