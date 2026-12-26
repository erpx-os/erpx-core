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
const DEFAULT_FIELD_ID: &str = "*";

pub fn mask_fields(
    registry: &PublicationRegistry,
    purpose: &str,
    now: i64,
    fields: &[ProjectedField<i64>],
) -> Result<Vec<ProjectedField<i64>>, BusinessError> {
    mask_fields_at(registry, purpose, now, now, fields)
}

fn mask_fields_at(
    registry: &PublicationRegistry,
    purpose: &str,
    now: i64,
    prepared_at: i64,
    fields: &[ProjectedField<i64>],
) -> Result<Vec<ProjectedField<i64>>, BusinessError> {
    if fields.is_empty() {
        return Err(field_not_registered());
    }
    require_current_registry(registry, now)?;
    require_uniform_scope(fields)?;
    let mut seen: Vec<Vec<PathSeg>> = Vec::with_capacity(fields.len());
    for field in fields {
        let path = parse_field_path(&field.key.field_id)?;
        if seen.iter().any(|prior| paths_overlap(prior, &path)) {
            return Err(field_publication_invalid());
        }
        seen.push(path);
    }
    let mut masked = Vec::with_capacity(fields.len());
    for field in fields {
        let entry = registry_entry(registry, &field.key, purpose, now, prepared_at)?.1;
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
    require_prepared_current(envelope.prepared_at, now)?;
    require_package_scope(&envelope.package_id, &envelope.fields)?;
    let fields = mask_fields_at(
        registry,
        &envelope.purpose,
        now,
        envelope.prepared_at,
        &envelope.fields,
    )?;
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
    require_prepared_current(intent.prepared_at, now)?;
    require_package_scope(&intent.package_id, &intent.fields)?;
    let fields = mask_fields_at(
        registry,
        &intent.purpose,
        now,
        intent.prepared_at,
        &intent.fields,
    )?;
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
    require_prepared_current(envelope.prepared_at, now)?;
    require_package_scope(&envelope.package_id, &envelope.fields)?;
    for field in &envelope.fields {
        let entry = registry_entry(
            registry,
            &field.key,
            &envelope.purpose,
            now,
            envelope.prepared_at,
        )?
        .1;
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
    if registry.source_installation_id == registry.target_installation_id {
        return Err(publication_binding_invalid());
    }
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

fn require_uniform_scope(fields: &[ProjectedField<i64>]) -> Result<(), BusinessError> {
    if let Some(first) = fields.first() {
        if fields.iter().any(|field| {
            field.key.app_id != first.key.app_id
                || field.key.module_id != first.key.module_id
                || field.key.record_type != first.key.record_type
        }) {
            return Err(field_publication_invalid());
        }
    }
    Ok(())
}

fn require_package_scope(
    package_id: &str,
    fields: &[ProjectedField<i64>],
) -> Result<(), BusinessError> {
    require_uniform_scope(fields)?;
    if fields.iter().any(|field| field.key.app_id != package_id) {
        return Err(field_publication_invalid());
    }
    Ok(())
}

fn require_prepared_current(prepared_at: i64, now: i64) -> Result<(), BusinessError> {
    if prepared_at > now {
        return Err(field_publication_invalid());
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
    let mut seen: Vec<Vec<PathSeg>> = Vec::with_capacity(fields.len());
    for field in fields {
        let Ok(path) = parse_field_path(&field.key.field_id) else {
            return true;
        };
        if seen.iter().any(|prior| paths_overlap(prior, &path)) {
            return true;
        }
        seen.push(path);
    }
    false
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PathSeg {
    Name(String),
    Index(Option<u64>),
}

fn parse_field_path(field_id: &str) -> Result<Vec<PathSeg>, BusinessError> {
    if field_id.is_empty()
        || field_id.chars().count() > 200
        || field_id
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(field_publication_invalid());
    }
    let chars: Vec<char> = field_id.chars().collect();
    let mut segments = Vec::new();
    let mut index = 0;
    loop {
        let start = index;
        while index < chars.len()
            && chars[index] != '.'
            && chars[index] != '['
            && chars[index] != ']'
        {
            index += 1;
        }
        if index == start || (index < chars.len() && chars[index] == ']') {
            return Err(field_publication_invalid());
        }
        segments.push(PathSeg::Name(chars[start..index].iter().collect()));
        while index < chars.len() && chars[index] == '[' {
            index += 1;
            let start = index;
            while index < chars.len() && chars[index] != ']' {
                index += 1;
            }
            if index >= chars.len() {
                return Err(field_publication_invalid());
            }
            let content: String = chars[start..index].iter().collect();
            index += 1;
            if content.is_empty() {
                segments.push(PathSeg::Index(None));
            } else if content.bytes().all(|byte| byte.is_ascii_digit()) {
                let value: u64 = content.parse().map_err(|_| field_publication_invalid())?;
                segments.push(PathSeg::Index(Some(value)));
            } else {
                return Err(field_publication_invalid());
            }
        }
        if index >= chars.len() {
            break;
        }
        if chars[index] != '.' {
            return Err(field_publication_invalid());
        }
        index += 1;
        if index >= chars.len() {
            return Err(field_publication_invalid());
        }
    }
    Ok(segments)
}

fn path_segs_match(pattern: &PathSeg, value: &PathSeg) -> bool {
    match (pattern, value) {
        (PathSeg::Name(pattern), PathSeg::Name(value)) => pattern == value,
        (PathSeg::Index(None), PathSeg::Index(_)) | (PathSeg::Index(_), PathSeg::Index(None)) => {
            true
        }
        (PathSeg::Index(Some(pattern)), PathSeg::Index(Some(value))) => pattern == value,
        _ => false,
    }
}

fn paths_overlap(left: &[PathSeg], right: &[PathSeg]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right.iter()).all(|(left, right)| {
            match (left, right) {
                (PathSeg::Name(left), PathSeg::Name(right)) => left == right,
                (PathSeg::Index(_), PathSeg::Index(_)) => {
                    path_segs_match(left, right) || path_segs_match(right, left)
                }
                _ => false,
            }
        })
}

fn path_has_wildcard(path: &[PathSeg]) -> bool {
    path.iter()
        .any(|seg| matches!(seg, PathSeg::Index(None)))
}

fn path_covers(ancestor: &[PathSeg], descendant: &[PathSeg]) -> bool {
    ancestor.len() <= descendant.len()
        && ancestor
            .iter()
            .zip(descendant.iter())
            .all(|(left, right)| path_segs_match(left, right))
}

fn registry_entry<'a>(
    registry: &'a PublicationRegistry,
    key: &FieldSharingKey,
    purpose: &str,
    now: i64,
    prepared_at: i64,
) -> Result<(usize, &'a PublishedField), BusinessError> {
    let field_path = parse_field_path(&key.field_id)?;
    if path_has_wildcard(&field_path) {
        return Err(field_not_registered());
    }
    let mut matched: Option<(usize, &PublishedField)> = None;
    for (index, entry) in registry.fields.iter().enumerate() {
        if entry.key.app_id != key.app_id
            || entry.key.module_id != key.module_id
            || entry.key.record_type != key.record_type
        {
            continue;
        }
        let Ok(entry_path) = parse_field_path(&entry.key.field_id) else {
            continue;
        };
        if entry_path.len() != field_path.len()
            || !entry_path
                .iter()
                .zip(field_path.iter())
                .all(|(left, right)| path_segs_match(left, right))
        {
            continue;
        }
        if matched.is_some() {
            return Err(field_not_registered());
        }
        matched = Some((index, entry));
    }
    let (index, entry) = match matched {
        Some(matched) => matched,
        None => default_entry(registry, key)?,
    };
    if entry.kind != FieldClass::Normal {
        return Err(field_not_shareable());
    }
    if entry.sharing == SharingDisposition::NotShareable {
        return Err(field_not_shareable());
    }
    if entry.purpose != purpose {
        return Err(field_purpose_denied());
    }
    if entry.effective_at > now || entry.effective_at > prepared_at {
        return Err(field_policy_not_effective());
    }
    entry.validate()?;
    require_no_forbidden_relatives(registry, index, purpose, now, &field_path)?;
    Ok((index, entry))
}

fn default_entry<'a>(
    registry: &'a PublicationRegistry,
    key: &FieldSharingKey,
) -> Result<(usize, &'a PublishedField), BusinessError> {
    let mut matched: Option<(usize, &PublishedField)> = None;
    for (index, entry) in registry.fields.iter().enumerate() {
        if entry.key.field_id != DEFAULT_FIELD_ID
            || entry.key.app_id != key.app_id
            || entry.key.module_id != key.module_id
            || entry.key.record_type != key.record_type
        {
            continue;
        }
        if matched.is_some() {
            return Err(field_not_registered());
        }
        matched = Some((index, entry));
    }
    matched.ok_or_else(field_not_registered)
}

fn require_no_forbidden_relatives(
    registry: &PublicationRegistry,
    entry_index: usize,
    purpose: &str,
    now: i64,
    requested_path: &[PathSeg],
) -> Result<(), BusinessError> {
    let entry = &registry.fields[entry_index];
    let plain = entry.sharing == SharingDisposition::Shareable;
    for (index, relative) in registry.fields.iter().enumerate() {
        if index == entry_index
            || relative.key.app_id != entry.key.app_id
            || relative.key.module_id != entry.key.module_id
            || relative.key.record_type != entry.key.record_type
            || (!relative.purpose.is_empty() && relative.purpose != purpose)
            || relative.effective_at > now
        {
            continue;
        }
        let relative_path =
            parse_field_path(&relative.key.field_id).map_err(|_| field_not_shareable())?;
        let denied = relative.kind != FieldClass::Normal
            || relative.sharing == SharingDisposition::NotShareable;
        let divergent = relative.kind != FieldClass::Normal
            || relative.sharing != SharingDisposition::Shareable;
        let related = path_covers(requested_path, &relative_path)
            || path_covers(&relative_path, requested_path)
            || (divergent && relative.key.field_id == DEFAULT_FIELD_ID);
        if !related {
            continue;
        }
        if denied || (plain && divergent) {
            return Err(field_not_shareable());
        }
    }
    Ok(())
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
        SealKey::from_seed(&[7u8; 32]).unwrap()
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
        let attacker = SealKey::from_seed(&[8u8; 32]).unwrap();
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

    fn foreign_field() -> ProjectedField<i64> {
        ProjectedField {
            key: FieldSharingKey {
                app_id: "pos".to_owned(),
                module_id: "pos".to_owned(),
                record_type: "room_charge".to_owned(),
                field_id: "room_charge.amount".to_owned(),
            },
            value: RAW,
            masked: false,
        }
    }

    fn foreign_entry() -> PublishedField {
        PublishedField {
            key: foreign_field().key,
            sharing: SharingDisposition::Shareable,
            purpose: "contact".to_owned(),
            kind: FieldClass::Normal,
            effective_at: 150,
        }
    }

    fn wide_registry() -> PublicationRegistry {
        let mut wide = pair_registry();
        wide.fields.push(foreign_entry());
        wide.fields.push(PublishedField {
            key: FieldSharingKey {
                app_id: "crm".to_owned(),
                module_id: "crm".to_owned(),
                record_type: "invoice".to_owned(),
                field_id: "invoice.total".to_owned(),
            },
            sharing: SharingDisposition::Shareable,
            purpose: "contact".to_owned(),
            kind: FieldClass::Normal,
            effective_at: 150,
        });
        wide
    }

    #[test]
    fn widened_package_scope_is_denied_at_mask_seal_and_verify_steps() {
        let mut wrong_package = envelope(pair_fields());
        wrong_package.package_id = "pos".to_owned();
        let error = mask_envelope(&pair_registry(), &wrong_package, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error =
            seal_envelope(&pair_registry(), &wrong_package, 200, &sender_key()).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let mut wrong_intent = intent(pair_fields());
        wrong_intent.package_id = "pos".to_owned();
        let error = mask_intent(&pair_registry(), &wrong_intent, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        let fields = vec![field("lead.contact_name", SHARED, false), foreign_field()];
        let mut widened = envelope(fields);
        widened.payload_hash = command_payload_hash(
            &widened.pair_id,
            &widened.package_id,
            &widened.kind,
            &widened.purpose,
            &widened.fields,
        )
        .unwrap();
        let error = mask_envelope(&wide_registry(), &widened, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let mut rebound = mask_envelope(&pair_registry(), &envelope(pair_fields()), 200).unwrap();
        rebound.package_id = "pos".to_owned();
        let error = verify_masked_envelope(&pair_registry(), &rebound, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn mixed_record_and_module_scope_is_denied_without_fabricated_compatibility() {
        let invoice = ProjectedField {
            key: FieldSharingKey {
                app_id: "crm".to_owned(),
                module_id: "crm".to_owned(),
                record_type: "invoice".to_owned(),
                field_id: "invoice.total".to_owned(),
            },
            value: SHARED,
            masked: false,
        };
        let alone = mask_fields(&wide_registry(), "contact", 200, &[invoice.clone()]).unwrap();
        assert_eq!(alone[0].value, SHARED);
        let error = mask_fields(
            &wide_registry(),
            "contact",
            200,
            &[field("lead.contact_name", SHARED, false), invoice],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&SHARED.to_string()));
        let mut other_module = field("lead.contact_name", SHARED, false);
        other_module.key.module_id = "sales".to_owned();
        let mut module_registry = pair_registry();
        module_registry.fields.push(PublishedField {
            key: other_module.key.clone(),
            sharing: SharingDisposition::Shareable,
            purpose: "contact".to_owned(),
            kind: FieldClass::Normal,
            effective_at: 150,
        });
        let error = mask_fields(
            &module_registry,
            "contact",
            200,
            &[field("lead.contact_name", SHARED, false), other_module],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
    }

    #[test]
    fn future_prepared_and_pre_effective_preparation_are_denied_as_stale() {
        let mut future = envelope(pair_fields());
        future.prepared_at = 201;
        let error = mask_envelope(&pair_registry(), &future, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let mut future_intent = intent(pair_fields());
        future_intent.prepared_at = 201;
        assert_eq!(
            mask_intent(&pair_registry(), &future_intent, 200)
                .unwrap_err()
                .code,
            "FIELD_PUBLICATION_INVALID"
        );
        let mut pre_effective = envelope(pair_fields());
        pre_effective.prepared_at = 100;
        let error = mask_envelope(&pair_registry(), &pre_effective, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_NOT_EFFECTIVE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let mut backdated = mask_envelope(&pair_registry(), &envelope(pair_fields()), 200).unwrap();
        backdated.prepared_at = 100;
        assert_eq!(
            verify_masked_envelope(&pair_registry(), &backdated, 200)
                .unwrap_err()
                .code,
            "FIELD_SHARING_POLICY_NOT_EFFECTIVE"
        );
        backdated.prepared_at = 201;
        let error = verify_masked_envelope(&pair_registry(), &backdated, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn self_pair_registry_denied_at_mask_verify_and_seal() {
        let mut selfish = pair_registry();
        selfish.target_installation_id = selfish.source_installation_id.clone();
        let error = mask_fields(&selfish, "contact", 200, &pair_fields()).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_BINDING_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        assert_eq!(
            mask_envelope(&selfish, &envelope(pair_fields()), 200)
                .unwrap_err()
                .code,
            "FIELD_PUBLICATION_BINDING_INVALID"
        );
        let masked = mask_envelope(&pair_registry(), &envelope(pair_fields()), 200).unwrap();
        assert_eq!(
            verify_masked_envelope(&selfish, &masked, 200)
                .unwrap_err()
                .code,
            "FIELD_PUBLICATION_BINDING_INVALID"
        );
        assert_eq!(
            seal_envelope(&selfish, &envelope(pair_fields()), 200, &sender_key())
                .unwrap_err()
                .code,
            "FIELD_PUBLICATION_BINDING_INVALID"
        );
    }

    #[test]
    fn verify_denies_each_field_flip_without_value_leak() {
        let masked = mask_envelope(&pair_registry(), &envelope(pair_fields()), 200).unwrap();
        let mut purpose_flip = pair_registry();
        purpose_flip.fields[0].purpose = "marketing".to_owned();
        let error = verify_masked_envelope(&purpose_flip, &masked, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_PURPOSE_DENIED");
        assert!(!err_text(&error).contains(&SHARED.to_string()));
        let mut kind_flip = pair_registry();
        kind_flip.fields[0].kind = FieldClass::Core;
        let error = verify_masked_envelope(&kind_flip, &masked, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&SHARED.to_string()));
        let mut disposition_flip = pair_registry();
        disposition_flip.fields[0].sharing = SharingDisposition::NotShareable;
        let error = verify_masked_envelope(&disposition_flip, &masked, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&SHARED.to_string()));
    }

    #[test]
    fn removed_and_unrecognized_fields_denied_at_verify_after_policy_change() {
        let key = sender_key();
        let masked = mask_envelope(&pair_registry(), &envelope(pair_fields()), 200).unwrap();
        let wire = seal_envelope(&pair_registry(), &envelope(pair_fields()), 200, &key).unwrap();
        let mut without_detail = pair_registry();
        without_detail
            .fields
            .retain(|entry| entry.key.field_id != "lead.contact_detail");
        let error = verify_masked_envelope(&without_detail, &masked, 200).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert!(!err_text(&error).contains(&SHARED.to_string()));
        let error =
            verify_sealed_envelope(&without_detail, &wire, 200, &key.verifying_key()).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        let error = verify_masked_envelope(
            &pair_registry(),
            &envelope(vec![field("lead.unknown", RAW, false)]),
            200,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = mask_envelope(
            &pair_registry(),
            &envelope(vec![field("lead.unknown", RAW, false)]),
            200,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn sealed_wire_denied_after_masked_descendant_added_by_policy_change() {
        let key = sender_key();
        let sealed_under_old = registry(vec![
            entry(
                "lead.contact_detail",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let wire = seal_envelope(
            &sealed_under_old,
            &envelope(vec![field("lead.contact_detail", RAW, false)]),
            200,
            &key,
        )
        .unwrap();
        verify_sealed_envelope(&sealed_under_old, &wire, 200, &key.verifying_key()).unwrap();
        let flipped = registry(vec![
            entry(
                "lead.contact_detail",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let error =
            verify_sealed_envelope(&flipped, &wire, 200, &key.verifying_key()).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = mask_envelope(
            &flipped,
            &envelope(vec![field("lead.contact_detail", RAW, false)]),
            200,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn masking_leaves_source_envelope_and_intent_unchanged() {
        let source = envelope(pair_fields());
        let masked = mask_envelope(&pair_registry(), &source, 200).unwrap();
        assert_eq!(source.fields[1].value, RAW);
        assert!(source.fields[1].masked);
        assert_ne!(source.payload_hash, masked.payload_hash);
        let source_intent = intent(pair_fields());
        let masked_intent = mask_intent(&pair_registry(), &source_intent, 200).unwrap();
        assert_eq!(source_intent.fields[1].value, RAW);
        assert!(source_intent.fields[1].masked);
        assert_ne!(source_intent.payload_hash, masked_intent.payload_hash);
        assert_eq!(masked_intent.fields[1].value, MASKED_VALUE);
    }

    #[test]
    fn retention_exception_cannot_reveal_forbidden_nested_after_unlink() {
        let mut unlinked = registry(vec![
            entry(
                "lead.contact_detail",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_name",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let nested = field("lead.contact_detail.secret", RAW, false);
        let error = mask_fields(&unlinked, "contact", 200, &[nested.clone()]).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let sibling = mask_fields(
            &unlinked,
            "contact",
            200,
            &[field("lead.contact_name", SHARED, false)],
        )
        .unwrap();
        assert_eq!(sibling[0].value, SHARED);
        let masked_nested = registry(vec![
            entry(
                "lead.contact_detail",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let redacted = mask_fields(
            &masked_nested,
            "contact",
            200,
            &[field("lead.contact_detail.secret", RAW, true)],
        )
        .unwrap();
        assert_eq!(redacted[0].value, MASKED_VALUE);
        assert!(redacted[0].masked);
        let error = mask_envelope(&unlinked, &envelope(vec![nested.clone()]), 200).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = verify_masked_envelope(&unlinked, &envelope(vec![nested]), 200).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        for (sharing, kind) in [
            (SharingDisposition::NotShareable, FieldClass::Normal),
            (SharingDisposition::Shareable, FieldClass::Core),
            (SharingDisposition::Shareable, FieldClass::Private),
        ] {
            let revoked = registry(vec![
                entry("lead.contact_detail", sharing, kind),
                entry(
                    "lead.contact_detail.secret",
                    SharingDisposition::Shareable,
                    FieldClass::Normal,
                ),
            ]);
            let error = mask_fields(
                &revoked,
                "contact",
                200,
                &[field("lead.contact_detail.secret", RAW, false)],
            )
            .unwrap_err();
            assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
            assert!(!err_text(&error).contains(&RAW.to_string()));
        }
        for (sharing, kind) in [
            (SharingDisposition::Shareable, FieldClass::Core),
            (SharingDisposition::Shareable, FieldClass::Private),
            (SharingDisposition::NotShareable, FieldClass::Normal),
        ] {
            let nested_forbidden = registry(vec![
                entry(
                    "lead.contact_detail",
                    SharingDisposition::Shareable,
                    FieldClass::Normal,
                ),
                entry("lead.contact_detail.secret", sharing, kind),
            ]);
            let error = mask_fields(
                &nested_forbidden,
                "contact",
                200,
                &[field("lead.contact_detail", RAW, false)],
            )
            .unwrap_err();
            assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
            assert!(!err_text(&error).contains(&RAW.to_string()));
        }
        unlinked.target_installation_id = unlinked.source_installation_id.clone();
        let error = mask_fields(
            &unlinked,
            "contact",
            200,
            &[field("lead.contact_name", SHARED, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_BINDING_INVALID");
        assert!(!err_text(&error).contains(&SHARED.to_string()));
    }

    #[test]
    fn plain_parent_denied_when_masked_descendant_applies() {
        let divergent = registry(vec![
            entry(
                "lead.contact_detail",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &divergent,
            "contact",
            200,
            &[field("lead.contact_detail", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = mask_envelope(
            &divergent,
            &envelope(vec![field("lead.contact_detail", RAW, false)]),
            200,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = verify_masked_envelope(
            &divergent,
            &envelope(vec![field("lead.contact_detail", RAW, false)]),
            200,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let deep = registry(vec![
            entry(
                "lead.contact_detail",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_detail.secret.value",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &deep,
            "contact",
            200,
            &[field("lead.contact_detail", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
    }

    #[test]
    fn masked_child_alone_under_plain_parent_stays_fully_redacted() {
        let divergent = registry(vec![
            entry(
                "lead.contact_detail",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let redacted = mask_fields(
            &divergent,
            "contact",
            200,
            &[field("lead.contact_detail.secret", RAW, true)],
        )
        .unwrap();
        assert_eq!(redacted[0].value, MASKED_VALUE);
        assert!(redacted[0].masked);
    }

    #[test]
    fn divergent_relative_ignored_when_purpose_or_effective_time_excludes_it() {
        let mut other_purpose_child = entry(
            "lead.contact_detail.secret",
            SharingDisposition::ShareableMasked,
            FieldClass::Normal,
        );
        other_purpose_child.purpose = "marketing".to_owned();
        let allowed = registry(vec![
            entry(
                "lead.contact_detail",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            other_purpose_child,
        ]);
        let parent = mask_fields(
            &allowed,
            "contact",
            200,
            &[field("lead.contact_detail", RAW, false)],
        )
        .unwrap();
        assert_eq!(parent[0].value, RAW);
        assert!(!parent[0].masked);
        let mut future_child = entry(
            "lead.contact_detail.secret",
            SharingDisposition::ShareableMasked,
            FieldClass::Normal,
        );
        future_child.effective_at = 300;
        let allowed = registry(vec![
            entry(
                "lead.contact_detail",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            future_child,
        ]);
        let parent = mask_fields(
            &allowed,
            "contact",
            200,
            &[field("lead.contact_detail", RAW, false)],
        )
        .unwrap();
        assert_eq!(parent[0].value, RAW);
        let mut other_purpose_parent = entry(
            "lead.contact_detail",
            SharingDisposition::ShareableMasked,
            FieldClass::Normal,
        );
        other_purpose_parent.purpose = "marketing".to_owned();
        let allowed = registry(vec![
            other_purpose_parent,
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let child = mask_fields(
            &allowed,
            "contact",
            200,
            &[field("lead.contact_detail.secret", RAW, false)],
        )
        .unwrap();
        assert_eq!(child[0].value, RAW);
        assert!(!child[0].masked);
        let mut future_parent = entry(
            "lead.contact_detail",
            SharingDisposition::ShareableMasked,
            FieldClass::Normal,
        );
        future_parent.effective_at = 300;
        let allowed = registry(vec![
            future_parent,
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let child = mask_fields(
            &allowed,
            "contact",
            200,
            &[field("lead.contact_detail.secret", RAW, false)],
        )
        .unwrap();
        assert_eq!(child[0].value, RAW);
    }

    #[test]
    fn nested_array_payload_masks_each_element_and_seals_without_raw() {
        let reg = registry(vec![
            entry(
                "lead.items",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[].amount",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[].secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let payload = vec![
            field("lead.items[0].secret", RAW, true),
            field("lead.items[1].amount", SHARED, false),
            field("lead.items[2].secret", RAW, true),
        ];
        let masked = mask_fields(&reg, "contact", 200, &payload).unwrap();
        assert_eq!(masked[0].value, MASKED_VALUE);
        assert!(masked[0].masked);
        assert_eq!(masked[1].value, SHARED);
        assert!(!masked[1].masked);
        assert_eq!(masked[2].value, MASKED_VALUE);
        assert!(masked[2].masked);
        assert_eq!(payload[0].value, RAW);
        assert!(!format!("{masked:?}").contains(&RAW.to_string()));
        let masked_intent = mask_intent(&reg, &intent(payload.clone()), 200).unwrap();
        let row = queue_row(&masked_intent);
        assert!(!row.contains(&RAW.to_string()), "{row}");
        assert!(row.contains(&SHARED.to_string()), "{row}");
        assert_eq!(
            row.matches("\"value\":0,\"masked\":true").count(),
            2,
            "{row}"
        );
        let key = sender_key();
        let wire = seal_envelope(&reg, &envelope(payload), 200, &key).unwrap();
        let body = serde_json::to_string(&wire).unwrap();
        assert!(!body.contains(&RAW.to_string()), "{body}");
        assert_eq!(
            body.matches("\"value\":0,\"masked\":true").count(),
            2,
            "{body}"
        );
        let admitted = verify_sealed_envelope(&reg, &wire, 200, &key.verifying_key()).unwrap();
        assert_eq!(admitted.fields[0].value, MASKED_VALUE);
        assert!(admitted.fields[0].masked);
        assert_eq!(admitted.fields[1].value, SHARED);
        assert_eq!(admitted.fields[2].value, MASKED_VALUE);
        assert!(admitted.fields[2].masked);
    }

    #[test]
    fn nested_array_parent_and_unauthorized_array_fields_fail_closed() {
        let parent_reg = registry(vec![
            entry(
                "lead.items",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[].secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let parent = vec![field("lead.items", RAW, false)];
        let error = mask_fields(&parent_reg, "contact", 200, &parent).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        assert_eq!(
            mask_envelope(&parent_reg, &envelope(parent.clone()), 200)
                .unwrap_err()
                .code,
            "FIELD_SHARING_NOT_SHAREABLE"
        );
        assert_eq!(
            mask_intent(&parent_reg, &intent(parent.clone()), 200)
                .unwrap_err()
                .code,
            "FIELD_SHARING_NOT_SHAREABLE"
        );
        assert_eq!(
            verify_masked_envelope(&parent_reg, &envelope(parent), 200)
                .unwrap_err()
                .code,
            "FIELD_SHARING_NOT_SHAREABLE"
        );
        let concrete_reg = registry(vec![
            entry(
                "lead.items",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[2].secret",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &concrete_reg,
            "contact",
            200,
            &[field("lead.items", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let masked_parent = registry(vec![
            entry(
                "lead.items",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[].secret",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &masked_parent,
            "contact",
            200,
            &[field("lead.items[0].secret", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let sibling_reg = registry(vec![
            entry(
                "lead.items",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items2[].secret",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            ),
        ]);
        let allowed = mask_fields(
            &sibling_reg,
            "contact",
            200,
            &[field("lead.items", SHARED, false)],
        )
        .unwrap();
        assert_eq!(allowed[0].value, SHARED);
        let error = mask_fields(
            &parent_reg,
            "contact",
            200,
            &[field("lead.items[0].unknown", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = mask_intent(
            &parent_reg,
            &intent(vec![field("lead.items[0].unknown", RAW, false)]),
            200,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        for bad in [
            "lead.items[abc].secret",
            "lead.items[0.secret",
            "lead.items[-1].secret",
            "lead.items[0]extra",
            "lead..items",
            "lead.items[99999999999999999999999].secret",
        ] {
            let error =
                mask_fields(&parent_reg, "contact", 200, &[field(bad, RAW, true)]).unwrap_err();
            assert_eq!(error.code, "FIELD_PUBLICATION_INVALID", "{bad}");
            assert!(!err_text(&error).contains(&RAW.to_string()), "{bad}");
        }
        let ambiguous = registry(vec![
            entry(
                "lead.items[0].secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[].secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &ambiguous,
            "contact",
            200,
            &[field("lead.items[0].secret", RAW, true)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = mask_fields(
            &parent_reg,
            "contact",
            200,
            &[
                field("lead.items[0].secret", RAW, true),
                field("lead.items[00].secret", RAW, true),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let mut duplicated = mask_envelope(
            &parent_reg,
            &envelope(vec![field("lead.items[0].secret", RAW, true)]),
            200,
        )
        .unwrap();
        duplicated
            .fields
            .push(field("lead.items[00].secret", MASKED_VALUE, true));
        assert_eq!(
            verify_masked_envelope(&parent_reg, &duplicated, 200)
                .unwrap_err()
                .code,
            "FIELD_PUBLICATION_INVALID"
        );
    }

    #[test]
    fn nested_array_payload_wildcard_never_matches_concrete_registry() {
        let concrete = registry(vec![entry(
            "lead.items[2].secret",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        let error = mask_fields(
            &concrete,
            "contact",
            200,
            &[field("lead.items[].secret", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let wildcard = registry(vec![entry(
            "lead.items[].secret",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        let error = mask_fields(
            &wildcard,
            "contact",
            200,
            &[field("lead.items[].secret", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let masked = registry(vec![entry(
            "lead.items[].secret",
            SharingDisposition::ShareableMasked,
            FieldClass::Normal,
        )]);
        let concrete_ok = mask_fields(
            &masked,
            "contact",
            200,
            &[field("lead.items[0].secret", RAW, true)],
        )
        .unwrap();
        assert_eq!(concrete_ok[0].value, MASKED_VALUE);
        assert!(concrete_ok[0].masked);
        let error = mask_fields(
            &masked,
            "contact",
            200,
            &[
                field("lead.items[].secret", RAW, true),
                field("lead.items[0].secret", RAW, true),
            ],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let mut duplicated = mask_envelope(
            &masked,
            &envelope(vec![field("lead.items[0].secret", RAW, true)]),
            200,
        )
        .unwrap();
        duplicated
            .fields
            .push(field("lead.items[].secret", MASKED_VALUE, true));
        assert_eq!(
            verify_masked_envelope(&masked, &duplicated, 200)
                .unwrap_err()
                .code,
            "FIELD_PUBLICATION_INVALID"
        );
    }

    #[test]
    fn concrete_index_parent_denied_by_wildcard_masked_descendant() {
        let reg = registry(vec![
            entry(
                "lead.items[0]",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[].secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            entry(
                "lead.other",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let error =
            mask_fields(&reg, "contact", 200, &[field("lead.items[0]", RAW, false)])
                .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = verify_masked_envelope(
            &reg,
            &envelope(vec![field("lead.items[0]", RAW, false)]),
            200,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let allowed =
            mask_fields(&reg, "contact", 200, &[field("lead.other", SHARED, false)]).unwrap();
        assert_eq!(allowed[0].value, SHARED);
        assert!(!allowed[0].masked);
        let wildcard_entry = registry(vec![
            entry(
                "lead.items[].amount",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[0]",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &wildcard_entry,
            "contact",
            200,
            &[field("lead.items[0].amount", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn revoked_descendant_effective_after_preparation_denied_at_mask_and_verify() {
        let mut revoked_child = entry(
            "lead.contact_detail.secret",
            SharingDisposition::NotShareable,
            FieldClass::Normal,
        );
        revoked_child.effective_at = 250;
        let reg = registry(vec![
            entry(
                "lead.contact_detail",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            revoked_child,
        ]);
        let prepared = envelope(vec![field("lead.contact_detail", RAW, false)]);
        verify_masked_envelope(&reg, &prepared, 200).unwrap();
        let at_preparation = mask_envelope(&reg, &prepared, 200).unwrap();
        assert_eq!(at_preparation.fields[0].value, RAW);
        assert!(!at_preparation.fields[0].masked);
        let error = verify_masked_envelope(&reg, &prepared, 300).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = mask_envelope(
            &reg,
            &envelope(vec![field("lead.contact_detail", RAW, false)]),
            300,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = mask_intent(
            &reg,
            &intent(vec![field("lead.contact_detail", RAW, false)]),
            300,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        let error = seal_envelope(
            &reg,
            &envelope(vec![field("lead.contact_detail", RAW, false)]),
            300,
            &sender_key(),
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn reconnect_retained_copy_denies_new_ancestor_revocation_and_preserves_sibling() {
        let mut ancestor = entry(
            "lead.contact_detail",
            SharingDisposition::ShareableMasked,
            FieldClass::Normal,
        );
        ancestor.effective_at = 250;
        let mut other_purpose = entry(
            "lead.contact_name.previous",
            SharingDisposition::ShareableMasked,
            FieldClass::Normal,
        );
        other_purpose.purpose = "marketing".to_owned();
        let mut future_core = entry(
            "lead.contact_name.legacy",
            SharingDisposition::Shareable,
            FieldClass::Core,
        );
        future_core.effective_at = 400;
        let reconnected = registry(vec![
            ancestor,
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_name",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            other_purpose,
            future_core,
            entry(
                "lead.brief",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            ),
        ]);
        let retained_secret = vec![field("lead.contact_detail.secret", RAW, false)];
        let original = registry(vec![
            entry(
                "lead.contact_detail",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let prepared = mask_envelope(&original, &envelope(retained_secret.clone()), 200).unwrap();
        assert_eq!(prepared.fields[0].value, RAW);
        assert!(!prepared.fields[0].masked);
        verify_masked_envelope(&reconnected, &prepared, 200).unwrap();
        let error = mask_fields(&reconnected, "contact", 300, &retained_secret).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error =
            mask_envelope(&reconnected, &envelope(retained_secret.clone()), 300).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = mask_intent(&reconnected, &intent(retained_secret.clone()), 300).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = seal_envelope(
            &reconnected,
            &envelope(retained_secret.clone()),
            300,
            &sender_key(),
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = verify_masked_envelope(&reconnected, &prepared, 300).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let sibling = mask_envelope(
            &reconnected,
            &envelope(vec![field("lead.contact_name", SHARED, false)]),
            300,
        )
        .unwrap();
        assert_eq!(sibling.fields[0].value, SHARED);
        assert!(!sibling.fields[0].masked);
        verify_masked_envelope(&reconnected, &sibling, 300).unwrap();
        let error = mask_envelope(
            &reconnected,
            &envelope(vec![
                field("lead.contact_detail.secret", RAW, false),
                field("lead.contact_name", SHARED, false),
            ]),
            300,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        assert!(!err_text(&error).contains(&SHARED.to_string()));
    }

    #[test]
    fn reconnect_wildcard_secret_narrowing_holds_pending_sealed_and_preserves_siblings() {
        let secret_wide = entry(
            "lead.items[].secret",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        );
        let old_registry = registry(vec![
            entry(
                "lead.items",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[].amount",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            secret_wide.clone(),
            entry(
                "lead.other",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let pending = vec![
            field("lead.items[0].amount", SHARED, false),
            field("lead.items[1].secret", RAW, false),
        ];
        let source = envelope(pending.clone());
        let prepared = mask_envelope(&old_registry, &source, 200).unwrap();
        verify_masked_envelope(&old_registry, &prepared, 200).unwrap();
        let key = sender_key();
        let wire = seal_envelope(&old_registry, &source, 200, &key).unwrap();
        let mut secret_narrowed = secret_wide.clone();
        secret_narrowed.sharing = SharingDisposition::ShareableMasked;
        secret_narrowed.effective_at = 250;
        let mut narrowed = old_registry.clone();
        narrowed.fields[2] = secret_narrowed;
        let error = verify_masked_envelope(&narrowed, &prepared, 300).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_NOT_EFFECTIVE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        assert!(!err_text(&error).contains(&SHARED.to_string()));
        let error = mask_envelope(&narrowed, &source, 300).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_NOT_EFFECTIVE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = mask_intent(&narrowed, &intent(pending.clone()), 300).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_NOT_EFFECTIVE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = seal_envelope(&narrowed, &source, 300, &key).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_NOT_EFFECTIVE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error =
            verify_sealed_envelope(&narrowed, &wire, 300, &key.verifying_key()).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_POLICY_NOT_EFFECTIVE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let mut secret_backdated = secret_wide;
        secret_backdated.sharing = SharingDisposition::ShareableMasked;
        let mut backdated = old_registry;
        backdated.fields[2] = secret_backdated;
        let error = mask_envelope(&backdated, &source, 300).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error =
            verify_sealed_envelope(&backdated, &wire, 300, &key.verifying_key()).unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let sibling_fields = vec![
            field("lead.items[0].amount", SHARED, false),
            field("lead.other", SHARED, false),
        ];
        let sibling = mask_envelope(&narrowed, &envelope(sibling_fields.clone()), 300).unwrap();
        assert_eq!(sibling.fields[0].value, SHARED);
        assert_eq!(sibling.fields[1].value, SHARED);
        verify_masked_envelope(&narrowed, &sibling, 300).unwrap();
        let sibling_intent = mask_intent(&narrowed, &intent(sibling_fields), 300).unwrap();
        let row = queue_row(&sibling_intent);
        assert!(row.contains(&SHARED.to_string()), "{row}");
        assert!(!row.contains(&RAW.to_string()), "{row}");
    }

    #[test]
    fn default_field_policy_covers_unmentioned_nested_fields_and_intersects_exact() {
        let default_masked = registry(vec![entry(
            "*",
            SharingDisposition::ShareableMasked,
            FieldClass::Normal,
        )]);
        let nested = vec![field("lead.contact_detail.secret", RAW, true)];
        let masked = mask_fields(&default_masked, "contact", 200, &nested).unwrap();
        assert_eq!(masked[0].value, MASKED_VALUE);
        assert!(masked[0].masked);
        let masked_envelope =
            mask_envelope(&default_masked, &envelope(nested.clone()), 200).unwrap();
        assert_eq!(masked_envelope.fields[0].value, MASKED_VALUE);
        assert!(masked_envelope.fields[0].masked);
        verify_masked_envelope(&default_masked, &masked_envelope, 200).unwrap();
        let masked_intent = mask_intent(&default_masked, &intent(nested), 200).unwrap();
        assert_eq!(masked_intent.fields[0].value, MASKED_VALUE);
        assert!(masked_intent.fields[0].masked);
        assert!(!queue_row(&masked_intent).contains(&RAW.to_string()));
        let error = mask_fields(
            &default_masked,
            "contact",
            200,
            &[field("lead.contact_detail.secret", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = verify_masked_envelope(
            &default_masked,
            &envelope(vec![field("lead.contact_detail.secret", RAW, false)]),
            200,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_PUBLICATION_INVALID");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let mut wrong_purpose = entry(
            "*",
            SharingDisposition::ShareableMasked,
            FieldClass::Normal,
        );
        wrong_purpose.purpose = "marketing".to_owned();
        let error = mask_fields(
            &registry(vec![wrong_purpose]),
            "contact",
            200,
            &[field("lead.contact_detail.secret", RAW, true)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_PURPOSE_DENIED");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let exact_intersected = registry(vec![
            entry(
                "*",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_name",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &exact_intersected,
            "contact",
            200,
            &[field("lead.contact_name", SHARED, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&SHARED.to_string()));
        let default_plain = registry(vec![
            entry("*", SharingDisposition::Shareable, FieldClass::Normal),
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &default_plain,
            "contact",
            200,
            &[field("lead.contact_detail", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let duplicate_default = registry(vec![
            entry(
                "*",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            entry("*", SharingDisposition::Shareable, FieldClass::Normal),
        ]);
        let error = mask_fields(
            &duplicate_default,
            "contact",
            200,
            &[field("lead.contact_detail.secret", RAW, true)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_REGISTERED");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let sibling_ok = registry(vec![
            entry("*", SharingDisposition::Shareable, FieldClass::Normal),
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            entry(
                "lead.brief",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            ),
        ]);
        let plain_sibling = mask_fields(
            &sibling_ok,
            "contact",
            200,
            &[field("lead.contact_name", SHARED, false)],
        )
        .unwrap();
        assert_eq!(plain_sibling[0].value, SHARED);
        assert!(!plain_sibling[0].masked);
        let sibling_envelope = mask_envelope(
            &sibling_ok,
            &envelope(vec![field("lead.contact_name", SHARED, false)]),
            200,
        )
        .unwrap();
        verify_masked_envelope(&sibling_ok, &sibling_envelope, 200).unwrap();
        let forbidden_ancestor = registry(vec![
            entry("*", SharingDisposition::Shareable, FieldClass::Normal),
            entry(
                "lead.contact_detail",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &forbidden_ancestor,
            "contact",
            200,
            &[field("lead.contact_detail.secret", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let exact_not_shareable = registry(vec![
            entry(
                "*",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_name",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &exact_not_shareable,
            "contact",
            200,
            &[field("lead.contact_name", SHARED, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        assert!(!err_text(&error).contains(&SHARED.to_string()));
        let exact_masked = registry(vec![
            entry("*", SharingDisposition::Shareable, FieldClass::Normal),
            entry(
                "lead.contact_name",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let masked_exact = mask_fields(
            &exact_masked,
            "contact",
            200,
            &[field("lead.contact_name", RAW, true)],
        )
        .unwrap();
        assert_eq!(masked_exact[0].value, MASKED_VALUE);
        assert!(masked_exact[0].masked);
    }

    #[test]
    fn empty_purpose_forbidden_ancestors_block_wildcard_descendants_in_both_directions() {
        fn blank_purpose(mut entry: PublishedField) -> PublishedField {
            entry.purpose = String::new();
            entry
        }
        for (sharing, kind) in [
            (SharingDisposition::NotShareable, FieldClass::Normal),
            (SharingDisposition::Shareable, FieldClass::Core),
            (SharingDisposition::Shareable, FieldClass::Private),
            (SharingDisposition::ShareableMasked, FieldClass::Normal),
        ] {
            let reg = registry(vec![
                entry(
                    "lead.items[].amount",
                    SharingDisposition::Shareable,
                    FieldClass::Normal,
                ),
                blank_purpose(entry("lead.items[]", sharing, kind)),
            ]);
            let error = mask_fields(
                &reg,
                "contact",
                200,
                &[field("lead.items[0].amount", RAW, false)],
            )
            .unwrap_err();
            assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
            assert!(!err_text(&error).contains(&RAW.to_string()));
        }
        let ancestor_reg = registry(vec![
            entry(
                "lead.items[].amount",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            blank_purpose(entry(
                "lead.items[]",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            )),
        ]);
        let denied = vec![field("lead.items[0].amount", RAW, false)];
        assert_eq!(
            mask_envelope(&ancestor_reg, &envelope(denied.clone()), 200)
                .unwrap_err()
                .code,
            "FIELD_SHARING_NOT_SHAREABLE"
        );
        assert_eq!(
            verify_masked_envelope(&ancestor_reg, &envelope(denied), 200)
                .unwrap_err()
                .code,
            "FIELD_SHARING_NOT_SHAREABLE"
        );
        let masked_reg = registry(vec![
            entry(
                "lead.items[].secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
            blank_purpose(entry(
                "lead.items[]",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            )),
        ]);
        let error = mask_fields(
            &masked_reg,
            "contact",
            200,
            &[field("lead.items[0].secret", RAW, true)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let descendant_reg = registry(vec![
            entry(
                "lead.items",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[0]",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            blank_purpose(entry(
                "lead.items[].secret",
                SharingDisposition::NotShareable,
                FieldClass::Normal,
            )),
        ]);
        for field_id in ["lead.items", "lead.items[0]"] {
            let error =
                mask_fields(&descendant_reg, "contact", 200, &[field(field_id, RAW, false)])
                    .unwrap_err();
            assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE", "{field_id}");
            assert!(!err_text(&error).contains(&RAW.to_string()), "{field_id}");
        }
        assert_eq!(
            verify_masked_envelope(
                &descendant_reg,
                &envelope(vec![field("lead.items", RAW, false)]),
                200,
            )
            .unwrap_err()
            .code,
            "FIELD_SHARING_NOT_SHAREABLE"
        );
        let masked_descendant = registry(vec![
            entry(
                "lead.items[0]",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            blank_purpose(entry(
                "lead.items[].secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            )),
        ]);
        let error = mask_fields(
            &masked_descendant,
            "contact",
            200,
            &[field("lead.items[0]", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        let wildcard_ancestor = registry(vec![
            entry(
                "lead.items[]",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            blank_purpose(entry(
                "lead.items[].secret",
                SharingDisposition::Shareable,
                FieldClass::Core,
            )),
        ]);
        let error = mask_fields(
            &wildcard_ancestor,
            "contact",
            200,
            &[field("lead.items[0]", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let default_reg = registry(vec![
            entry("*", SharingDisposition::Shareable, FieldClass::Normal),
            blank_purpose(entry(
                "lead.contact_detail",
                SharingDisposition::Shareable,
                FieldClass::Core,
            )),
        ]);
        let error = mask_fields(
            &default_reg,
            "contact",
            200,
            &[field("lead.contact_detail.secret", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let sibling = mask_fields(
            &default_reg,
            "contact",
            200,
            &[field("lead.contact_name", SHARED, false)],
        )
        .unwrap();
        assert_eq!(sibling[0].value, SHARED);
        let positive_ancestor = registry(vec![
            entry(
                "lead.items[].amount",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            blank_purpose(entry(
                "lead.items[]",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            )),
        ]);
        let allowed = mask_fields(
            &positive_ancestor,
            "contact",
            200,
            &[field("lead.items[0].amount", RAW, false)],
        )
        .unwrap();
        assert_eq!(allowed[0].value, RAW);
        assert!(!allowed[0].masked);
    }

    #[test]
    fn revoked_default_grant_suppresses_exact_leaf_nested_and_aggregate() {
        let reg = registry(vec![
            entry("*", SharingDisposition::NotShareable, FieldClass::Normal),
            entry(
                "lead.contact_name",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_detail",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.contact_detail.secret",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        for field_id in [
            "lead.contact_name",
            "lead.contact_detail",
            "lead.contact_detail.secret",
        ] {
            let error =
                mask_fields(&reg, "contact", 200, &[field(field_id, RAW, false)]).unwrap_err();
            assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE", "{field_id}");
            assert!(!err_text(&error).contains(&RAW.to_string()), "{field_id}");
        }
        let error = mask_envelope(
            &reg,
            &envelope(vec![field("lead.contact_detail.secret", RAW, false)]),
            200,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = mask_intent(
            &reg,
            &intent(vec![field("lead.contact_name", RAW, false)]),
            200,
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let error = seal_envelope(
            &reg,
            &envelope(vec![field("lead.contact_name", RAW, false)]),
            200,
            &sender_key(),
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let key = sender_key();
        let old = registry(vec![entry(
            "lead.contact_detail.secret",
            SharingDisposition::Shareable,
            FieldClass::Normal,
        )]);
        let wire = seal_envelope(
            &old,
            &envelope(vec![field("lead.contact_detail.secret", RAW, false)]),
            200,
            &key,
        )
        .unwrap();
        let error =
            verify_sealed_envelope(&reg, &wire, 200, &key.verifying_key()).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let mut core_default = entry("*", SharingDisposition::Shareable, FieldClass::Core);
        core_default.purpose = String::new();
        let core_reg = registry(vec![
            core_default,
            entry(
                "lead.contact_name",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &core_reg,
            "contact",
            200,
            &[field("lead.contact_name", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let mut future_default =
            entry("*", SharingDisposition::NotShareable, FieldClass::Normal);
        future_default.effective_at = 300;
        let future_reg = registry(vec![
            future_default,
            entry(
                "lead.contact_name",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let allowed = mask_fields(
            &future_reg,
            "contact",
            200,
            &[field("lead.contact_name", SHARED, false)],
        )
        .unwrap();
        assert_eq!(allowed[0].value, SHARED);
        let error = mask_fields(
            &future_reg,
            "contact",
            300,
            &[field("lead.contact_name", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        let other_scope = registry(vec![
            entry("*", SharingDisposition::NotShareable, FieldClass::Normal),
            foreign_entry(),
        ]);
        let allowed = mask_fields(&other_scope, "contact", 200, &[foreign_field()]).unwrap();
        assert_eq!(allowed[0].value, RAW);
        assert!(!allowed[0].masked);
        let masked_default = registry(vec![
            entry("*", SharingDisposition::ShareableMasked, FieldClass::Normal),
            entry(
                "lead.contact_name",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let error = mask_fields(
            &masked_default,
            "contact",
            200,
            &[field("lead.contact_name", RAW, false)],
        )
        .unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
    }

    #[test]
    fn nested_repeated_projection_intersects_narrowed_org_default() {
        let narrowed_org = registry(vec![
            entry("*", SharingDisposition::ShareableMasked, FieldClass::Normal),
            entry(
                "lead.items[0]",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[].amount",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[].secret",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        for field_id in ["lead.items[0]", "lead.items[0].amount", "lead.items[1].secret"] {
            let error =
                mask_fields(&narrowed_org, "contact", 200, &[field(field_id, RAW, false)])
                    .unwrap_err();
            assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE", "{field_id}");
            assert!(!err_text(&error).contains(&RAW.to_string()), "{field_id}");
        }
        let old_org = registry(vec![
            entry(
                "lead.items[0]",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[].amount",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
            entry(
                "lead.items[].secret",
                SharingDisposition::Shareable,
                FieldClass::Normal,
            ),
        ]);
        let pending = vec![
            field("lead.items[0].amount", SHARED, false),
            field("lead.items[1].secret", RAW, false),
        ];
        let key = sender_key();
        let wire = seal_envelope(&old_org, &envelope(pending.clone()), 200, &key).unwrap();
        verify_sealed_envelope(&old_org, &wire, 200, &key.verifying_key()).unwrap();
        let error =
            verify_sealed_envelope(&narrowed_org, &wire, 200, &key.verifying_key()).unwrap_err();
        assert_eq!(error.code, "FIELD_SHARING_NOT_SHAREABLE");
        assert!(!err_text(&error).contains(&RAW.to_string()));
        assert!(!err_text(&error).contains(&SHARED.to_string()));
        let masked_secret = registry(vec![
            entry("*", SharingDisposition::ShareableMasked, FieldClass::Normal),
            entry(
                "lead.items[].secret",
                SharingDisposition::ShareableMasked,
                FieldClass::Normal,
            ),
        ]);
        let redacted = mask_fields(
            &masked_secret,
            "contact",
            200,
            &[field("lead.items[0].secret", RAW, true)],
        )
        .unwrap();
        assert_eq!(redacted[0].value, MASKED_VALUE);
        assert!(redacted[0].masked);
    }
}
