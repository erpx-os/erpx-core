use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MAX_FIELDS, MenuDefinition, MenuDefinitionState, MenuField, MenuFieldKind,
    MenuFieldRule, ValidatedMenuSubmission, identifier,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const MAX_TEXT_LEN: usize = 4000;
const MAX_ROLES: usize = 64;
const MAX_ROLE_LEN: usize = 64;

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

fn unsafe_conversion() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_COLLECTION_UNSAFE_CONVERSION",
        "A supplementary collection field kind change would reinterpret stored values unsafely.",
    )
}

fn binding_changed() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_COLLECTION_BINDING_CHANGED",
        "A supplementary collection field binding change would reinterpret stored values under a different extension field.",
    )
}

fn storage_changed() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_COLLECTION_STORAGE_CHANGED",
        "A supplementary collection migration may not retarget a different extension collection.",
    )
}

fn type_mismatch() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_COLLECTION_TYPE_MISMATCH",
        "A supplementary collection value does not match the published field type.",
    )
}

fn value_invalid() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_COLLECTION_VALUE_INVALID",
        "A supplementary collection value violates the published field constraints.",
    )
}

fn required_missing() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_COLLECTION_REQUIRED_MISSING",
        "A required supplementary collection field has no stored value or default.",
    )
}

fn unknown_field() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_COLLECTION_UNKNOWN_FIELD",
        "A supplementary collection value names a field that is not in the published supplementary menu.",
    )
}

fn field_not_permitted() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_COLLECTION_FIELD_NOT_PERMITTED",
        "The edit includes a supplementary collection field the actor may not set.",
    )
}

fn preserved_collision() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_COLLECTION_PRESERVED_COLLISION",
        "A preserved supplementary collection value collides with a field in the published supplementary menu.",
    )
}

fn preserved_tagged(extension: &str, value: &Value) -> Value {
    let mut object = serde_json::Map::new();
    object.insert(
        "extension_field".to_owned(),
        Value::String(extension.to_owned()),
    );
    object.insert("value".to_owned(), value.clone());
    Value::Object(object)
}

fn preserved_binding(value: &Value) -> Option<(&str, &Value)> {
    let object = value.as_object()?;
    if object.len() != 2 {
        return None;
    }
    Some((
        object.get("extension_field")?.as_str()?,
        object.get("value")?,
    ))
}

fn reserved_identity(name: &str) -> bool {
    matches!(
        name,
        "id" | "company_id" | "menu_id" | "collection" | "version"
    )
}

fn reserved_targets_ok(definition: &MenuDefinition) -> Result<(), BusinessError> {
    if definition
        .fields
        .iter()
        .any(|field| reserved_identity(&field.name))
    {
        return Err(invalid(
            "Provide supplementary collection fields without reserved identity names or duplicates.",
        ));
    }
    Ok(())
}

fn bounded(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 180 && !value.chars().any(char::is_control)
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !value
        .bytes()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    let year: i64 = value[..4].parse().unwrap_or(0);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..].parse().unwrap_or(0);
    if year < 1 || !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    day <= days
}

fn type_ok(field: &MenuField, value: &Value) -> bool {
    match field.kind {
        MenuFieldKind::Text | MenuFieldKind::Date => value.is_string(),
        MenuFieldKind::Number | MenuFieldKind::Money => value.as_i64().is_some(),
        MenuFieldKind::Boolean => value.is_boolean(),
    }
}

fn length_ok(field: &MenuField, value: &str) -> bool {
    let Some(rule) = &field.validation else {
        return true;
    };
    let len = value.chars().count() as i64;
    !(rule.min_length.is_some_and(|min| len < min) || rule.max_length.is_some_and(|max| len > max))
}

fn numeric_ok(field: &MenuField, value: i64) -> bool {
    let Some(rule) = &field.validation else {
        return true;
    };
    !(rule.min_value.is_some_and(|min| value < min)
        || rule.max_value.is_some_and(|max| value > max))
}

fn value_ok(field: &MenuField, value: &Value) -> bool {
    match field.kind {
        MenuFieldKind::Text => match value.as_str() {
            Some(text) => {
                text.chars().count() <= MAX_TEXT_LEN
                    && !text.chars().any(|character| {
                        character.is_control() && character != '\n' && character != '\t'
                    })
                    && length_ok(field, text)
            }
            None => false,
        },
        MenuFieldKind::Date => match value.as_str() {
            Some(text) => valid_date(text) && length_ok(field, text),
            None => false,
        },
        MenuFieldKind::Number | MenuFieldKind::Money => match value.as_i64() {
            Some(number) => numeric_ok(field, number),
            None => false,
        },
        MenuFieldKind::Boolean => value.is_boolean(),
    }
}

fn check_value(field: &MenuField, value: &Value) -> Result<(), BusinessError> {
    if !type_ok(field, value) {
        return Err(type_mismatch());
    }
    if !value_ok(field, value) {
        return Err(value_invalid());
    }
    Ok(())
}

fn default_ok(field: &MenuField) -> bool {
    field
        .default
        .as_ref()
        .is_some_and(|default| check_value(field, default).is_ok())
}

fn bound_tightened(before: Option<i64>, after: Option<i64>, min: bool) -> bool {
    match (before, after) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(before), Some(after)) => {
            if min {
                after > before
            } else {
                after < before
            }
        }
    }
}

fn tightened(before: &MenuField, after: &MenuField) -> bool {
    let empty = MenuFieldRule::default();
    let before_rule = before.validation.as_ref().unwrap_or(&empty);
    let after_rule = after.validation.as_ref().unwrap_or(&empty);
    match after.kind {
        MenuFieldKind::Text | MenuFieldKind::Date => {
            bound_tightened(before_rule.min_length, after_rule.min_length, true)
                || bound_tightened(before_rule.max_length, after_rule.max_length, false)
        }
        MenuFieldKind::Number | MenuFieldKind::Money => {
            bound_tightened(before_rule.min_value, after_rule.min_value, true)
                || bound_tightened(before_rule.max_value, after_rule.max_value, false)
        }
        MenuFieldKind::Boolean => false,
    }
}

fn audience_narrowed(before: &[String], after: &[String]) -> bool {
    if after.is_empty() {
        return false;
    }
    if before.is_empty() {
        return true;
    }
    let before_set: BTreeSet<&str> = before.iter().map(String::as_str).collect();
    let after_set: BTreeSet<&str> = after.iter().map(String::as_str).collect();
    !after_set.is_superset(&before_set)
}

fn narrowed_field(before: &MenuField, after: &MenuField) -> bool {
    audience_narrowed(&before.audience, &after.audience)
        || audience_narrowed(&before.read_audience, &after.read_audience)
        || audience_narrowed(&before.export_audience, &after.export_audience)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionBlock {
    VersionNotAdvancing,
    StorageChanged,
    UnsafeConversion,
    BindingChanged,
    RequiredWithoutDefault,
    ValidationTightened,
}

impl CollectionBlock {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VersionNotAdvancing => "version-not-advancing",
            Self::StorageChanged => "storage-changed",
            Self::UnsafeConversion => "unsafe-conversion",
            Self::BindingChanged => "binding-changed",
            Self::RequiredWithoutDefault => "required-without-default",
            Self::ValidationTightened => "validation-tightened",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RevisionCheck {
    pub blocks: Vec<CollectionBlock>,
    pub orphans: Vec<String>,
    pub additions: Vec<String>,
    pub narrowed: Vec<String>,
}

impl RevisionCheck {
    pub fn compatible(&self) -> bool {
        self.blocks.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CollectionRecord {
    pub company_id: String,
    pub menu_id: String,
    pub collection: String,
    pub version: i64,
    pub values: BTreeMap<String, Value>,
    pub preserved: BTreeMap<String, Value>,
}

impl CollectionRecord {
    pub fn from_validated(
        validated: &ValidatedMenuSubmission,
        definition: &MenuDefinition,
        approved: &ApprovedFields,
    ) -> Result<Self, BusinessError> {
        let record = Self {
            company_id: validated.company_id.clone(),
            menu_id: validated.menu_id.clone(),
            collection: validated.collection.clone(),
            version: validated.version,
            values: validated
                .values
                .iter()
                .map(|(name, value)| (name.clone(), value.as_json()))
                .collect(),
            preserved: BTreeMap::new(),
        };
        check_record(&record, definition, approved)?;
        Ok(record)
    }
}

fn check_structure(
    record: &CollectionRecord,
    definition: &MenuDefinition,
    approved: &ApprovedFields,
) -> Result<(), BusinessError> {
    definition.validate_approved(approved)?;
    reserved_targets_ok(definition)?;
    if !bounded(&record.company_id) || !bounded(&record.menu_id) || !bounded(&record.collection) {
        return Err(invalid(
            "Provide a Company scoped supplementary collection record identity.",
        ));
    }
    if record.company_id != definition.company_id
        || record.menu_id != definition.id
        || record.collection != definition.storage.collection
    {
        return Err(scope_mismatch());
    }
    if record.version != definition.version {
        return Err(version_mismatch());
    }
    if record.values.len() > MAX_FIELDS || record.preserved.len() > MAX_FIELDS {
        return Err(invalid(
            "Provide at most 100 supplementary collection values and 100 preserved values.",
        ));
    }
    let by_name: BTreeMap<&str, &MenuField> = definition
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field))
        .collect();
    for (name, value) in &record.values {
        if !identifier(name) {
            return Err(invalid(
                "Provide snake_case supplementary collection field names.",
            ));
        }
        let Some(field) = by_name.get(name.as_str()).copied() else {
            return Err(unknown_field());
        };
        if value.is_null() {
            return Err(value_invalid());
        }
        check_value(field, value)?;
    }
    let mut tags: BTreeSet<&str> = BTreeSet::new();
    for (name, value) in &record.preserved {
        if !identifier(name) {
            return Err(invalid(
                "Provide snake_case supplementary collection preserved field names.",
            ));
        }
        if reserved_identity(name) {
            return Err(invalid(
                "Provide supplementary collection preserved values without reserved identity names.",
            ));
        }
        if by_name.contains_key(name.as_str()) {
            return Err(preserved_collision());
        }
        if value.is_null() {
            return Err(invalid(
                "Provide supplementary collection preserved values without nulls.",
            ));
        }
        match preserved_binding(value) {
            Some((extension, inner)) => {
                if inner.is_null() {
                    return Err(invalid(
                        "Provide supplementary collection preserved values without nulls.",
                    ));
                }
                if !bounded(extension) {
                    return Err(invalid(
                        "Provide valid supplementary collection preserved extension fields.",
                    ));
                }
                if !tags.insert(extension) {
                    return Err(invalid(
                        "Provide supplementary collection preserved values with distinct extension fields.",
                    ));
                }
            }
            None => {
                if value
                    .as_object()
                    .is_some_and(|object| object.contains_key("extension_field"))
                {
                    return Err(invalid(
                        "Provide valid supplementary collection preserved extension fields.",
                    ));
                }
            }
        }
    }
    Ok(())
}

pub fn check_record(
    record: &CollectionRecord,
    definition: &MenuDefinition,
    approved: &ApprovedFields,
) -> Result<(), BusinessError> {
    check_structure(record, definition, approved)?;
    if definition
        .fields
        .iter()
        .any(|field| field.required && !record.values.contains_key(&field.name))
    {
        return Err(required_missing());
    }
    Ok(())
}

fn push_block(blocks: &mut Vec<CollectionBlock>, block: CollectionBlock) {
    if !blocks.contains(&block) {
        blocks.push(block);
    }
}

fn normalized(definition: &MenuDefinition) -> MenuDefinition {
    let mut copy = definition.clone();
    copy.version = 0;
    copy.state = MenuDefinitionState::Draft;
    copy
}

fn pair_check(
    from: &MenuDefinition,
    to: &MenuDefinition,
    approved: &ApprovedFields,
    rollback: bool,
) -> Result<RevisionCheck, BusinessError> {
    from.validate_approved(approved)?;
    to.validate_approved(approved)?;
    reserved_targets_ok(from)?;
    reserved_targets_ok(to)?;
    if from.id != to.id || from.company_id != to.company_id {
        return Err(scope_mismatch());
    }
    let mut before = from.clone();
    before.materialize_audiences();
    let mut after = to.clone();
    after.materialize_audiences();
    let mut blocks: Vec<CollectionBlock> = Vec::new();
    let changed = normalized(&before) != normalized(&after);
    let version_blocked = if rollback {
        after.version > before.version || (changed && after.version == before.version)
    } else {
        after.version < before.version || (changed && after.version == before.version)
    };
    if version_blocked {
        push_block(&mut blocks, CollectionBlock::VersionNotAdvancing);
    }
    if before.storage.collection != after.storage.collection {
        push_block(&mut blocks, CollectionBlock::StorageChanged);
    }
    let before_by_name: BTreeMap<&str, &MenuField> = before
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field))
        .collect();
    let before_by_extension: BTreeMap<&str, &MenuField> = before
        .fields
        .iter()
        .map(|field| (field.extension_field.as_str(), field))
        .collect();
    let after_by_name: BTreeMap<&str, &MenuField> = after
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field))
        .collect();
    let after_extensions: BTreeSet<&str> = after
        .fields
        .iter()
        .map(|field| field.extension_field.as_str())
        .collect();
    let mut orphans: Vec<String> = Vec::new();
    let mut additions: Vec<String> = Vec::new();
    let mut narrowed: Vec<String> = Vec::new();
    for (name, after_field) in &after_by_name {
        let by_name = before_by_name.get(name).copied();
        let rebound = by_name
            .is_some_and(|old| old.extension_field != after_field.extension_field);
        if rebound {
            push_block(&mut blocks, CollectionBlock::BindingChanged);
            if before_by_extension
                .get(after_field.extension_field.as_str())
                .is_some_and(|old| old.kind != after_field.kind)
            {
                push_block(&mut blocks, CollectionBlock::UnsafeConversion);
            }
            if after_field.required && !default_ok(after_field) {
                push_block(&mut blocks, CollectionBlock::RequiredWithoutDefault);
            }
        } else if let Some(before_field) =
            before_by_extension.get(after_field.extension_field.as_str()).copied()
        {
            if before_field.kind != after_field.kind {
                push_block(&mut blocks, CollectionBlock::UnsafeConversion);
            }
            if after_field.required && !before_field.required && !default_ok(after_field) {
                push_block(&mut blocks, CollectionBlock::RequiredWithoutDefault);
            }
            if tightened(before_field, after_field) {
                push_block(&mut blocks, CollectionBlock::ValidationTightened);
            }
            if narrowed_field(before_field, after_field) {
                narrowed.push(name.to_string());
            }
        } else {
            additions.push(name.to_string());
            if after_field.required && !default_ok(after_field) {
                push_block(&mut blocks, CollectionBlock::RequiredWithoutDefault);
            }
        }
    }
    for (name, before_field) in &before_by_name {
        if !after_extensions.contains(before_field.extension_field.as_str())
            && !after_by_name.contains_key(name)
        {
            orphans.push(name.to_string());
        }
    }
    Ok(RevisionCheck {
        blocks,
        orphans,
        additions,
        narrowed,
    })
}

pub fn check_forward(
    stored: &MenuDefinition,
    candidate: &MenuDefinition,
    approved: &ApprovedFields,
) -> Result<RevisionCheck, BusinessError> {
    pair_check(stored, candidate, approved, false)
}

pub fn check_rollback(
    current: &MenuDefinition,
    target: &MenuDefinition,
    approved: &ApprovedFields,
) -> Result<RevisionCheck, BusinessError> {
    pair_check(current, target, approved, true)
}

pub fn migrate_record(
    record: &CollectionRecord,
    from: &MenuDefinition,
    to: &MenuDefinition,
    approved: &ApprovedFields,
) -> Result<CollectionRecord, BusinessError> {
    check_structure(record, from, approved)?;
    to.validate_approved(approved)?;
    reserved_targets_ok(to)?;
    if from.id != to.id || from.company_id != to.company_id {
        return Err(scope_mismatch());
    }
    if to.storage.collection != from.storage.collection {
        return Err(storage_changed());
    }
    if from.version == to.version {
        let mut before = from.clone();
        before.materialize_audiences();
        let mut after = to.clone();
        after.materialize_audiences();
        if normalized(&before) != normalized(&after) {
            return Err(version_mismatch());
        }
    }
    let from_by_name: BTreeMap<&str, &MenuField> = from
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field))
        .collect();
    let from_by_extension: BTreeMap<&str, &MenuField> = from
        .fields
        .iter()
        .map(|field| (field.extension_field.as_str(), field))
        .collect();
    for field in &to.fields {
        if from_by_name
            .get(field.name.as_str())
            .is_some_and(|old| old.extension_field != field.extension_field)
        {
            return Err(binding_changed());
        }
        if let Some(old) = from_by_extension.get(field.extension_field.as_str()).copied() {
            if old.kind != field.kind {
                return Err(unsafe_conversion());
            }
        }
    }
    let mut values: BTreeMap<String, Value> = BTreeMap::new();
    let mut preserved: BTreeMap<String, Value> = record.preserved.clone();
    for field in &to.fields {
        if let Some(old) =
            from_by_extension.get(field.extension_field.as_str()).copied()
        {
            let shadow = preserved.remove(&field.name);
            match record.values.get(&old.name) {
                Some(value) => {
                    check_value(field, value)?;
                    values.insert(field.name.clone(), value.clone());
                }
                None => {
                    if field.required
                        && shadow
                            .as_ref()
                            .and_then(preserved_binding)
                            .is_some_and(|(extension, inner)| {
                                extension != field.extension_field.as_str()
                                    && (!type_ok(field, inner) || !value_ok(field, inner))
                            })
                    {
                        return Err(unsafe_conversion());
                    }
                    let mut rescued = match shadow.as_ref().and_then(preserved_binding) {
                        Some((extension, value))
                            if extension == field.extension_field.as_str() =>
                        {
                            Some(value.clone())
                        }
                        Some(_) => None,
                        None => shadow.clone(),
                    };
                    if rescued.is_none() {
                        let found = preserved.iter().find_map(|(name, value)| {
                            preserved_binding(value).and_then(|(extension, inner)| {
                                if extension == field.extension_field.as_str() {
                                    Some((name.clone(), inner.clone()))
                                } else {
                                    None
                                }
                            })
                        });
                        if let Some((name, value)) = found {
                            preserved.remove(&name);
                            rescued = Some(value);
                        }
                    }
                    match rescued {
                        Some(value) => {
                            if !type_ok(field, &value) || !value_ok(field, &value) {
                                return Err(unsafe_conversion());
                            }
                            values.insert(field.name.clone(), value);
                        }
                        None if field.required => match &field.default {
                            Some(default) => {
                                check_value(field, default)?;
                                values.insert(field.name.clone(), default.clone());
                            }
                            None => return Err(required_missing()),
                        },
                        None => {}
                    }
                }
            }
        } else {
            let same_name = preserved.remove(&field.name);
            if field.required
                && same_name
                    .as_ref()
                    .and_then(preserved_binding)
                    .is_some_and(|(extension, inner)| {
                        extension != field.extension_field.as_str()
                            && (!type_ok(field, inner) || !value_ok(field, inner))
                    })
            {
                return Err(unsafe_conversion());
            }
            let mut restored = match same_name.as_ref().and_then(preserved_binding) {
                Some((extension, value)) if extension == field.extension_field.as_str() => {
                    Some(value.clone())
                }
                Some(_) => None,
                None => same_name.clone(),
            };
            if restored.is_none() {
                let renamed = preserved.iter().find_map(|(name, value)| {
                    preserved_binding(value).and_then(|(extension, inner)| {
                        if extension == field.extension_field.as_str() {
                            Some((name.clone(), inner.clone()))
                        } else {
                            None
                        }
                    })
                });
                if let Some((name, value)) = renamed {
                    preserved.remove(&name);
                    restored = Some(value);
                }
            }
            match restored {
                Some(value) => {
                    if !type_ok(field, &value) || !value_ok(field, &value) {
                        return Err(unsafe_conversion());
                    }
                    values.insert(field.name.clone(), value);
                }
                None if field.required => match &field.default {
                    Some(default) => {
                        check_value(field, default)?;
                        values.insert(field.name.clone(), default.clone());
                    }
                    None => return Err(required_missing()),
                },
                None => {}
            }
        }
    }
    let to_names: BTreeSet<&str> = to.fields.iter().map(|field| field.name.as_str()).collect();
    let to_extensions: BTreeSet<&str> =
        to.fields.iter().map(|field| field.extension_field.as_str()).collect();
    for old in &from.fields {
        if !to_extensions.contains(old.extension_field.as_str())
            && !to_names.contains(old.name.as_str())
        {
            if let Some(value) = record.values.get(&old.name) {
                preserved.insert(
                    old.name.clone(),
                    preserved_tagged(&old.extension_field, value),
                );
            }
        }
    }
    let migrated = CollectionRecord {
        company_id: to.company_id.clone(),
        menu_id: to.id.clone(),
        collection: to.storage.collection.clone(),
        version: to.version,
        values,
        preserved,
    };
    check_record(&migrated, to, approved)?;
    Ok(migrated)
}

pub fn rollback_record(
    record: &CollectionRecord,
    current: &MenuDefinition,
    target: &MenuDefinition,
    approved: &ApprovedFields,
) -> Result<CollectionRecord, BusinessError> {
    migrate_record(record, current, target, approved)
}

pub fn apply_edit(
    record: &CollectionRecord,
    definition: &MenuDefinition,
    approved: &ApprovedFields,
    actor_roles: &BTreeSet<String>,
    authorized_fields: &BTreeSet<String>,
    money_allowed: bool,
    edit: &BTreeMap<String, Value>,
) -> Result<CollectionRecord, BusinessError> {
    check_record(record, definition, approved)?;
    if actor_roles.len() > MAX_ROLES
        || actor_roles.iter().any(|role| {
            role.trim().is_empty()
                || role.chars().count() > MAX_ROLE_LEN
                || role.chars().any(char::is_control)
        })
    {
        return Err(invalid(
            "Provide bounded supplementary collection actor roles.",
        ));
    }
    if edit.len() > MAX_FIELDS {
        return Err(invalid(
            "Provide at most 100 supplementary collection field edits.",
        ));
    }
    let by_name: BTreeMap<&str, &MenuField> = definition
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field))
        .collect();
    let mut edited = record.clone();
    for (name, raw) in edit {
        let Some(field) = by_name.get(name.as_str()).copied() else {
            return Err(unknown_field());
        };
        let permitted = authorized_fields.contains(name.as_str())
            && field.write_permitted(actor_roles)
            && (field.kind != MenuFieldKind::Money || money_allowed);
        if !permitted {
            return Err(field_not_permitted());
        }
        if raw.is_null() {
            if field.required {
                return Err(required_missing());
            }
            edited.values.remove(name);
            continue;
        }
        check_value(field, raw)?;
        edited.values.insert(name.clone(), raw.clone());
    }
    Ok(edited)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::domain_supplementary_menu::{MenuFieldRule, MenuStorageBinding, MenuSubmission};
    use serde_json::json;

    fn approved() -> ApprovedFields {
        ApprovedFields::new(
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
            .map(str::to_owned),
        )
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
        note.audience = vec!["managers".to_owned()];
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

    fn roles(tags: &[&str]) -> BTreeSet<String> {
        tags.iter().map(|tag| tag.to_string()).collect()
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
    fn block_labels_are_stable() {
        assert_eq!(
            CollectionBlock::UnsafeConversion.as_str(),
            "unsafe-conversion"
        );
        assert_eq!(
            CollectionBlock::VersionNotAdvancing.as_str(),
            "version-not-advancing"
        );
        assert_eq!(
            CollectionBlock::RequiredWithoutDefault.as_str(),
            "required-without-default"
        );
        assert_eq!(
            CollectionBlock::ValidationTightened.as_str(),
            "validation-tightened"
        );
    }

    #[test]
    fn forward_label_title_and_reorder_changes_are_compatible() {
        let mut candidate = rev(2);
        candidate.title = "Shift notes".to_owned();
        named(&mut candidate, "note").label = "Shift note".to_owned();
        candidate.fields.swap(0, 1);
        let check = check_forward(&base(), &candidate, &approved()).unwrap();
        assert!(check.compatible());
        assert!(check.orphans.is_empty());
        assert!(check.additions.is_empty());
    }

    #[test]
    fn forward_optional_addition_compatible_required_addition_blocks_without_default() {
        let mut candidate = rev(2);
        candidate
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let check = check_forward(&base(), &candidate, &approved()).unwrap();
        assert!(check.compatible());
        assert_eq!(check.additions, vec!["extra".to_owned()]);
        named(&mut candidate, "extra").required = true;
        let check = check_forward(&base(), &candidate, &approved()).unwrap();
        assert!(!check.compatible());
        assert!(
            check
                .blocks
                .contains(&CollectionBlock::RequiredWithoutDefault)
        );
        named(&mut candidate, "extra").default = Some(json!("x"));
        let check = check_forward(&base(), &candidate, &approved()).unwrap();
        assert!(check.compatible());
    }

    #[test]
    fn forward_removed_field_is_preservable_not_blocking() {
        let mut candidate = rev(2);
        candidate.fields.retain(|item| item.name != "reviewed");
        let check = check_forward(&base(), &candidate, &approved()).unwrap();
        assert!(check.compatible());
        assert_eq!(check.orphans, vec!["reviewed".to_owned()]);
    }

    #[test]
    fn forward_kind_binding_and_storage_changes_block() {
        let mut kind = rev(2);
        named(&mut kind, "hours").kind = MenuFieldKind::Money;
        let check = check_forward(&base(), &kind, &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::UnsafeConversion));
        let mut binding = rev(2);
        named(&mut binding, "hours").extension_field = "shift.memo".to_owned();
        let check = check_forward(&base(), &binding, &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::BindingChanged));
        let mut storage = rev(2);
        storage.storage.collection = "ext_shift_notes".to_owned();
        let check = check_forward(&base(), &storage, &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::StorageChanged));
    }

    #[test]
    fn text_to_date_narrowing_blocks_forward_and_migration() {
        let stored = base();
        let record = record_of(&stored);
        let mut narrowed = rev(2);
        named(&mut narrowed, "note").kind = MenuFieldKind::Date;
        let check = check_forward(&stored, &narrowed, &approved()).unwrap();
        assert!(!check.compatible());
        assert!(check.blocks.contains(&CollectionBlock::UnsafeConversion));
        assert_eq!(
            migrate_record(&record, &stored, &narrowed, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
        let mut renamed = rev(2);
        let note = named(&mut renamed, "note");
        note.name = "shift_note".to_owned();
        note.kind = MenuFieldKind::Date;
        let check = check_forward(&stored, &renamed, &approved()).unwrap();
        assert!(!check.compatible());
        assert!(check.blocks.contains(&CollectionBlock::UnsafeConversion));
        assert_eq!(
            migrate_record(&record, &stored, &renamed, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
        let mut added = rev(2);
        added
            .fields
            .push(field("memo", MenuFieldKind::Date, "shift.memo"));
        let check = check_forward(&stored, &added, &approved()).unwrap();
        assert!(check.compatible());
        assert_eq!(check.additions, vec!["memo".to_owned()]);
    }

    #[test]
    fn forward_version_must_advance_when_content_changes() {
        let mut same_version = base();
        same_version.title = "Other".to_owned();
        let check = check_forward(&base(), &same_version, &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::VersionNotAdvancing));
        let check = check_forward(&base(), &base(), &approved()).unwrap();
        assert!(check.compatible());
    }

    #[test]
    fn identical_content_version_regression_blocks_both_directions() {
        let forward = check_forward(&rev(2), &base(), &approved()).unwrap();
        assert!(!forward.compatible());
        assert!(
            forward
                .blocks
                .contains(&CollectionBlock::VersionNotAdvancing)
        );
        let rollback = check_rollback(&base(), &rev(2), &approved()).unwrap();
        assert!(!rollback.compatible());
        assert!(
            rollback
                .blocks
                .contains(&CollectionBlock::VersionNotAdvancing)
        );
        assert!(
            check_forward(&base(), &base(), &approved())
                .unwrap()
                .compatible()
        );
        assert!(
            check_rollback(&rev(2), &rev(2), &approved())
                .unwrap()
                .compatible()
        );
    }

    #[test]
    fn forward_required_tightening_blocks_without_default_only() {
        let mut candidate = rev(2);
        named(&mut candidate, "hours").required = true;
        let check = check_forward(&base(), &candidate, &approved()).unwrap();
        assert!(
            check
                .blocks
                .contains(&CollectionBlock::RequiredWithoutDefault)
        );
        named(&mut candidate, "hours").default = Some(json!(0));
        let check = check_forward(&base(), &candidate, &approved()).unwrap();
        assert!(check.compatible());
    }

    #[test]
    fn forward_required_invalid_defaults_block_even_when_present() {
        let rule = MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(10),
            max_value: None,
        };
        let mut stored = rev(1);
        stored.state = MenuDefinitionState::Published;
        named(&mut stored, "hours").validation = Some(rule.clone());
        let mut tightening = rev(2);
        named(&mut tightening, "hours").validation = Some(rule);
        named(&mut tightening, "hours").required = true;
        named(&mut tightening, "hours").default = Some(json!(5));
        let check = check_forward(&stored, &tightening, &approved()).unwrap();
        assert!(!check.compatible());
        assert!(
            check
                .blocks
                .contains(&CollectionBlock::RequiredWithoutDefault)
        );
        named(&mut tightening, "hours").default = Some(json!(10));
        let check = check_forward(&stored, &tightening, &approved()).unwrap();
        assert!(check.compatible());
        let mut added = rev(2);
        let mut extra = field("extra", MenuFieldKind::Text, "shift.extra");
        extra.required = true;
        extra.validation = Some(MenuFieldRule {
            min_length: Some(1),
            max_length: None,
            min_value: None,
            max_value: None,
        });
        extra.default = Some(json!(""));
        added.fields.push(extra);
        let check = check_forward(&base(), &added, &approved()).unwrap();
        assert!(
            check
                .blocks
                .contains(&CollectionBlock::RequiredWithoutDefault)
        );
        let mut dated = rev(2);
        let mut when = field("memo", MenuFieldKind::Date, "shift.memo");
        when.required = true;
        when.default = Some(json!("2023-02-29"));
        dated.fields.push(when);
        let check = check_forward(&base(), &dated, &approved()).unwrap();
        assert!(
            check
                .blocks
                .contains(&CollectionBlock::RequiredWithoutDefault)
        );
        let mut mistyped = rev(2);
        let mut bad = field("extra", MenuFieldKind::Text, "shift.extra");
        bad.required = true;
        bad.default = Some(json!(42));
        mistyped.fields.push(bad);
        assert_eq!(
            check_forward(&base(), &mistyped, &approved())
                .unwrap_err()
                .code,
            "MENU_DEFINITION_INVALID"
        );
    }

    #[test]
    fn forward_validation_tightening_blocks_loosening_passes() {
        let mut stored = rev(1);
        stored.state = MenuDefinitionState::Published;
        named(&mut stored, "note").validation = Some(MenuFieldRule {
            min_length: Some(1),
            max_length: Some(200),
            min_value: None,
            max_value: None,
        });
        let mut tighter = rev(2);
        named(&mut tighter, "note").validation = Some(MenuFieldRule {
            min_length: Some(1),
            max_length: Some(100),
            min_value: None,
            max_value: None,
        });
        let check = check_forward(&stored, &tighter, &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::ValidationTightened));
        let mut looser = rev(2);
        named(&mut looser, "note").validation = Some(MenuFieldRule {
            min_length: Some(1),
            max_length: Some(300),
            min_value: None,
            max_value: None,
        });
        let check = check_forward(&stored, &looser, &approved()).unwrap();
        assert!(check.compatible());
    }

    #[test]
    fn forward_ignores_bounds_that_kind_never_enforces() {
        let mut number_length = rev(2);
        named(&mut number_length, "hours").validation = Some(MenuFieldRule {
            min_length: Some(3),
            max_length: None,
            min_value: None,
            max_value: None,
        });
        let check = check_forward(&base(), &number_length, &approved()).unwrap();
        assert!(check.compatible());
        let mut boolean_bound = rev(2);
        named(&mut boolean_bound, "reviewed").validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(1),
            max_value: None,
        });
        let check = check_forward(&base(), &boolean_bound, &approved()).unwrap();
        assert!(check.compatible());
        let mut text_value = rev(2);
        named(&mut text_value, "note").validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(5),
            max_value: None,
        });
        let check = check_forward(&base(), &text_value, &approved()).unwrap();
        assert!(check.compatible());
        let mut number_value = rev(2);
        named(&mut number_value, "hours").validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(10),
            max_value: None,
        });
        let check = check_forward(&base(), &number_value, &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::ValidationTightened));
    }

    #[test]
    fn forward_audience_narrowing_is_reported_not_blocking() {
        let mut candidate = rev(2);
        named(&mut candidate, "hours").audience = vec!["managers".to_owned()];
        named(&mut candidate, "note").audience = vec!["managers".to_owned(), "auditors".to_owned()];
        let check = check_forward(&base(), &candidate, &approved()).unwrap();
        assert!(check.compatible());
        assert_eq!(check.narrowed, vec!["hours".to_owned()]);
    }

    #[test]
    fn audience_widening_to_universal_is_not_narrowed_but_literal_star_is() {
        let mut stored = base();
        named(&mut stored, "hours").audience = vec!["managers".to_owned()];
        named(&mut stored, "hours").read_audience = vec!["managers".to_owned()];
        named(&mut stored, "hours").export_audience = vec!["managers".to_owned()];
        let widened = rev(2);
        let check = check_forward(&stored, &widened, &approved()).unwrap();
        assert!(check.compatible());
        assert!(check.narrowed.is_empty());
        let mut star = rev(2);
        named(&mut star, "hours").audience = vec!["*".to_owned()];
        let check = check_forward(&base(), &star, &approved()).unwrap();
        assert!(check.compatible());
        assert_eq!(check.narrowed, vec!["hours".to_owned()]);
    }

    #[test]
    fn migrate_preserves_value_under_narrowed_audience() {
        let stored = base();
        let record = record_of(&stored);
        let mut candidate = rev(2);
        named(&mut candidate, "hours").audience = vec!["managers".to_owned()];
        let check = check_forward(&stored, &candidate, &approved()).unwrap();
        assert!(check.compatible());
        assert_eq!(check.narrowed, vec!["hours".to_owned()]);
        let migrated = migrate_record(&record, &stored, &candidate, &approved()).unwrap();
        assert_eq!(migrated.version, 2);
        assert_eq!(migrated.values.get("hours"), Some(&json!(8)));
        assert!(!migrated.preserved.contains_key("hours"));
        check_record(&migrated, &candidate, &approved()).unwrap();
        let mut same_version = base();
        named(&mut same_version, "hours").audience = vec!["managers".to_owned()];
        assert_eq!(
            migrate_record(&record, &stored, &same_version, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_MISMATCH"
        );
    }

    #[test]
    fn forward_checks_isolate_company_and_menu_and_reuse_definition_policy() {
        let mut other_company = rev(2);
        other_company.company_id = "other".to_owned();
        assert_eq!(
            check_forward(&base(), &other_company, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        let mut other_menu = rev(2);
        other_menu.id = "menu-other".to_owned();
        assert_eq!(
            check_forward(&base(), &other_menu, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        let mut unapproved = rev(2);
        named(&mut unapproved, "hours").extension_field = "shift.unknown".to_owned();
        assert_eq!(
            check_forward(&base(), &unapproved, &approved())
                .unwrap_err()
                .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
        let mut core = rev(2);
        core.storage.collection = "core_shift_records".to_owned();
        assert_eq!(
            check_forward(&base(), &core, &approved()).unwrap_err().code,
            "MENU_DEFINITION_CORE_BINDING"
        );
    }

    #[test]
    fn rollback_to_earlier_compatible_revision_reports_newer_fields_as_orphans() {
        let mut current = rev(2);
        current.title = "Shift notes".to_owned();
        current
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let check = check_rollback(&current, &base(), &approved()).unwrap();
        assert!(check.compatible());
        assert_eq!(check.orphans, vec!["extra".to_owned()]);
        assert!(check.additions.is_empty());
    }

    #[test]
    fn rollback_blocks_kind_change_same_version_and_newer_target() {
        let mut current = rev(2);
        named(&mut current, "note").kind = MenuFieldKind::Number;
        let check = check_rollback(&current, &base(), &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::UnsafeConversion));
        let mut different_two = rev(2);
        different_two.title = "Other".to_owned();
        let check = check_rollback(&rev(2), &different_two, &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::VersionNotAdvancing));
        let mut newer = rev(3);
        newer.title = "Other".to_owned();
        let check = check_rollback(&rev(2), &newer, &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::VersionNotAdvancing));
    }

    #[test]
    fn rollback_blocks_restoring_required_without_default() {
        let mut target = base();
        named(&mut target, "hours").required = true;
        let current = rev(2);
        let check = check_rollback(&current, &target, &approved()).unwrap();
        assert!(
            check
                .blocks
                .contains(&CollectionBlock::RequiredWithoutDefault)
        );
    }

    #[test]
    fn migrate_carries_values_and_preserves_removed_field_verbatim() {
        let stored = base();
        let record = record_of(&stored);
        let before = record.clone();
        let mut candidate = rev(2);
        candidate.fields.retain(|item| item.name != "reviewed");
        candidate
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let migrated = migrate_record(&record, &stored, &candidate, &approved()).unwrap();
        assert_eq!(record, before);
        assert_eq!(migrated.version, 2);
        assert_eq!(migrated.company_id, "company");
        assert_eq!(migrated.menu_id, "menu-shift-record");
        assert_eq!(migrated.collection, "ext_shift_records");
        assert_eq!(migrated.values.get("note"), Some(&json!("hello")));
        assert_eq!(migrated.values.get("hours"), Some(&json!(8)));
        assert_eq!(migrated.values.get("amount"), Some(&json!(1250)));
        assert!(!migrated.values.contains_key("reviewed"));
        assert_eq!(
            migrated.preserved.get("reviewed"),
            Some(&json!({"extension_field": "shift.reviewed", "value": true}))
        );
        assert!(!migrated.values.contains_key("extra"));
        check_record(&migrated, &candidate, &approved()).unwrap();
    }

    #[test]
    fn migrate_rejects_kind_binding_and_storage_reinterpretation() {
        let stored = base();
        let record = record_of(&stored);
        let mut kind = rev(2);
        named(&mut kind, "amount").kind = MenuFieldKind::Number;
        assert_eq!(
            migrate_record(&record, &stored, &kind, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
        let mut binding = rev(2);
        named(&mut binding, "amount").extension_field = "shift.memo".to_owned();
        assert_eq!(
            migrate_record(&record, &stored, &binding, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_BINDING_CHANGED"
        );
        let mut storage = rev(2);
        storage.storage.collection = "ext_shift_notes".to_owned();
        assert_eq!(
            migrate_record(&record, &stored, &storage, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_STORAGE_CHANGED"
        );
    }

    #[test]
    fn migrate_fills_required_defaults_and_rejects_missing_required_values() {
        let stored = base();
        let mut record = record_of(&stored);
        record.values.remove("hours");
        let mut tightening = rev(2);
        named(&mut tightening, "hours").required = true;
        assert_eq!(
            migrate_record(&record, &stored, &tightening, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
        named(&mut tightening, "hours").default = Some(json!(0));
        let migrated = migrate_record(&record, &stored, &tightening, &approved()).unwrap();
        assert_eq!(migrated.values.get("hours"), Some(&json!(0)));
        let mut added = rev(2);
        let mut extra = field("extra", MenuFieldKind::Text, "shift.extra");
        extra.required = true;
        extra.default = Some(json!("x"));
        added.fields.push(extra);
        let migrated = migrate_record(&record_of(&stored), &stored, &added, &approved()).unwrap();
        assert_eq!(migrated.values.get("extra"), Some(&json!("x")));
        named(&mut added, "extra").default = None;
        assert_eq!(
            migrate_record(&record_of(&stored), &stored, &added, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
    }

    #[test]
    fn migrate_fills_default_for_missing_already_required_value() {
        let stored = base();
        let mut record = record_of(&stored);
        record.values.remove("note");
        let mut candidate = rev(2);
        assert_eq!(
            migrate_record(&record, &stored, &candidate, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
        named(&mut candidate, "note").validation = Some(MenuFieldRule {
            min_length: None,
            max_length: Some(3),
            min_value: None,
            max_value: None,
        });
        named(&mut candidate, "note").default = Some(json!("fallback"));
        assert_eq!(
            migrate_record(&record, &stored, &candidate, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VALUE_INVALID"
        );
        named(&mut candidate, "note").validation = None;
        let migrated = migrate_record(&record, &stored, &candidate, &approved()).unwrap();
        assert_eq!(migrated.values.get("note"), Some(&json!("fallback")));
        assert!(!record.values.contains_key("note"));
        check_record(&migrated, &candidate, &approved()).unwrap();
    }

    #[test]
    fn migrate_rejects_stored_value_violating_tightened_field_rule() {
        let stored = base();
        let record = record_of(&stored);
        let mut candidate = rev(2);
        named(&mut candidate, "note").validation = Some(MenuFieldRule {
            min_length: None,
            max_length: Some(3),
            min_value: None,
            max_value: None,
        });
        assert_eq!(
            migrate_record(&record, &stored, &candidate, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VALUE_INVALID"
        );
    }

    #[test]
    fn migrate_restores_preserved_field_only_when_value_still_fits() {
        let mut stored = base();
        stored
            .fields
            .push(field("secret", MenuFieldKind::Text, "shift.secret"));
        let mut record = record_of(&stored);
        record.values.insert("secret".to_owned(), json!("s3cr3t"));
        let removed = rev(2);
        let step = migrate_record(&record, &stored, &removed, &approved()).unwrap();
        assert_eq!(
            step.preserved.get("secret"),
            Some(&json!({"extension_field": "shift.secret", "value": "s3cr3t"}))
        );
        assert!(!step.values.contains_key("secret"));
        let mut restored_def = rev(3);
        restored_def
            .fields
            .push(field("secret", MenuFieldKind::Text, "shift.secret"));
        let restored = migrate_record(&step, &removed, &restored_def, &approved()).unwrap();
        assert_eq!(restored.values.get("secret"), Some(&json!("s3cr3t")));
        assert!(!restored.preserved.contains_key("secret"));
        let mut incompatible = rev(3);
        incompatible
            .fields
            .push(field("secret", MenuFieldKind::Number, "shift.secret"));
        assert_eq!(
            migrate_record(&step, &removed, &incompatible, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
    }

    #[test]
    fn migrate_never_resurrects_preserved_value_under_different_binding() {
        let stored = base();
        let record = record_of(&stored);
        let mut removed = rev(2);
        removed.fields.retain(|item| item.name != "note");
        let step = migrate_record(&record, &stored, &removed, &approved()).unwrap();
        assert_eq!(
            step.preserved.get("note"),
            Some(&json!({"extension_field": "shift.note", "value": "hello"}))
        );
        let mut rebound = removed.clone();
        rebound.version = 3;
        rebound
            .fields
            .push(field("note", MenuFieldKind::Text, "shift.extra"));
        let migrated = migrate_record(&step, &removed, &rebound, &approved()).unwrap();
        assert!(!migrated.values.contains_key("note"));
        assert!(!migrated.preserved.contains_key("note"));
        check_record(&migrated, &rebound, &approved()).unwrap();
        named(&mut rebound, "note").required = true;
        named(&mut rebound, "note").default = Some(json!("fresh"));
        let migrated = migrate_record(&step, &removed, &rebound, &approved()).unwrap();
        assert_eq!(migrated.values.get("note"), Some(&json!("fresh")));
        let mut mistyped = removed.clone();
        mistyped.version = 3;
        mistyped
            .fields
            .push(field("note", MenuFieldKind::Number, "shift.extra"));
        let migrated = migrate_record(&step, &removed, &mistyped, &approved()).unwrap();
        assert!(!migrated.values.contains_key("note"));
        let mut legacy = step.clone();
        legacy.preserved.insert("note".to_owned(), json!("hello"));
        let mut same = removed.clone();
        same.version = 3;
        same.fields
            .push(field("note", MenuFieldKind::Text, "shift.note"));
        let migrated = migrate_record(&legacy, &removed, &same, &approved()).unwrap();
        assert_eq!(migrated.values.get("note"), Some(&json!("hello")));
        assert!(!migrated.preserved.contains_key("note"));
    }

    #[test]
    fn migrate_required_narrowed_preserved_mismatch_is_not_silently_defaulted() {
        let stored = base();
        let record = record_of(&stored);
        let mut removed = rev(2);
        removed.fields.retain(|item| item.name != "note");
        let step = migrate_record(&record, &stored, &removed, &approved()).unwrap();
        assert_eq!(
            step.preserved.get("note"),
            Some(&json!({"extension_field": "shift.note", "value": "hello"}))
        );
        let mut rebound = removed.clone();
        rebound.version = 3;
        let mut note = field("note", MenuFieldKind::Date, "shift.extra");
        note.required = true;
        note.default = Some(json!("2024-01-01"));
        rebound.fields.push(note);
        assert_eq!(
            migrate_record(&step, &removed, &rebound, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
    }

    #[test]
    fn migrate_restores_legacy_plain_preserved_or_rejects_ill_fitting() {
        let stored = base();
        let record = record_of(&stored);
        let mut removed = rev(2);
        removed.fields.retain(|item| item.name != "reviewed");
        let step = migrate_record(&record, &stored, &removed, &approved()).unwrap();
        let mut plain = step.clone();
        plain.preserved.insert("reviewed".to_owned(), json!(true));
        let rolled = rollback_record(&plain, &removed, &stored, &approved()).unwrap();
        assert_eq!(rolled.version, 1);
        assert_eq!(rolled.values.get("reviewed"), Some(&json!(true)));
        assert!(!rolled.preserved.contains_key("reviewed"));
        check_record(&rolled, &stored, &approved()).unwrap();
        let mut poisoned = step;
        poisoned.preserved.insert("reviewed".to_owned(), json!("yes"));
        assert_eq!(
            rollback_record(&poisoned, &removed, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
    }

    #[test]
    fn migrate_restores_tagged_preserved_under_renamed_field() {
        let mut stored = base();
        stored
            .fields
            .push(field("secret", MenuFieldKind::Text, "shift.secret"));
        let mut record = record_of(&stored);
        record.values.insert("secret".to_owned(), json!("s3cr3t"));
        let removed = rev(2);
        let step = migrate_record(&record, &stored, &removed, &approved()).unwrap();
        assert_eq!(
            step.preserved.get("secret"),
            Some(&json!({"extension_field": "shift.secret", "value": "s3cr3t"}))
        );
        let mut readded = rev(3);
        readded
            .fields
            .push(field("hidden_secret", MenuFieldKind::Text, "shift.secret"));
        let migrated = migrate_record(&step, &removed, &readded, &approved()).unwrap();
        assert_eq!(migrated.values.get("hidden_secret"), Some(&json!("s3cr3t")));
        assert!(!migrated.preserved.contains_key("secret"));
        assert!(!migrated.preserved.contains_key("hidden_secret"));
        check_record(&migrated, &readded, &approved()).unwrap();
        let mut required = rev(3);
        let mut hidden = field("hidden_secret", MenuFieldKind::Text, "shift.secret");
        hidden.required = true;
        required.fields.push(hidden);
        let migrated = migrate_record(&step, &removed, &required, &approved()).unwrap();
        assert_eq!(migrated.values.get("hidden_secret"), Some(&json!("s3cr3t")));
        let mut ill_fitting = rev(3);
        ill_fitting
            .fields
            .push(field("hidden_secret", MenuFieldKind::Number, "shift.secret"));
        assert_eq!(
            migrate_record(&step, &removed, &ill_fitting, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
        let mut plain_old_name = step.clone();
        plain_old_name
            .preserved
            .insert("secret".to_owned(), json!("s3cr3t"));
        let migrated = migrate_record(&plain_old_name, &removed, &readded, &approved()).unwrap();
        assert!(!migrated.values.contains_key("hidden_secret"));
        assert_eq!(migrated.preserved.get("secret"), Some(&json!("s3cr3t")));
        assert_eq!(
            migrate_record(&plain_old_name, &removed, &required, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
    }

    #[test]
    fn check_record_rejects_malformed_tagged_preserved_values() {
        let stored = base();
        let mut inner_null = record_of(&stored);
        inner_null.preserved.insert(
            "legacy".to_owned(),
            json!({"extension_field": "shift.secret", "value": null}),
        );
        assert_eq!(
            check_record(&inner_null, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let mut plain_null = record_of(&stored);
        plain_null.preserved.insert("legacy".to_owned(), Value::Null);
        assert_eq!(
            check_record(&plain_null, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let mut unbounded = record_of(&stored);
        unbounded.preserved.insert(
            "legacy".to_owned(),
            json!({"extension_field": "x".repeat(181), "value": 1}),
        );
        assert_eq!(
            check_record(&unbounded, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let mut control = record_of(&stored);
        control.preserved.insert(
            "legacy".to_owned(),
            json!({"extension_field": "shift.\nsecret", "value": 1}),
        );
        assert_eq!(
            check_record(&control, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let mut malformed = record_of(&stored);
        malformed.preserved.insert(
            "legacy".to_owned(),
            json!({"extension_field": 42, "value": true}),
        );
        assert_eq!(
            check_record(&malformed, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        assert_eq!(
            migrate_record(&inner_null, &stored, &rev(2), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let mut tagged = record_of(&stored);
        tagged.preserved.insert(
            "legacy".to_owned(),
            json!({"extension_field": "shift.secret", "value": "held"}),
        );
        check_record(&tagged, &stored, &approved()).unwrap();
    }

    #[test]
    fn rename_preserves_stable_identity_and_rejects_conflicts() {
        let stored = base();
        let record = record_of(&stored);
        let mut renamed = rev(2);
        for item in &mut renamed.fields {
            if item.name == "hours" {
                item.name = "worked_hours".to_owned();
            }
            if item.name == "note" {
                item.name = "shift_note".to_owned();
            }
        }
        let check = check_forward(&stored, &renamed, &approved()).unwrap();
        assert!(check.compatible());
        assert!(check.orphans.is_empty());
        assert!(check.additions.is_empty());
        let migrated = migrate_record(&record, &stored, &renamed, &approved()).unwrap();
        assert_eq!(migrated.values.get("worked_hours"), Some(&json!(8)));
        assert_eq!(migrated.values.get("shift_note"), Some(&json!("hello")));
        assert!(!migrated.values.contains_key("hours"));
        assert!(!migrated.preserved.contains_key("hours"));
        assert!(!migrated.preserved.contains_key("note"));
        check_record(&migrated, &renamed, &approved()).unwrap();
        let mut conflict = rev(2);
        for item in &mut conflict.fields {
            if item.name == "hours" {
                item.name = "worked_hours".to_owned();
                item.kind = MenuFieldKind::Money;
            }
        }
        let check = check_forward(&stored, &conflict, &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::UnsafeConversion));
        assert_eq!(
            migrate_record(&record, &stored, &conflict, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
        let mut swapped = rev(2);
        swapped.fields[0].extension_field = "shift.hours".to_owned();
        swapped.fields[1].extension_field = "shift.note".to_owned();
        let check = check_forward(&stored, &swapped, &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::BindingChanged));
        assert_eq!(
            migrate_record(&record, &stored, &swapped, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_BINDING_CHANGED"
        );
        let mut duplicate = rev(2);
        duplicate.fields[1].extension_field = "shift.note".to_owned();
        assert_eq!(
            check_forward(&stored, &duplicate, &approved())
                .unwrap_err()
                .code,
            "MENU_DEFINITION_INVALID"
        );
    }

    #[test]
    fn rename_required_reusing_old_name_blocks_forward_and_migration() {
        let stored = base();
        let record = record_of(&stored);
        let mut candidate = rev(2);
        named(&mut candidate, "note").name = "shift_note".to_owned();
        let mut reuse = field("note", MenuFieldKind::Text, "shift.extra");
        reuse.required = true;
        candidate.fields.push(reuse);
        let check = check_forward(&stored, &candidate, &approved()).unwrap();
        assert!(!check.compatible());
        assert!(check.blocks.contains(&CollectionBlock::BindingChanged));
        assert!(
            check
                .blocks
                .contains(&CollectionBlock::RequiredWithoutDefault)
        );
        assert_eq!(
            migrate_record(&record, &stored, &candidate, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_BINDING_CHANGED"
        );
        let rollback = check_rollback(&candidate, &stored, &approved()).unwrap();
        assert!(!rollback.compatible());
        assert!(rollback.blocks.contains(&CollectionBlock::BindingChanged));
        assert!(
            rollback
                .blocks
                .contains(&CollectionBlock::RequiredWithoutDefault)
        );
        named(&mut candidate, "note").required = false;
        let check = check_forward(&stored, &candidate, &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::BindingChanged));
    }

    #[test]
    fn migrate_rename_drops_shadowed_preserved_entry() {
        let stored = rev(2);
        let mut record = record_of(&stored);
        record.preserved.insert("worked_hours".to_owned(), json!(99));
        check_record(&record, &stored, &approved()).unwrap();
        let mut renamed = rev(3);
        named(&mut renamed, "hours").name = "worked_hours".to_owned();
        let check = check_forward(&stored, &renamed, &approved()).unwrap();
        assert!(check.compatible());
        let migrated = migrate_record(&record, &stored, &renamed, &approved()).unwrap();
        assert_eq!(migrated.values.get("worked_hours"), Some(&json!(8)));
        assert!(!migrated.preserved.contains_key("worked_hours"));
        check_record(&migrated, &renamed, &approved()).unwrap();
    }

    #[test]
    fn migrate_rejects_record_exceeding_preserved_cap_after_removal() {
        let stored = base();
        let mut record = record_of(&stored);
        for index in 0..100 {
            record
                .preserved
                .insert(format!("legacy_{index}"), json!(index));
        }
        check_record(&record, &stored, &approved()).unwrap();
        let mut candidate = rev(2);
        candidate.fields.retain(|item| item.name != "reviewed");
        assert_eq!(
            migrate_record(&record, &stored, &candidate, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
    }

    #[test]
    fn migrate_and_check_record_isolate_scope_collection_and_version() {
        let stored = base();
        let candidate = rev(2);
        let mut wrong_company = record_of(&stored);
        wrong_company.company_id = "other".to_owned();
        assert_eq!(
            check_record(&wrong_company, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        assert_eq!(
            migrate_record(&wrong_company, &stored, &candidate, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        let mut wrong_version = record_of(&stored);
        wrong_version.version = 99;
        assert_eq!(
            migrate_record(&wrong_version, &stored, &candidate, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_MISMATCH"
        );
        let mut wrong_collection = record_of(&stored);
        wrong_collection.collection = "ext_other".to_owned();
        assert_eq!(
            check_record(&wrong_collection, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        let mut wrong_menu = record_of(&stored);
        wrong_menu.menu_id = "menu-other".to_owned();
        assert_eq!(
            check_record(&wrong_menu, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn check_record_rejects_unknown_mistyped_null_and_colliding_values() {
        let stored = base();
        let mut unknown = record_of(&stored);
        unknown.values.insert("memo".to_owned(), json!("x"));
        assert_eq!(
            check_record(&unknown, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNKNOWN_FIELD"
        );
        let mut mistyped = record_of(&stored);
        mistyped.values.insert("hours".to_owned(), json!("eight"));
        assert_eq!(
            check_record(&mistyped, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_TYPE_MISMATCH"
        );
        let mut null_value = record_of(&stored);
        null_value.values.insert("hours".to_owned(), Value::Null);
        assert_eq!(
            check_record(&null_value, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VALUE_INVALID"
        );
        let mut colliding = record_of(&stored);
        colliding.preserved.insert("note".to_owned(), json!("old"));
        assert_eq!(
            check_record(&colliding, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_PRESERVED_COLLISION"
        );
        check_record(&record_of(&stored), &stored, &approved()).unwrap();
    }

    #[test]
    fn existing_row_missing_required_addition_rejects_without_migration() {
        let stored = base();
        let mut candidate = rev(2);
        let mut extra = field("extra", MenuFieldKind::Text, "shift.extra");
        extra.required = true;
        candidate.fields.push(extra);
        let row = record_of(&candidate);
        assert_eq!(
            check_record(&row, &candidate, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
        assert_eq!(
            apply_edit(
                &row,
                &candidate,
                &approved(),
                &roles(&["staff"]),
                &["note".to_owned()].into_iter().collect(),
                false,
                &BTreeMap::from([("note".to_owned(), json!("edited"))]),
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
        let mut filled = row.clone();
        filled.values.insert("extra".to_owned(), json!("x"));
        check_record(&filled, &candidate, &approved()).unwrap();
        let mut optional_missing = record_of(&stored);
        optional_missing.values.remove("reviewed");
        check_record(&optional_missing, &stored, &approved()).unwrap();
    }

    fn edit_definition() -> MenuDefinition {
        let mut note = field("note", MenuFieldKind::Text, "shift.note");
        note.required = true;
        let mut secret = field("secret", MenuFieldKind::Text, "shift.secret");
        secret.audience = vec!["managers".to_owned()];
        secret.read_audience = vec!["managers".to_owned()];
        secret.export_audience = vec!["managers".to_owned()];
        let mut definition = base();
        definition.fields = vec![
            note,
            secret,
            field("amount", MenuFieldKind::Money, "shift.amount"),
            field("hours", MenuFieldKind::Number, "shift.hours"),
        ];
        definition
    }

    fn edit_record(definition: &MenuDefinition) -> CollectionRecord {
        let mut record = record_of(definition);
        record.values.remove("reviewed");
        record
            .values
            .insert("secret".to_owned(), json!("hidden-value"));
        record.preserved.insert("legacy".to_owned(), json!(7));
        record
    }

    fn all_fields() -> BTreeSet<String> {
        ["note", "secret", "amount", "hours"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn apply_edit_preserves_hidden_money_and_preserved_values_verbatim() {
        let definition = edit_definition();
        let record = edit_record(&definition);
        let before = record.clone();
        let edited = apply_edit(
            &record,
            &definition,
            &approved(),
            &roles(&["staff"]),
            &all_fields(),
            false,
            &BTreeMap::from([("note".to_owned(), json!("edited"))]),
        )
        .unwrap();
        assert_eq!(record, before);
        assert_eq!(edited.values.get("note"), Some(&json!("edited")));
        assert_eq!(edited.values.get("secret"), Some(&json!("hidden-value")));
        assert_eq!(edited.values.get("amount"), Some(&json!(1250)));
        assert_eq!(edited.values.get("hours"), Some(&json!(8)));
        assert_eq!(edited.preserved, before.preserved);
        assert_eq!(edited.version, before.version);
        assert_eq!(edited.company_id, before.company_id);
        assert_eq!(edited.menu_id, before.menu_id);
        assert_eq!(edited.collection, before.collection);
    }

    #[test]
    fn apply_edit_rejects_unpermitted_unknown_and_invalid_values() {
        let definition = edit_definition();
        let record = edit_record(&definition);
        let staff = roles(&["staff"]);
        let managers = roles(&["managers"]);
        let all = all_fields();
        let secret_edit = apply_edit(
            &record,
            &definition,
            &approved(),
            &staff,
            &all,
            false,
            &BTreeMap::from([("secret".to_owned(), json!("x"))]),
        )
        .unwrap_err();
        assert_eq!(secret_edit.code, "WORKSPACE_COLLECTION_FIELD_NOT_PERMITTED");
        assert_eq!(secret_edit.kind, FailureKind::Forbidden);
        let money_edit = apply_edit(
            &record,
            &definition,
            &approved(),
            &managers,
            &all,
            false,
            &BTreeMap::from([("amount".to_owned(), json!(5))]),
        )
        .unwrap_err();
        assert_eq!(money_edit.code, "WORKSPACE_COLLECTION_FIELD_NOT_PERMITTED");
        let money_ok = apply_edit(
            &record,
            &definition,
            &approved(),
            &managers,
            &all,
            true,
            &BTreeMap::from([("amount".to_owned(), json!(5))]),
        )
        .unwrap();
        assert_eq!(money_ok.values.get("amount"), Some(&json!(5)));
        assert_eq!(money_ok.values.get("secret"), Some(&json!("hidden-value")));
        let unauthorized: BTreeSet<String> = ["hours".to_owned()].into_iter().collect();
        let note_edit = apply_edit(
            &record,
            &definition,
            &approved(),
            &staff,
            &unauthorized,
            false,
            &BTreeMap::from([("note".to_owned(), json!("x"))]),
        )
        .unwrap_err();
        assert_eq!(note_edit.code, "WORKSPACE_COLLECTION_FIELD_NOT_PERMITTED");
        let unknown = apply_edit(
            &record,
            &definition,
            &approved(),
            &staff,
            &all,
            false,
            &BTreeMap::from([("memo".to_owned(), json!("x"))]),
        )
        .unwrap_err();
        assert_eq!(unknown.code, "WORKSPACE_COLLECTION_UNKNOWN_FIELD");
        let mistyped = apply_edit(
            &record,
            &definition,
            &approved(),
            &staff,
            &all,
            false,
            &BTreeMap::from([("note".to_owned(), json!(42))]),
        )
        .unwrap_err();
        assert_eq!(mistyped.code, "WORKSPACE_COLLECTION_TYPE_MISMATCH");
        let cleared_required = apply_edit(
            &record,
            &definition,
            &approved(),
            &staff,
            &all,
            false,
            &BTreeMap::from([("note".to_owned(), Value::Null)]),
        )
        .unwrap_err();
        assert_eq!(
            cleared_required.code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
        let cleared = apply_edit(
            &record,
            &definition,
            &approved(),
            &staff,
            &all,
            false,
            &BTreeMap::from([("hours".to_owned(), Value::Null)]),
        )
        .unwrap();
        assert!(!cleared.values.contains_key("hours"));
        assert_eq!(cleared.values.get("secret"), Some(&json!("hidden-value")));
        let mut stale = record.clone();
        stale.version = 99;
        let stale_edit = apply_edit(
            &stale,
            &definition,
            &approved(),
            &staff,
            &all,
            false,
            &BTreeMap::from([("note".to_owned(), json!("x"))]),
        )
        .unwrap_err();
        assert_eq!(stale_edit.code, "WORKSPACE_COLLECTION_VERSION_MISMATCH");
    }

    #[test]
    fn apply_edit_rejects_value_violating_field_rule() {
        let mut definition = edit_definition();
        named(&mut definition, "note").validation = Some(MenuFieldRule {
            min_length: None,
            max_length: Some(3),
            min_value: None,
            max_value: None,
        });
        let mut record = edit_record(&definition);
        record.values.insert("note".to_owned(), json!("hi"));
        let too_long = apply_edit(
            &record,
            &definition,
            &approved(),
            &roles(&["staff"]),
            &all_fields(),
            false,
            &BTreeMap::from([("note".to_owned(), json!("toolong"))]),
        )
        .unwrap_err();
        assert_eq!(too_long.code, "WORKSPACE_COLLECTION_VALUE_INVALID");
    }

    #[test]
    fn rollback_record_preserves_values_written_under_newer_revision() {
        let mut current = rev(2);
        current
            .fields
            .push(field("extra", MenuFieldKind::Text, "shift.extra"));
        let mut record = record_of(&current);
        record
            .values
            .insert("extra".to_owned(), json!("newer-value"));
        let before = record.clone();
        let rolled = rollback_record(&record, &current, &base(), &approved()).unwrap();
        assert_eq!(record, before);
        assert_eq!(rolled.version, 1);
        assert_eq!(rolled.values.get("note"), Some(&json!("hello")));
        assert_eq!(rolled.values.get("hours"), Some(&json!(8)));
        assert_eq!(
            rolled.preserved.get("extra"),
            Some(&json!({"extension_field": "shift.extra", "value": "newer-value"}))
        );
        assert!(!rolled.values.contains_key("extra"));
        check_record(&rolled, &base(), &approved()).unwrap();
    }

    #[test]
    fn from_validated_builds_a_checked_record_for_its_definition() {
        let definition = base();
        let submission = MenuSubmission::parse(&json!({
            "note": "hi",
            "hours": 8,
            "amount": 10
        }))
        .unwrap();
        let approved_set: BTreeSet<String> = [
            "shift.note",
            "shift.hours",
            "shift.amount",
            "shift.reviewed",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let validated = definition
            .validate_submission(&approved_set, &roles(&["managers"]), &submission)
            .unwrap();
        let record =
            CollectionRecord::from_validated(&validated, &definition, &approved()).unwrap();
        assert_eq!(record.version, 1);
        assert_eq!(record.values.get("amount"), Some(&json!(10)));
        assert_eq!(record.values.get("note"), Some(&json!("hi")));
        check_record(&record, &definition, &approved()).unwrap();
        assert_eq!(
            CollectionRecord::from_validated(&validated, &rev(2), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_VERSION_MISMATCH"
        );
    }

    #[test]
    fn migrate_rescues_retained_value_when_required_tightens_on_renamed_field() {
        let mut stored = base();
        stored
            .fields
            .push(field("secret", MenuFieldKind::Text, "shift.secret"));
        let mut record = record_of(&stored);
        record.preserved.insert(
            "legacy_secret".to_owned(),
            json!({"extension_field": "shift.secret", "value": "held"}),
        );
        check_record(&record, &stored, &approved()).unwrap();
        let mut candidate = rev(2);
        let mut hidden = field("hidden_secret", MenuFieldKind::Text, "shift.secret");
        hidden.required = true;
        candidate.fields.push(hidden);
        let migrated = migrate_record(&record, &stored, &candidate, &approved()).unwrap();
        assert_eq!(migrated.values.get("hidden_secret"), Some(&json!("held")));
        assert!(!migrated.preserved.contains_key("legacy_secret"));
        check_record(&migrated, &candidate, &approved()).unwrap();
    }

    #[test]
    fn migrate_rescues_same_name_retained_value_on_renamed_field() {
        let mut stored = base();
        stored
            .fields
            .push(field("secret", MenuFieldKind::Text, "shift.secret"));
        let mut record = record_of(&stored);
        record.preserved.insert(
            "hidden_secret".to_owned(),
            json!({"extension_field": "shift.secret", "value": "held"}),
        );
        let mut candidate = rev(2);
        let mut hidden = field("hidden_secret", MenuFieldKind::Text, "shift.secret");
        hidden.required = true;
        candidate.fields.push(hidden);
        let migrated = migrate_record(&record, &stored, &candidate, &approved()).unwrap();
        assert_eq!(migrated.values.get("hidden_secret"), Some(&json!("held")));
        assert!(!migrated.preserved.contains_key("hidden_secret"));
    }

    #[test]
    fn migrate_restores_plain_same_name_shadow_on_renamed_field() {
        let mut stored = base();
        stored
            .fields
            .push(field("secret", MenuFieldKind::Text, "shift.secret"));
        let mut record = record_of(&stored);
        record
            .preserved
            .insert("hidden_secret".to_owned(), json!("held"));
        check_record(&record, &stored, &approved()).unwrap();
        let mut candidate = rev(2);
        let mut hidden = field("hidden_secret", MenuFieldKind::Text, "shift.secret");
        hidden.required = true;
        candidate.fields.push(hidden);
        let migrated = migrate_record(&record, &stored, &candidate, &approved()).unwrap();
        assert_eq!(migrated.values.get("hidden_secret"), Some(&json!("held")));
        assert!(!migrated.preserved.contains_key("hidden_secret"));
        check_record(&migrated, &candidate, &approved()).unwrap();
    }

    #[test]
    fn migrate_rejects_plain_same_name_shadow_violating_tightened_rule() {
        let mut stored = base();
        stored
            .fields
            .push(field("secret", MenuFieldKind::Text, "shift.secret"));
        let mut record = record_of(&stored);
        record
            .preserved
            .insert("hidden_secret".to_owned(), json!("held-too-long"));
        let mut candidate = rev(2);
        let mut hidden = field("hidden_secret", MenuFieldKind::Text, "shift.secret");
        hidden.required = true;
        hidden.validation = Some(MenuFieldRule {
            min_length: None,
            max_length: Some(3),
            min_value: None,
            max_value: None,
        });
        candidate.fields.push(hidden);
        assert_eq!(
            migrate_record(&record, &stored, &candidate, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
    }

    #[test]
    fn migrate_rejects_mismatched_shadow_violating_tightened_rule() {
        let mut stored = base();
        stored
            .fields
            .push(field("secret", MenuFieldKind::Text, "shift.secret"));
        let mut record = record_of(&stored);
        record.preserved.insert(
            "hidden_secret".to_owned(),
            json!({"extension_field": "shift.memo", "value": "held-too-long"}),
        );
        let mut candidate = rev(2);
        let mut hidden = field("hidden_secret", MenuFieldKind::Text, "shift.secret");
        hidden.required = true;
        hidden.default = Some(json!("x"));
        hidden.validation = Some(MenuFieldRule {
            min_length: None,
            max_length: Some(3),
            min_value: None,
            max_value: None,
        });
        candidate.fields.push(hidden);
        assert_eq!(
            migrate_record(&record, &stored, &candidate, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
    }

    #[test]
    fn migrate_defaults_when_mismatched_shadow_fits_tightened_rule() {
        let mut stored = base();
        stored
            .fields
            .push(field("secret", MenuFieldKind::Text, "shift.secret"));
        let mut record = record_of(&stored);
        record.preserved.insert(
            "hidden_secret".to_owned(),
            json!({"extension_field": "shift.memo", "value": "hi"}),
        );
        let mut candidate = rev(2);
        let mut hidden = field("hidden_secret", MenuFieldKind::Text, "shift.secret");
        hidden.required = true;
        hidden.default = Some(json!("x"));
        hidden.validation = Some(MenuFieldRule {
            min_length: None,
            max_length: Some(3),
            min_value: None,
            max_value: None,
        });
        candidate.fields.push(hidden);
        let migrated = migrate_record(&record, &stored, &candidate, &approved()).unwrap();
        assert_eq!(migrated.values.get("hidden_secret"), Some(&json!("x")));
    }

    #[test]
    fn migrate_rejects_retained_value_violating_tightened_rule() {
        let mut stored = base();
        stored
            .fields
            .push(field("secret", MenuFieldKind::Text, "shift.secret"));
        let mut record = record_of(&stored);
        record.preserved.insert(
            "legacy_secret".to_owned(),
            json!({"extension_field": "shift.secret", "value": "held-too-long"}),
        );
        let mut candidate = rev(2);
        let mut secret = field("secret", MenuFieldKind::Text, "shift.secret");
        secret.required = true;
        secret.validation = Some(MenuFieldRule {
            min_length: None,
            max_length: Some(3),
            min_value: None,
            max_value: None,
        });
        candidate.fields.push(secret);
        assert_eq!(
            migrate_record(&record, &stored, &candidate, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_UNSAFE_CONVERSION"
        );
    }

    #[test]
    fn check_record_rejects_duplicate_preserved_extension_tags() {
        let stored = base();
        let mut record = record_of(&stored);
        record.preserved.insert(
            "legacy_a".to_owned(),
            json!({"extension_field": "shift.secret", "value": "one"}),
        );
        record.preserved.insert(
            "legacy_b".to_owned(),
            json!({"extension_field": "shift.secret", "value": "two"}),
        );
        assert_eq!(
            check_record(&record, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
    }

    #[test]
    fn check_record_rejects_reserved_identity_names() {
        let stored = base();
        let mut reserved_preserved = record_of(&stored);
        reserved_preserved.preserved.insert("version".to_owned(), json!(1));
        assert_eq!(
            check_record(&reserved_preserved, &stored, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        let mut reserved_field = rev(2);
        reserved_field
            .fields
            .push(field("id", MenuFieldKind::Text, "shift.memo"));
        assert_eq!(
            check_forward(&stored, &reserved_field, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
        assert_eq!(
            migrate_record(&record_of(&stored), &stored, &reserved_field, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_INVALID"
        );
    }

    #[test]
    fn forward_rebound_with_kind_change_reports_unsafe_conversion() {
        let stored = base();
        let record = record_of(&stored);
        let mut candidate = rev(2);
        candidate.fields.retain(|item| item.name != "note");
        named(&mut candidate, "hours").extension_field = "shift.note".to_owned();
        let check = check_forward(&stored, &candidate, &approved()).unwrap();
        assert!(check.blocks.contains(&CollectionBlock::BindingChanged));
        assert!(check.blocks.contains(&CollectionBlock::UnsafeConversion));
        assert_eq!(
            migrate_record(&record, &stored, &candidate, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_COLLECTION_BINDING_CHANGED"
        );
    }
}
