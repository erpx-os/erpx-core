use crate::application::supplementary_menu::SupplementaryMenuPorts;
use crate::domain::supplementary_menu::{
    ApprovedFields, MAX_APPROVED_FIELDS, MenuDefinition, MenuDefinitionState, identifier,
};
use crate::domain::workspace_collection::{
    CollectionBlock, CollectionRecord, RevisionCheck, check_forward, check_record, check_rollback,
    migrate_record, rollback_record,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_COLLECTION_INVALID", message)
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_COLLECTION_SCOPE_MISMATCH",
        "A supplementary collection record belongs to one Company menu and extension collection only.",
    )
}

fn version_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_COLLECTION_VERSION_MISMATCH",
        "Use the exact supplementary menu version a supplementary collection record was stored against.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "WORKSPACE_COLLECTION_MENU_NOT_FOUND",
        "No published supplementary menu exists for this collection revision.",
    )
}

fn require_published(definition: &MenuDefinition) -> Result<(), BusinessError> {
    if definition.state != MenuDefinitionState::Published {
        return Err(not_found());
    }
    Ok(())
}

fn incompatible(check: &RevisionCheck) -> BusinessError {
    match check.blocks.first() {
        Some(CollectionBlock::VersionNotAdvancing) => BusinessError::new(
            FailureKind::Conflict,
            "WORKSPACE_COLLECTION_VERSION_NOT_ADVANCING",
            "A supplementary collection revision must advance to a new version when its content changes, or move to an earlier version on rollback.",
        ),
        Some(CollectionBlock::StorageChanged) => BusinessError::invalid(
            "WORKSPACE_COLLECTION_STORAGE_CHANGED",
            "A supplementary collection migration may not retarget a different extension collection.",
        ),
        Some(CollectionBlock::UnsafeConversion) => BusinessError::invalid(
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION",
            "A supplementary collection field kind change would reinterpret stored values unsafely.",
        ),
        Some(CollectionBlock::BindingChanged) => BusinessError::invalid(
            "WORKSPACE_COLLECTION_BINDING_CHANGED",
            "A supplementary collection field binding change would reinterpret stored values under a different extension field.",
        ),
        Some(CollectionBlock::RequiredWithoutDefault) => BusinessError::invalid(
            "WORKSPACE_COLLECTION_REQUIRED_MISSING",
            "A required supplementary collection field has no stored value or default.",
        ),
        Some(CollectionBlock::ValidationTightened) => BusinessError::invalid(
            "WORKSPACE_COLLECTION_VALIDATION_TIGHTENED",
            "A supplementary collection revision may not tighten field validation against stored values.",
        ),
        None => BusinessError::new(
            FailureKind::Conflict,
            "WORKSPACE_COLLECTION_REVISION_INCOMPATIBLE",
            "The supplementary collection revision pair is not safe to apply to stored records.",
        ),
    }
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq)]
pub struct CollectionMigrationInput {
    pub company_id: String,
    pub approved_extension_fields: BTreeSet<String>,
}

fn approved(input: &CollectionMigrationInput) -> Result<ApprovedFields, BusinessError> {
    if !bounded(&input.company_id, 180) {
        return Err(invalid(
            "Provide a bounded supplementary collection Company scope.",
        ));
    }
    if input.approved_extension_fields.len() > MAX_APPROVED_FIELDS {
        return Err(invalid(
            "Provide bounded supplementary collection approved extension fields.",
        ));
    }
    Ok(ApprovedFields::new(
        input.approved_extension_fields.iter().cloned(),
    ))
}

fn pair_scope(
    from: &MenuDefinition,
    to: &MenuDefinition,
    input: &CollectionMigrationInput,
) -> Result<ApprovedFields, BusinessError> {
    let approved = approved(input)?;
    if input.company_id != from.company_id || input.company_id != to.company_id {
        return Err(scope_mismatch());
    }
    if from.id != to.id {
        return Err(scope_mismatch());
    }
    definition_targets_ok(from)?;
    definition_targets_ok(to)?;
    Ok(approved)
}

fn required_missing() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_COLLECTION_REQUIRED_MISSING",
        "A required supplementary collection field has no stored value or default.",
    )
}

fn push_version_block(check: &mut RevisionCheck) {
    if !check.blocks.contains(&CollectionBlock::VersionNotAdvancing) {
        check
            .blocks
            .push(CollectionBlock::VersionNotAdvancing);
    }
}

pub fn check_collection_forward(
    stored: &MenuDefinition,
    candidate: &MenuDefinition,
    input: &CollectionMigrationInput,
) -> Result<RevisionCheck, BusinessError> {
    let approved = pair_scope(stored, candidate, input)?;
    let mut check = check_forward(stored, candidate, &approved)?;
    if candidate.version < stored.version {
        push_version_block(&mut check);
    }
    Ok(check)
}

pub fn check_collection_rollback(
    current: &MenuDefinition,
    target: &MenuDefinition,
    input: &CollectionMigrationInput,
) -> Result<RevisionCheck, BusinessError> {
    let approved = pair_scope(current, target, input)?;
    let mut check = check_rollback(current, target, &approved)?;
    if target.version > current.version {
        push_version_block(&mut check);
    }
    Ok(check)
}

pub fn require_collection_forward(
    stored: &MenuDefinition,
    candidate: &MenuDefinition,
    input: &CollectionMigrationInput,
) -> Result<RevisionCheck, BusinessError> {
    let check = check_collection_forward(stored, candidate, input)?;
    if check.compatible() {
        Ok(check)
    } else {
        Err(incompatible(&check))
    }
}

pub fn require_collection_rollback(
    current: &MenuDefinition,
    target: &MenuDefinition,
    input: &CollectionMigrationInput,
) -> Result<RevisionCheck, BusinessError> {
    let check = check_collection_rollback(current, target, input)?;
    if check.compatible() {
        Ok(check)
    } else {
        Err(incompatible(&check))
    }
}

fn preserved_ok(record: &CollectionRecord) -> Result<(), BusinessError> {
    if record.preserved.values().any(Value::is_null) {
        return Err(invalid(
            "Provide supplementary collection preserved values without nulls.",
        ));
    }
    Ok(())
}

fn reserved_key(name: &str) -> bool {
    matches!(
        name,
        "id" | "company_id" | "menu_id" | "collection" | "version"
    )
}

fn definition_targets_ok(definition: &MenuDefinition) -> Result<(), BusinessError> {
    let mut names: BTreeSet<&str> = BTreeSet::new();
    let mut bindings: BTreeSet<&str> = BTreeSet::new();
    for field in &definition.fields {
        if reserved_key(&field.name) || !names.insert(field.name.as_str()) {
            return Err(invalid(
                "Provide supplementary collection fields without reserved identity names or duplicates.",
            ));
        }
        if !bindings.insert(field.extension_field.as_str()) {
            return Err(invalid(
                "Provide supplementary collection fields binding distinct extension fields.",
            ));
        }
    }
    Ok(())
}

fn preserved_keys_ok(preserved: &BTreeMap<String, Value>) -> Result<(), BusinessError> {
    if preserved.keys().any(|name| reserved_key(name)) {
        return Err(invalid(
            "Provide supplementary collection preserved values without reserved identity names.",
        ));
    }
    Ok(())
}

fn collision() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_COLLECTION_PRESERVED_COLLISION",
        "A preserved supplementary collection value collides with a field in the published supplementary menu.",
    )
}

fn disjoint_ok(
    values: &BTreeMap<String, Value>,
    preserved: &BTreeMap<String, Value>,
) -> Result<(), BusinessError> {
    if values.keys().any(|name| preserved.contains_key(name)) {
        return Err(collision());
    }
    Ok(())
}

fn required_ok(record: &CollectionRecord, to: &MenuDefinition) -> Result<(), BusinessError> {
    if to.fields
        .iter()
        .any(|field| field.required && !record.values.contains_key(&field.name))
    {
        return Err(required_missing());
    }
    Ok(())
}

fn migrated_ok(record: &CollectionRecord, to: &MenuDefinition) -> Result<(), BusinessError> {
    if record.company_id != to.company_id
        || record.menu_id != to.id
        || record.collection != to.storage.collection
    {
        return Err(scope_mismatch());
    }
    if record.version != to.version {
        return Err(version_mismatch());
    }
    Ok(())
}

pub fn migrate_collection_record(
    record: &CollectionRecord,
    from: &MenuDefinition,
    to: &MenuDefinition,
    input: &CollectionMigrationInput,
) -> Result<CollectionRecord, BusinessError> {
    let approved = pair_scope(from, to, input)?;
    if record.company_id != input.company_id
        || record.menu_id != from.id
        || record.collection != from.storage.collection
    {
        return Err(scope_mismatch());
    }
    if record.version != from.version {
        return Err(version_mismatch());
    }
    require_collection_forward(from, to, input)?;
    preserved_ok(record)?;
    preserved_keys_ok(&record.preserved)?;
    disjoint_ok(&record.values, &record.preserved)?;
    let migrated = migrate_record(record, from, to, &approved)?;
    check_record(&migrated, to, &approved)?;
    migrated_ok(&migrated, to)?;
    required_ok(&migrated, to)?;
    Ok(migrated)
}

pub fn rollback_collection_record(
    record: &CollectionRecord,
    current: &MenuDefinition,
    target: &MenuDefinition,
    input: &CollectionMigrationInput,
) -> Result<CollectionRecord, BusinessError> {
    let approved = pair_scope(current, target, input)?;
    if record.company_id != input.company_id
        || record.menu_id != current.id
        || record.collection != current.storage.collection
    {
        return Err(scope_mismatch());
    }
    if record.version != current.version {
        return Err(version_mismatch());
    }
    require_collection_rollback(current, target, input)?;
    preserved_ok(record)?;
    preserved_keys_ok(&record.preserved)?;
    disjoint_ok(&record.values, &record.preserved)?;
    let rolled = rollback_record(record, current, target, &approved)?;
    check_record(&rolled, target, &approved)?;
    migrated_ok(&rolled, target)?;
    required_ok(&rolled, target)?;
    Ok(rolled)
}

pub fn migrate_collection_records(
    records: &[CollectionRecord],
    from: &MenuDefinition,
    to: &MenuDefinition,
    input: &CollectionMigrationInput,
) -> Result<Vec<CollectionRecord>, BusinessError> {
    let mut migrated = Vec::with_capacity(records.len());
    for record in records {
        migrated.push(migrate_collection_record(record, from, to, input)?);
    }
    Ok(migrated)
}

pub fn rollback_collection_records(
    records: &[CollectionRecord],
    current: &MenuDefinition,
    target: &MenuDefinition,
    input: &CollectionMigrationInput,
) -> Result<Vec<CollectionRecord>, BusinessError> {
    let mut rolled = Vec::with_capacity(records.len());
    for record in records {
        rolled.push(rollback_collection_record(record, current, target, input)?);
    }
    Ok(rolled)
}

pub fn collection_values_json(record: &CollectionRecord) -> Value {
    Value::Object(
        record
            .values
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
    )
}

pub fn collection_preserved_json(record: &CollectionRecord) -> Value {
    Value::Object(
        record
            .preserved
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
    )
}

fn object_map(value: &Value) -> Result<BTreeMap<String, Value>, BusinessError> {
    let Some(object) = value.as_object() else {
        return Err(invalid("Provide a supplementary collection value object."));
    };
    let mut map = BTreeMap::new();
    for (name, item) in object {
        if !identifier(name) {
            return Err(invalid(
                "Provide snake_case supplementary collection field names.",
            ));
        }
        map.insert(name.clone(), item.clone());
    }
    Ok(map)
}

pub fn collection_record_from_jsons(
    definition: &MenuDefinition,
    input: &CollectionMigrationInput,
    values: &Value,
    preserved: Option<&Value>,
) -> Result<CollectionRecord, BusinessError> {
    let approved = approved(input)?;
    if input.company_id != definition.company_id {
        return Err(scope_mismatch());
    }
    definition_targets_ok(definition)?;
    let values = object_map(values)?;
    let preserved = match preserved {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(value) => object_map(value)?,
    };
    if preserved.values().any(Value::is_null) {
        return Err(invalid(
            "Provide supplementary collection preserved values without nulls.",
        ));
    }
    preserved_keys_ok(&preserved)?;
    disjoint_ok(&values, &preserved)?;
    let record = CollectionRecord {
        company_id: definition.company_id.clone(),
        menu_id: definition.id.clone(),
        collection: definition.storage.collection.clone(),
        version: definition.version,
        values,
        preserved,
    };
    check_record(&record, definition, &approved)?;
    Ok(record)
}

pub fn migrate_collection_jsons(
    from: &MenuDefinition,
    to: &MenuDefinition,
    input: &CollectionMigrationInput,
    values: &Value,
    preserved: Option<&Value>,
) -> Result<(Value, Value), BusinessError> {
    if matches!(preserved, None | Some(Value::Null)) {
        return Err(invalid(
            "Provide supplementary collection preserved values for a collection migration.",
        ));
    }
    let record = collection_record_from_jsons(from, input, values, preserved)?;
    let migrated = migrate_collection_record(&record, from, to, input)?;
    Ok((
        collection_values_json(&migrated),
        collection_preserved_json(&migrated),
    ))
}

pub fn rollback_collection_jsons(
    current: &MenuDefinition,
    target: &MenuDefinition,
    input: &CollectionMigrationInput,
    values: &Value,
    preserved: Option<&Value>,
) -> Result<(Value, Value), BusinessError> {
    if matches!(preserved, None | Some(Value::Null)) {
        return Err(invalid(
            "Provide supplementary collection preserved values for a collection migration.",
        ));
    }
    let record = collection_record_from_jsons(current, input, values, preserved)?;
    let rolled = rollback_collection_record(&record, current, target, input)?;
    Ok((
        collection_values_json(&rolled),
        collection_preserved_json(&rolled),
    ))
}

pub async fn check_forward_against_published<P: SupplementaryMenuPorts>(
    ports: &mut P,
    candidate: &MenuDefinition,
    input: &CollectionMigrationInput,
) -> Result<RevisionCheck, P::Error> {
    approved(input)?;
    if candidate.company_id != input.company_id {
        return Err(scope_mismatch().into());
    }
    let stored = ports
        .published(&candidate.id, &input.company_id)
        .await?
        .ok_or_else(not_found)?;
    require_published(&stored)?;
    Ok(require_collection_forward(&stored, candidate, input)?)
}

pub async fn check_rollback_against_published<P: SupplementaryMenuPorts>(
    ports: &mut P,
    target: &MenuDefinition,
    input: &CollectionMigrationInput,
) -> Result<RevisionCheck, P::Error> {
    approved(input)?;
    if target.company_id != input.company_id {
        return Err(scope_mismatch().into());
    }
    let current = ports
        .published(&target.id, &input.company_id)
        .await?
        .ok_or_else(not_found)?;
    require_published(&current)?;
    Ok(require_collection_rollback(&current, target, input)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::supplementary_menu::{MenuDraftRecord, MenuPublishGate};
    use crate::domain::supplementary_menu::{
        MenuDefinitionState, MenuField, MenuFieldKind, MenuFieldRule, MenuStorageBinding,
    };
    use crate::domain::workspace_collection::migrate_record as domain_migrate;
    use serde_json::json;

    fn approved() -> BTreeSet<String> {
        [
            "shift.note",
            "shift.hours",
            "shift.amount",
            "shift.reviewed",
            "shift.extra",
            "shift.secret",
            "shift.memo",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    fn input() -> CollectionMigrationInput {
        CollectionMigrationInput {
            company_id: "company".to_owned(),
            approved_extension_fields: approved(),
        }
    }

    fn field(name: &str, kind: MenuFieldKind, extension: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: extension.to_owned(),
        }
    }

    fn base() -> MenuDefinition {
        let mut note = field("note", MenuFieldKind::Text, "shift.note");
        note.required = true;
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                note,
                field("hours", MenuFieldKind::Number, "shift.hours"),
                field("amount", MenuFieldKind::Money, "shift.amount"),
                field("reviewed", MenuFieldKind::Boolean, "shift.reviewed"),
            ],
        }
    }

    fn rev(version: i64) -> MenuDefinition {
        let mut definition = base();
        definition.version = version;
        definition.state = MenuDefinitionState::Draft;
        definition
    }

    fn named<'a>(definition: &'a mut MenuDefinition, name: &str) -> &'a mut MenuField {
        definition
            .fields
            .iter_mut()
            .find(|field| field.name == name)
            .unwrap()
    }

    fn approved_fields() -> ApprovedFields {
        ApprovedFields::new(approved())
    }

    fn record_of(definition: &MenuDefinition) -> CollectionRecord {
        CollectionRecord {
            company_id: definition.company_id.clone(),
            menu_id: definition.id.clone(),
            collection: definition.storage.collection.clone(),
            version: definition.version,
            values: BTreeMap::from([
                ("note".to_owned(), json!("hello")),
                ("hours".to_owned(), json!(8)),
                ("amount".to_owned(), json!(1250)),
                ("reviewed".to_owned(), json!(true)),
            ]),
            preserved: BTreeMap::new(),
        }
    }

    #[test]
    fn forward_gate_allows_optional_addition_and_migration_preserves_removed() {
        let stored = base();
        let mut candidate = rev(2);
        candidate.fields.retain(|item| item.name != "reviewed");
        candidate
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let check = check_collection_forward(&stored, &candidate, &input()).unwrap();
        assert!(check.compatible());
        assert_eq!(check.orphans, vec!["reviewed".to_owned()]);
        assert_eq!(check.additions, vec!["extra".to_owned()]);
        let record = record_of(&stored);
        let migrated = migrate_collection_record(&record, &stored, &candidate, &input()).unwrap();
        assert_eq!(migrated.version, 2);
        assert_eq!(migrated.company_id, "company");
        assert_eq!(migrated.menu_id, "menu-shift-record");
        assert_eq!(migrated.collection, "ext_shift_records");
        assert_eq!(migrated.values.get("note"), Some(&json!("hello")));
        assert_eq!(migrated.values.get("hours"), Some(&json!(8)));
        assert!(!migrated.values.contains_key("reviewed"));
        assert!(!migrated.values.contains_key("extra"));
        assert_eq!(migrated.preserved.get("reviewed"), Some(&json!(true)));
        assert_eq!(
            collection_preserved_json(&migrated),
            json!({"reviewed": true})
        );
        let restored = collection_record_from_jsons(
            &candidate,
            &input(),
            &collection_values_json(&migrated),
            Some(&collection_preserved_json(&migrated)),
        )
        .unwrap();
        assert_eq!(restored, migrated);
        let batch = migrate_collection_records(
            &[record.clone(), record.clone()],
            &stored,
            &candidate,
            &input(),
        )
        .unwrap();
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0], migrated);
        assert_eq!(batch[1], migrated);
    }

    #[test]
    fn forward_gate_blocks_required_tightening_even_when_this_record_has_a_value() {
        let stored = base();
        let mut candidate = rev(2);
        named(&mut candidate, "hours").required = true;
        let record = record_of(&stored);
        assert!(domain_migrate(&record, &stored, &candidate, &approved_fields()).is_ok());
        let check = check_collection_forward(&stored, &candidate, &input()).unwrap();
        assert!(!check.compatible());
        assert!(
            check
                .blocks
                .contains(&CollectionBlock::RequiredWithoutDefault)
        );
        let required = require_collection_forward(&stored, &candidate, &input()).unwrap_err();
        assert_eq!(required.code, "WORKSPACE_COLLECTION_REQUIRED_MISSING");
        let migrated =
            migrate_collection_record(&record, &stored, &candidate, &input()).unwrap_err();
        assert_eq!(migrated.code, "WORKSPACE_COLLECTION_REQUIRED_MISSING");
        named(&mut candidate, "hours").default = Some(json!(0));
        let migrated = migrate_collection_record(&record, &stored, &candidate, &input()).unwrap();
        assert_eq!(migrated.values.get("hours"), Some(&json!(8)));
    }

    #[test]
    fn forward_gate_blocks_kind_and_storage_changes_before_migration() {
        let stored = base();
        let record = record_of(&stored);
        let mut kind = rev(2);
        named(&mut kind, "hours").kind = MenuFieldKind::Money;
        let check = check_collection_forward(&stored, &kind, &input()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::UnsafeConversion));
        assert_eq!(
            migrate_collection_record(&record, &stored, &kind, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
        let mut storage = rev(2);
        storage.storage.collection = "ext_shift_notes".to_owned();
        assert_eq!(
            migrate_collection_record(&record, &stored, &storage, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_STORAGE_CHANGED"
        );
    }

    #[test]
    fn forward_gate_blocks_validation_tightening_and_binding_change() {
        let stored = base();
        let record = record_of(&stored);
        let mut tightened = rev(2);
        named(&mut tightened, "note").validation = Some(MenuFieldRule {
            min_length: Some(6),
            max_length: None,
            min_value: None,
            max_value: None,
        });
        let check = check_collection_forward(&stored, &tightened, &input()).unwrap();
        assert!(!check.compatible());
        assert!(check.blocks.contains(&CollectionBlock::ValidationTightened));
        assert_eq!(
            migrate_collection_record(&record, &stored, &tightened, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VALIDATION_TIGHTENED"
        );
        let mut rebound = rev(2);
        named(&mut rebound, "hours").extension_field = "shift.memo".to_owned();
        let check = check_collection_forward(&stored, &rebound, &input()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::BindingChanged));
        assert_eq!(
            migrate_collection_record(&record, &stored, &rebound, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_BINDING_CHANGED"
        );
    }

    #[test]
    fn stale_revision_records_and_downgrade_migration_are_rejected() {
        let current = rev(2);
        let mut stale = record_of(&current);
        stale.version = 99;
        assert_eq!(
            rollback_collection_record(&stale, &current, &base(), &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_MISMATCH"
        );
        let mut stored = rev(2);
        stored
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let record = record_of(&stored);
        assert_eq!(
            migrate_collection_record(&record, &stored, &base(), &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_NOT_ADVANCING"
        );
    }

    #[test]
    fn upgrade_rejects_existing_record_missing_required_value() {
        let stored = base();
        let candidate = rev(2);
        let mut record = record_of(&stored);
        record.values.remove("note");
        assert_eq!(
            migrate_collection_record(&record, &stored, &candidate, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
        assert_eq!(
            migrate_collection_records(&[record.clone()], &stored, &candidate, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
        let current = rev(2);
        let mut current_record = record_of(&current);
        current_record.values.remove("note");
        assert_eq!(
            rollback_collection_record(&current_record, &current, &stored, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
        let migrated =
            migrate_collection_record(&record_of(&stored), &stored, &candidate, &input()).unwrap();
        assert_eq!(migrated.values.get("note"), Some(&json!("hello")));
    }

    #[test]
    fn identical_content_replay_cannot_resurrect_obsolete_version() {
        let stored = rev(2);
        let obsolete = base();
        let check = check_collection_forward(&stored, &obsolete, &input()).unwrap();
        assert!(!check.compatible());
        assert!(check.blocks.contains(&CollectionBlock::VersionNotAdvancing));
        assert_eq!(
            require_collection_forward(&stored, &obsolete, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_NOT_ADVANCING"
        );
        let record = record_of(&stored);
        assert_eq!(
            migrate_collection_record(&record, &stored, &obsolete, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_NOT_ADVANCING"
        );
        let upgraded =
            migrate_collection_record(&record_of(&base()), &base(), &rev(2), &input()).unwrap();
        assert_eq!(
            migrate_collection_record(&upgraded, &base(), &rev(2), &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_MISMATCH"
        );
        let rollback_check = check_collection_rollback(&base(), &rev(2), &input()).unwrap();
        assert!(!rollback_check.compatible());
        assert!(
            rollback_check
                .blocks
                .contains(&CollectionBlock::VersionNotAdvancing)
        );
        assert_eq!(
            rollback_collection_record(&record_of(&base()), &base(), &rev(2), &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_NOT_ADVANCING"
        );
        assert!(
            check_collection_forward(&base(), &base(), &input())
                .unwrap()
                .compatible()
        );
    }

    #[test]
    fn rollback_gate_preserves_newer_values_and_round_trips_preserved_json() {
        let mut current = rev(2);
        current
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let mut record = record_of(&current);
        record
            .values
            .insert("extra".to_owned(), json!("newer-value"));
        let mut plain = record_of(&current);
        plain.values.remove("extra");
        let check = check_collection_rollback(&current, &base(), &input()).unwrap();
        assert!(check.compatible());
        assert_eq!(check.orphans, vec!["extra".to_owned()]);
        let rolled = rollback_collection_record(&record, &current, &base(), &input()).unwrap();
        assert_eq!(rolled.version, 1);
        assert_eq!(rolled.values.get("note"), Some(&json!("hello")));
        assert!(!rolled.values.contains_key("extra"));
        assert_eq!(rolled.preserved.get("extra"), Some(&json!("newer-value")));
        assert_eq!(
            collection_preserved_json(&rolled),
            json!({"extra": "newer-value"})
        );
        let (values, preserved) = rollback_collection_jsons(
            &current,
            &base(),
            &input(),
            &collection_values_json(&record),
            Some(&json!({})),
        )
        .unwrap();
        assert_eq!(preserved, json!({"extra": "newer-value"}));
        let restored =
            collection_record_from_jsons(&base(), &input(), &values, Some(&preserved)).unwrap();
        assert_eq!(restored, rolled);
        let batch =
            rollback_collection_records(&[record.clone(), plain], &current, &base(), &input())
                .unwrap();
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0], rolled);
        assert_eq!(batch[1].version, 1);
        assert!(batch[1].preserved.is_empty());
        let bad = migrate_collection_records(
            &[record_of(&base()), record.clone()],
            &base(),
            &rev(2),
            &input(),
        );
        assert!(bad.is_err());
    }

    #[test]
    fn rollback_gate_blocks_newer_different_target() {
        let current = rev(2);
        let record = record_of(&current);
        let mut newer = rev(3);
        newer.title = "Other".to_owned();
        let check = check_collection_rollback(&current, &newer, &input()).unwrap();
        assert!(!check.compatible());
        assert!(check.blocks.contains(&CollectionBlock::VersionNotAdvancing));
        assert_eq!(
            require_collection_rollback(&current, &newer, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_NOT_ADVANCING"
        );
        assert_eq!(
            rollback_collection_record(&record, &current, &newer, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_NOT_ADVANCING"
        );
    }

    #[test]
    fn rollback_batch_rejects_destructive_target_and_stale_existing_records() {
        let current = rev(2);
        let existing = record_of(&current);
        let mut destructive = base();
        named(&mut destructive, "hours").kind = MenuFieldKind::Money;
        let gate = check_collection_rollback(&current, &destructive, &input()).unwrap();
        assert!(!gate.compatible());
        assert!(gate.blocks.contains(&CollectionBlock::UnsafeConversion));
        assert_eq!(
            rollback_collection_records(&[existing.clone()], &current, &destructive, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
        let mut with_extra = rev(2);
        with_extra
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let mut good = record_of(&with_extra);
        good.values.insert("extra".to_owned(), json!("newer-value"));
        let mut stale = good.clone();
        stale.version = 99;
        assert_eq!(
            rollback_collection_records(&[good.clone(), stale], &with_extra, &base(), &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_MISMATCH"
        );
        let mut already_rolled = good;
        already_rolled.version = 1;
        assert_eq!(
            rollback_collection_records(&[already_rolled], &with_extra, &base(), &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_MISMATCH"
        );
        let rolled =
            rollback_collection_records(&[record_of(&with_extra)], &with_extra, &base(), &input())
                .unwrap();
        assert_eq!(rolled[0].version, 1);
    }

    #[test]
    fn rollback_after_field_removal_keeps_unknown_and_revoked_values_out_of_visible_values() {
        let mut current = rev(2);
        current.fields.retain(|item| item.name != "reviewed");
        let mut extra = field("extra", MenuFieldKind::Text, "shift.extra");
        extra.audience = vec!["auditors".to_owned()];
        extra.read_audience = vec!["auditors".to_owned()];
        current.fields.push(extra);
        let mut target = base();
        named(&mut target, "hours").audience = vec!["managers".to_owned()];
        let mut record = record_of(&current);
        record.values.remove("reviewed");
        record.values.insert("extra".to_owned(), json!("newer-value"));
        record.preserved.insert("reviewed".to_owned(), json!(true));
        record.preserved.insert("legacy".to_owned(), json!(7));
        record.preserved.insert("ghost".to_owned(), json!("held"));
        let check = check_collection_rollback(&current, &target, &input()).unwrap();
        assert!(check.compatible());
        assert_eq!(check.narrowed, vec!["hours".to_owned()]);
        let rolled = rollback_collection_record(&record, &current, &target, &input()).unwrap();
        assert_eq!(rolled.version, 1);
        assert_eq!(rolled.values.get("reviewed"), Some(&json!(true)));
        assert!(!rolled.values.contains_key("extra"));
        assert!(!rolled.values.contains_key("legacy"));
        assert!(!rolled.values.contains_key("ghost"));
        assert_eq!(rolled.preserved.get("extra"), Some(&json!("newer-value")));
        assert_eq!(rolled.preserved.get("legacy"), Some(&json!(7)));
        assert_eq!(rolled.preserved.get("ghost"), Some(&json!("held")));
        assert!(!rolled.preserved.contains_key("reviewed"));
        let visible = collection_values_json(&rolled);
        assert_eq!(visible.get("extra"), None);
        assert_eq!(visible.get("legacy"), None);
        assert_eq!(visible.get("ghost"), None);
        assert_eq!(
            collection_preserved_json(&rolled),
            json!({"extra": "newer-value", "ghost": "held", "legacy": 7})
        );
        let mut poisoned = record.clone();
        poisoned.preserved.insert("reviewed".to_owned(), json!("yes"));
        assert_eq!(
            rollback_collection_record(&poisoned, &current, &target, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
    }

    #[test]
    fn migration_round_trip_holds_extra_data_and_new_role_fields() {
        let stored = base();
        let mut removed = rev(2);
        removed.fields.retain(|item| item.name != "reviewed");
        let mut extra = field("extra", MenuFieldKind::Text, "shift.extra");
        extra.audience = vec!["auditors".to_owned()];
        extra.read_audience = vec!["auditors".to_owned()];
        extra.export_audience = vec!["auditors".to_owned()];
        removed.fields.push(extra);
        let mut original = record_of(&stored);
        original.preserved.insert("legacy".to_owned(), json!(7));
        let migrated = migrate_collection_record(&original, &stored, &removed, &input()).unwrap();
        assert!(!migrated.values.contains_key("reviewed"));
        assert!(!migrated.values.contains_key("extra"));
        assert!(!migrated.values.contains_key("legacy"));
        assert_eq!(migrated.preserved.get("reviewed"), Some(&json!(true)));
        assert_eq!(migrated.preserved.get("legacy"), Some(&json!(7)));
        let mut current_record = migrated.clone();
        current_record
            .values
            .insert("extra".to_owned(), json!("newer-value"));
        let rolled =
            rollback_collection_record(&current_record, &removed, &stored, &input()).unwrap();
        assert_eq!(rolled.version, 1);
        assert_eq!(rolled.values.get("reviewed"), Some(&json!(true)));
        assert!(!rolled.values.contains_key("extra"));
        assert!(!rolled.values.contains_key("legacy"));
        assert_eq!(rolled.preserved.get("extra"), Some(&json!("newer-value")));
        assert_eq!(rolled.preserved.get("legacy"), Some(&json!(7)));
        assert!(!rolled.preserved.contains_key("reviewed"));
        let restored = migrate_collection_record(&rolled, &stored, &removed, &input()).unwrap();
        assert_eq!(restored, current_record);
    }

    #[test]
    fn scoped_checks_reject_foreign_tenant_stale_record_and_oversized_approved() {
        let stored = base();
        let candidate = rev(2);
        let mut foreign_input = input();
        foreign_input.company_id = "other".to_owned();
        let scoped = check_collection_forward(&stored, &candidate, &foreign_input).unwrap_err();
        assert_eq!(scoped.code, "WORKSPACE_COLLECTION_SCOPE_MISMATCH");
        assert_eq!(scoped.kind, FailureKind::Conflict);
        let mut foreign_candidate = rev(2);
        foreign_candidate.company_id = "other".to_owned();
        assert_eq!(
            check_collection_forward(&stored, &foreign_candidate, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        let mut foreign_record = record_of(&stored);
        foreign_record.company_id = "other".to_owned();
        assert_eq!(
            migrate_collection_record(&foreign_record, &stored, &candidate, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        let mut stale = record_of(&stored);
        stale.version = 99;
        assert_eq!(
            migrate_collection_record(&stale, &stored, &candidate, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_MISMATCH"
        );
        let mut oversized = input();
        oversized.approved_extension_fields = (0..=100)
            .map(|index| format!("shift.field{index}"))
            .collect();
        assert_eq!(
            check_collection_forward(&stored, &candidate, &oversized)
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let mut blank = input();
        blank.company_id = "  ".to_owned();
        assert_eq!(
            check_collection_forward(&stored, &candidate, &blank)
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
    }

    #[test]
    fn stored_jsons_accept_legacy_missing_preserved_and_reject_colliding_or_malformed() {
        let definition = base();
        let record = record_of(&definition);
        let values = collection_values_json(&record);
        let legacy = collection_record_from_jsons(&definition, &input(), &values, None).unwrap();
        assert_eq!(legacy, record);
        let legacy_null =
            collection_record_from_jsons(&definition, &input(), &values, Some(&Value::Null))
                .unwrap();
        assert_eq!(legacy_null, record);
        assert_eq!(
            collection_record_from_jsons(
                &definition,
                &input(),
                &values,
                Some(&json!({"note": "old"})),
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_PRESERVED_COLLISION"
        );
        assert_eq!(
            collection_record_from_jsons(&definition, &input(), &values, Some(&json!(["x"])))
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        assert_eq!(
            collection_record_from_jsons(
                &definition,
                &input(),
                &values,
                Some(&json!({"legacy": null})),
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        assert_eq!(
            collection_record_from_jsons(&definition, &input(), &json!(["x"]), None)
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let (next_values, next_preserved) = migrate_collection_jsons(
            &definition,
            &rev(2),
            &input(),
            &values,
            Some(&json!({})),
        )
        .unwrap();
        assert_eq!(next_values.get("note"), Some(&json!("hello")));
        assert_eq!(next_preserved, json!({}));
    }

    #[test]
    fn migrate_restores_preserved_only_when_the_value_still_fits_the_new_field() {
        let mut stored = base();
        stored
            .fields
            .push(field("secret", MenuFieldKind::Text, "shift.secret"));
        let mut record = record_of(&stored);
        record.values.insert("secret".to_owned(), json!("s3cr3t"));
        let removed = rev(2);
        let step = migrate_collection_record(&record, &stored, &removed, &input()).unwrap();
        assert_eq!(step.preserved.get("secret"), Some(&json!("s3cr3t")));
        assert!(!step.values.contains_key("secret"));
        let mut restored_def = rev(3);
        restored_def
            .fields
            .push(field("secret", MenuFieldKind::Text, "shift.secret"));
        let restored = migrate_collection_record(&step, &removed, &restored_def, &input()).unwrap();
        assert_eq!(restored.values.get("secret"), Some(&json!("s3cr3t")));
        assert!(!restored.preserved.contains_key("secret"));
        let mut incompatible = rev(3);
        incompatible
            .fields
            .push(field("secret", MenuFieldKind::Number, "shift.secret"));
        assert_eq!(
            migrate_collection_record(&step, &removed, &incompatible, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
    }

    #[test]
    fn typed_migration_rejects_null_preserved_values_like_the_json_path() {
        let stored = base();
        let candidate = rev(2);
        let mut poisoned = record_of(&stored);
        poisoned.preserved.insert("legacy".to_owned(), Value::Null);
        assert_eq!(
            migrate_collection_record(&poisoned, &stored, &candidate, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let current = rev(2);
        let mut poisoned_current = record_of(&current);
        poisoned_current
            .preserved
            .insert("legacy".to_owned(), Value::Null);
        assert_eq!(
            rollback_collection_record(&poisoned_current, &current, &base(), &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        assert_eq!(
            migrate_collection_records(
                &[record_of(&stored), poisoned],
                &stored,
                &candidate,
                &input(),
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let mut clean = record_of(&stored);
        clean.preserved.insert("legacy".to_owned(), json!(7));
        let migrated = migrate_collection_record(&clean, &stored, &candidate, &input()).unwrap();
        assert_eq!(migrated.preserved.get("legacy"), Some(&json!(7)));
    }

    #[test]
    fn read_rejects_reserved_identity_names_and_duplicate_targets() {
        let stored = base();
        let values = collection_values_json(&record_of(&stored));
        let mut reserved_def = rev(2);
        reserved_def
            .fields
            .push(field("id", MenuFieldKind::Text, "shift.memo"));
        assert_eq!(
            check_collection_forward(&stored, &reserved_def, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        assert_eq!(
            collection_record_from_jsons(
                &base(),
                &input(),
                &values,
                Some(&json!({"company_id": "other"})),
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let mut dup_binding = rev(2);
        dup_binding
            .fields
            .push(field("memo", MenuFieldKind::Text, "shift.note"));
        assert_eq!(
            check_collection_forward(&stored, &dup_binding, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        assert_eq!(
            collection_record_from_jsons(&dup_binding, &input(), &values, None)
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let mut dup_name = rev(2);
        dup_name
            .fields
            .push(field("note", MenuFieldKind::Text, "shift.memo"));
        assert_eq!(
            check_collection_forward(&stored, &dup_name, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
    }

    #[test]
    fn typed_migration_rejects_reserved_preserved_identity_keys() {
        let stored = base();
        let candidate = rev(2);
        let mut poisoned = record_of(&stored);
        poisoned
            .preserved
            .insert("menu_id".to_owned(), json!("menu-other"));
        assert_eq!(
            migrate_collection_record(&poisoned, &stored, &candidate, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let current = rev(2);
        let mut poisoned_current = record_of(&current);
        poisoned_current
            .preserved
            .insert("id".to_owned(), json!("foreign"));
        assert_eq!(
            rollback_collection_record(&poisoned_current, &current, &base(), &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        assert_eq!(
            migrate_collection_records(
                &[record_of(&stored), poisoned],
                &stored,
                &candidate,
                &input(),
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
    }

    #[test]
    fn migration_jsons_require_explicit_preserved_and_reject_direct_collisions() {
        let stored = base();
        let values = collection_values_json(&record_of(&stored));
        assert_eq!(
            migrate_collection_jsons(&stored, &rev(2), &input(), &values, None)
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        assert_eq!(
            rollback_collection_jsons(&rev(2), &stored, &input(), &values, None)
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        assert_eq!(
            collection_record_from_jsons(
                &stored,
                &input(),
                &json!({"note": "hello", "ghost": 1}),
                Some(&json!({"ghost": 2})),
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_PRESERVED_COLLISION"
        );
        let mut typed = record_of(&stored);
        typed.values.insert("ghost".to_owned(), json!(1));
        typed.preserved.insert("ghost".to_owned(), json!(2));
        assert_eq!(
            migrate_collection_record(&typed, &stored, &rev(2), &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_PRESERVED_COLLISION"
        );
        let mut typed_current = record_of(&rev(2));
        typed_current.values.insert("ghost".to_owned(), json!(1));
        typed_current.preserved.insert("ghost".to_owned(), json!(2));
        assert_eq!(
            rollback_collection_record(&typed_current, &rev(2), &stored, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_PRESERVED_COLLISION"
        );
        let (next_values, next_preserved) = migrate_collection_jsons(
            &stored,
            &rev(2),
            &input(),
            &values,
            Some(&json!({"legacy": 7})),
        )
        .unwrap();
        assert_eq!(next_values.get("note"), Some(&json!("hello")));
        assert_eq!(next_preserved, json!({"legacy": 7}));
    }

    #[test]
    fn record_identity_is_checked_before_the_pair_gate() {
        let stored = base();
        let candidate = rev(2);
        let mut foreign_menu = record_of(&stored);
        foreign_menu.menu_id = "menu-other".to_owned();
        assert_eq!(
            migrate_collection_record(&foreign_menu, &stored, &candidate, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        let mut foreign_collection = record_of(&stored);
        foreign_collection.collection = "ext_other_records".to_owned();
        assert_eq!(
            migrate_collection_record(&foreign_collection, &stored, &candidate, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        let mut kind = rev(2);
        named(&mut kind, "hours").kind = MenuFieldKind::Money;
        let mut stale = record_of(&stored);
        stale.version = 99;
        assert_eq!(
            migrate_collection_record(&stale, &stored, &kind, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_MISMATCH"
        );
        assert_eq!(
            migrate_collection_record(&record_of(&stored), &stored, &kind, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
        let current = rev(2);
        let mut foreign_current = record_of(&current);
        foreign_current.menu_id = "menu-other".to_owned();
        assert_eq!(
            rollback_collection_record(&foreign_current, &current, &stored, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        let mut destructive = base();
        named(&mut destructive, "hours").kind = MenuFieldKind::Money;
        let mut stale_current = record_of(&current);
        stale_current.version = 99;
        assert_eq!(
            rollback_collection_record(&stale_current, &current, &destructive, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_MISMATCH"
        );
        assert_eq!(
            rollback_collection_record(&record_of(&current), &current, &destructive, &input())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
    }

    #[test]
    fn migration_jsons_reject_null_preserved_like_missing_preserved() {
        let stored = base();
        let values = collection_values_json(&record_of(&stored));
        assert_eq!(
            migrate_collection_jsons(&stored, &rev(2), &input(), &values, Some(&Value::Null))
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let current_values = collection_values_json(&record_of(&rev(2)));
        assert_eq!(
            rollback_collection_jsons(
                &rev(2),
                &stored,
                &input(),
                &current_values,
                Some(&Value::Null),
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let (next_values, next_preserved) =
            migrate_collection_jsons(&stored, &rev(2), &input(), &values, Some(&json!({})))
                .unwrap();
        assert_eq!(next_values.get("note"), Some(&json!("hello")));
        assert_eq!(next_preserved, json!({}));
    }

    struct Ports {
        menus: Vec<MenuDefinition>,
    }

    impl SupplementaryMenuPorts for Ports {
        type Error = BusinessError;

        async fn published(
            &mut self,
            menu_id: &str,
            company_id: &str,
        ) -> Result<Option<MenuDefinition>, BusinessError> {
            Ok(self
                .menus
                .iter()
                .find(|value| value.id == menu_id && value.company_id == company_id)
                .cloned())
        }

        async fn pending_review(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, BusinessError> {
            Ok(None)
        }

        async fn save_pending_review(
            &mut self,
            _draft: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_published(
            &mut self,
            _definition: &MenuDefinition,
            _gate: &MenuPublishGate,
        ) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn save_draft(&mut self, _draft: &MenuDraftRecord) -> Result<(), BusinessError> {
            Ok(())
        }

        async fn load_draft(
            &mut self,
            _menu_id: &str,
            _company_id: &str,
        ) -> Result<Option<MenuDraftRecord>, BusinessError> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn forward_against_published_gates_on_the_stored_definition() {
        let mut ports = Ports {
            menus: vec![base()],
        };
        let mut candidate = rev(2);
        candidate
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let check = check_forward_against_published(&mut ports, &candidate, &input())
            .await
            .unwrap();
        assert!(check.compatible());
        assert_eq!(check.additions, vec!["extra".to_owned()]);
        named(&mut candidate, "extra").required = true;
        assert_eq!(
            check_forward_against_published(&mut ports, &candidate, &input())
                .await
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
        let mut empty = Ports { menus: Vec::new() };
        let missing = check_forward_against_published(&mut empty, &candidate, &input())
            .await
            .unwrap_err();
        assert_eq!(missing.code, "WORKSPACE_COLLECTION_MENU_NOT_FOUND");
        assert_eq!(missing.kind, FailureKind::NotFound);
        let mut foreign = input();
        foreign.company_id = "other".to_owned();
        assert_eq!(
            check_forward_against_published(&mut ports, &candidate, &foreign)
                .await
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
    }

    #[tokio::test]
    async fn rollback_against_published_checks_the_current_definition() {
        let mut current = rev(2);
        current.state = MenuDefinitionState::Published;
        current
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let mut ports = Ports {
            menus: vec![current],
        };
        let check = check_rollback_against_published(&mut ports, &base(), &input())
            .await
            .unwrap();
        assert!(check.compatible());
        assert_eq!(check.orphans, vec!["extra".to_owned()]);
        let mut empty = Ports { menus: Vec::new() };
        assert_eq!(
            check_rollback_against_published(&mut empty, &base(), &input())
                .await
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_MENU_NOT_FOUND"
        );
    }

    #[tokio::test]
    async fn published_gates_reject_non_published_stored_schema() {
        let mut draft = base();
        draft.state = MenuDefinitionState::Draft;
        let mut ports = Ports { menus: vec![draft] };
        let mut candidate = rev(2);
        candidate
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let forward =
            check_forward_against_published(&mut ports, &candidate, &input())
                .await
                .unwrap_err();
        assert_eq!(forward.code, "WORKSPACE_COLLECTION_MENU_NOT_FOUND");
        assert_eq!(forward.kind, FailureKind::NotFound);
        let mut current = rev(2);
        current
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let mut rollback_ports = Ports { menus: vec![current] };
        let rollback = check_rollback_against_published(&mut rollback_ports, &base(), &input())
            .await
            .unwrap_err();
        assert_eq!(rollback.code, "WORKSPACE_COLLECTION_MENU_NOT_FOUND");
        assert_eq!(rollback.kind, FailureKind::NotFound);
    }
}
