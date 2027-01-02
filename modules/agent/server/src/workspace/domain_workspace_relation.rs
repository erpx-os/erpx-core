use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MenuDefinition, MenuDefinitionState, MenuField, MenuFieldKind,
    core_reference, identifier,
};
use super::domain_workspace_collection::{CollectionRecord, check_record};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const MAX_ID_LEN: usize = 180;
const MAX_ROLES: usize = 64;
const MAX_ROLE_LEN: usize = 64;
const MAX_RECORDS: usize = 1000;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_RELATION_INVALID", message)
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_RELATION_SCOPE_MISMATCH",
        "A collection relation binds records within one Company owner scope only.",
    )
}

fn not_published() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_RELATION_MENU_NOT_PUBLISHED",
        "Use a collection relation only against published supplementary menu versions.",
    )
}

fn version_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_RELATION_VERSION_MISMATCH",
        "A self-referencing collection relation must bind one published schema revision of its collection.",
    )
}

fn unknown_field() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_RELATION_UNKNOWN_FIELD",
        "A collection relation names a field that is not in the source or target supplementary menu.",
    )
}

fn type_mismatch() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_RELATION_TYPE_MISMATCH",
        "A collection relation reference field and target key field must share the text or number type.",
    )
}

fn dangling_reference() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_RELATION_DANGLING_REFERENCE",
        "A collection relation reference names a record that does not exist in the owner scope.",
    )
}

fn ambiguous_reference() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE",
        "A collection relation target key matches more than one record in the owner scope.",
    )
}

fn cycle_reference() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_RELATION_CYCLE",
        "A collection relation reference chain revisits a record in the owner scope.",
    )
}

fn cardinality_violated() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_RELATION_CARDINALITY",
        "A one-to-one collection relation target is referenced by more than one source record.",
    )
}

fn target_key_missing() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_RELATION_TARGET_KEY_MISSING",
        "A collection relation target record has no value for the target key field.",
    )
}

fn required_missing() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_RELATION_REQUIRED_MISSING",
        "Clearing a collection relation reference would remove a required field value.",
    )
}

fn field_not_permitted() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_RELATION_FIELD_NOT_PERMITTED",
        "The actor may not access a collection relation field.",
    )
}

fn delete_restricted() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_RELATION_DELETE_RESTRICTED",
        "A record referenced through a collection relation may not be deleted while references remain.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn roles_valid(roles: &BTreeSet<String>) -> bool {
    roles.len() <= MAX_ROLES
        && roles.iter().all(|role| {
            !role.trim().is_empty()
                && role.chars().count() <= MAX_ROLE_LEN
                && !role.chars().any(char::is_control)
        })
}

fn field_of<'a>(definition: &'a MenuDefinition, name: &str) -> Option<&'a MenuField> {
    definition.fields.iter().find(|field| field.name == name)
}

fn key_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(format!("t:{text}")),
        Value::Number(number) => {
            if number.is_f64() {
                let value = number.as_f64()?;
                if !value.is_finite() {
                    return None;
                }
                if value == 0.0 {
                    return Some("n:0".to_owned());
                }
                if value.fract() == 0.0
                    && value >= i64::MIN as f64
                    && value < 9_223_372_036_854_775_808.0
                {
                    return Some(format!("n:{}", value as i64));
                }
                if value.fract() == 0.0 {
                    return Some(format!("n:{value:.0}"));
                }
                return Some(format!("n:{value}"));
            }
            if let Some(value) = number.as_i64() {
                return Some(format!("n:{value}"));
            }
            number.as_u64().map(|value| format!("n:{value}"))
        }
        _ => None,
    }
}

fn insert_edge(
    edges: &mut BTreeMap<String, String>,
    key: String,
    next: String,
) -> Result<(), BusinessError> {
    if edges.contains_key(&key) {
        return Err(ambiguous_reference());
    }
    edges.insert(key, next);
    Ok(())
}

fn mark_seen(
    seen_keys: &mut BTreeSet<String>,
    seen_records: &mut Vec<CollectionRecord>,
    record: &CollectionRecord,
    relation: &CollectionRelation,
) -> bool {
    if self_relation(relation) {
        if let Some(key) = record
            .values
            .get(&relation.target_key_field)
            .and_then(key_text)
        {
            return seen_keys.insert(key);
        }
    }
    if seen_records.contains(record) {
        return false;
    }
    seen_records.push(record.clone());
    true
}

fn same_target(
    relation: &CollectionRelation,
    target: &CollectionRecord,
    target_key: &str,
    record: &CollectionRecord,
) -> bool {
    record == target
        || (self_relation(relation)
            && record
                .values
                .get(&relation.target_key_field)
                .and_then(key_text)
                .as_deref()
                == Some(target_key))
}

fn records_bounded(records: &[CollectionRecord]) -> Result<(), BusinessError> {
    if records.len() > MAX_RECORDS {
        return Err(invalid(
            "Provide at most 1000 collection records to a relation guard.",
        ));
    }
    Ok(())
}

fn check_records(
    records: &[CollectionRecord],
    definition: &MenuDefinition,
    approved: &ApprovedFields,
) -> Result<(), BusinessError> {
    records_bounded(records)?;
    for record in records {
        check_record(record, definition, approved)?;
    }
    Ok(())
}

fn self_relation(relation: &CollectionRelation) -> bool {
    relation.source_menu_id == relation.target_menu_id
        && relation.source_collection == relation.target_collection
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RelationCardinality {
    ManyToOne,
    OneToOne,
}

impl RelationCardinality {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ManyToOne => "many-to-one",
            Self::OneToOne => "one-to-one",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RelationOnDelete {
    Restrict,
    Clear,
    Cascade,
}

impl RelationOnDelete {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Restrict => "restrict",
            Self::Clear => "clear",
            Self::Cascade => "cascade",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CollectionRelation {
    pub id: String,
    pub company_id: String,
    pub source_menu_id: String,
    pub source_collection: String,
    pub source_field: String,
    pub target_menu_id: String,
    pub target_collection: String,
    pub target_key_field: String,
    pub cardinality: RelationCardinality,
    pub on_delete: RelationOnDelete,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedRelation {
    pub relation_id: String,
    pub source_field: String,
    pub target_menu_id: String,
    pub target_collection: String,
    pub target_key: Option<Value>,
    pub target: Option<CollectionRecord>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RelationDeletionPlan {
    pub cleared: Vec<CollectionRecord>,
    pub cascade: Vec<CollectionRecord>,
}

impl CollectionRelation {
    pub fn validate(
        &self,
        source: &MenuDefinition,
        target: &MenuDefinition,
        approved: &ApprovedFields,
    ) -> Result<(), BusinessError> {
        source.validate_approved(approved)?;
        target.validate_approved(approved)?;
        if !bounded(&self.id, MAX_ID_LEN)
            || !bounded(&self.company_id, MAX_ID_LEN)
            || !bounded(&self.source_menu_id, MAX_ID_LEN)
            || !bounded(&self.source_collection, MAX_ID_LEN)
            || !bounded(&self.target_menu_id, MAX_ID_LEN)
            || !bounded(&self.target_collection, MAX_ID_LEN)
        {
            return Err(invalid(
                "Provide a bounded collection relation in one owner scope.",
            ));
        }
        if self.company_id != source.company_id
            || self.company_id != target.company_id
            || self.source_menu_id != source.id
            || self.source_collection != source.storage.collection
            || self.target_menu_id != target.id
            || self.target_collection != target.storage.collection
        {
            return Err(scope_mismatch());
        }
        if source.state != MenuDefinitionState::Published
            || target.state != MenuDefinitionState::Published
        {
            return Err(not_published());
        }
        if self_relation(self) && source.version != target.version {
            return Err(version_mismatch());
        }
        if !identifier(&self.source_field) || !identifier(&self.target_key_field) {
            return Err(invalid(
                "Provide snake_case collection relation field names.",
            ));
        }
        if core_reference(&self.id)
            || core_reference(&self.source_field)
            || core_reference(&self.target_key_field)
        {
            return Err(invalid("A collection relation may never reference Core."));
        }
        let Some(source_field) = field_of(source, &self.source_field) else {
            return Err(unknown_field());
        };
        let Some(target_field) = field_of(target, &self.target_key_field) else {
            return Err(unknown_field());
        };
        if source_field.kind != target_field.kind
            || !matches!(
                source_field.kind,
                MenuFieldKind::Text | MenuFieldKind::Number
            )
        {
            return Err(type_mismatch());
        }
        Ok(())
    }
}

fn match_target<'a>(
    relation: &CollectionRelation,
    targets: &'a [CollectionRecord],
    key: &Value,
) -> Result<&'a CollectionRecord, BusinessError> {
    let Some(wanted) = key_text(key) else {
        return Err(type_mismatch());
    };
    let mut matched: Option<&CollectionRecord> = None;
    for target in targets {
        if target
            .values
            .get(&relation.target_key_field)
            .and_then(key_text)
            .as_deref()
            == Some(wanted.as_str())
        {
            if matched.is_some() {
                return Err(ambiguous_reference());
            }
            matched = Some(target);
        }
    }
    matched.ok_or_else(dangling_reference)
}

pub fn resolve_relation(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    approved: &ApprovedFields,
    actor_roles: &BTreeSet<String>,
    source_record: &CollectionRecord,
    targets: &[CollectionRecord],
) -> Result<ResolvedRelation, BusinessError> {
    relation.validate(source, target, approved)?;
    if !roles_valid(actor_roles) {
        return Err(invalid("Provide bounded collection relation actor roles."));
    }
    let source_field = field_of(source, &relation.source_field).ok_or_else(unknown_field)?;
    let target_field = field_of(target, &relation.target_key_field).ok_or_else(unknown_field)?;
    if !source_field.read_permitted(actor_roles) || !target_field.read_permitted(actor_roles) {
        return Err(field_not_permitted());
    }
    check_record(source_record, source, approved)?;
    check_records(targets, target, approved)?;
    let empty = ResolvedRelation {
        relation_id: relation.id.clone(),
        source_field: relation.source_field.clone(),
        target_menu_id: relation.target_menu_id.clone(),
        target_collection: relation.target_collection.clone(),
        target_key: None,
        target: None,
    };
    let Some(key) = source_record.values.get(&relation.source_field) else {
        return Ok(empty);
    };
    if key_text(key).is_none() {
        return Err(type_mismatch());
    }
    let matched = match_target(relation, targets, key)?;
    if self_relation(relation) {
        let rendered_key = key_text(key).ok_or_else(type_mismatch)?;
        let own_key = source_record
            .values
            .get(&relation.target_key_field)
            .and_then(key_text);
        let mut edges: BTreeMap<String, String> = BTreeMap::new();
        for record in targets {
            if let (Some(record_key), Some(next)) = (
                record
                    .values
                    .get(&relation.target_key_field)
                    .and_then(key_text),
                record.values.get(&relation.source_field).and_then(key_text),
            ) {
                insert_edge(&mut edges, record_key, next)?;
            }
        }
        if let Some(own_key) = &own_key {
            edges.insert(own_key.clone(), rendered_key.clone());
        }
        let mut visited: BTreeSet<String> = BTreeSet::new();
        if let Some(own_key) = &own_key {
            visited.insert(own_key.clone());
        }
        let mut current = rendered_key;
        loop {
            if !visited.insert(current.clone()) {
                return Err(cycle_reference());
            }
            match edges.get(&current) {
                Some(next) => current = next.clone(),
                None => break,
            }
        }
    }
    let mut matched = matched.clone();
    matched.values.retain(|name, _| {
        field_of(target, name).is_some_and(|field| field.read_permitted(actor_roles))
    });
    matched.preserved.clear();
    Ok(ResolvedRelation {
        target_key: Some(key.clone()),
        target: Some(matched),
        ..empty
    })
}

pub fn check_relation_write(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    approved: &ApprovedFields,
    actor_roles: &BTreeSet<String>,
    authorized_fields: &BTreeSet<String>,
    source_record: &CollectionRecord,
    targets: &[CollectionRecord],
) -> Result<(), BusinessError> {
    check_relation_write_inner(
        relation,
        source,
        target,
        approved,
        actor_roles,
        authorized_fields,
        None,
        source_record,
        targets,
    )
}

pub fn check_relation_write_with_existing(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    approved: &ApprovedFields,
    actor_roles: &BTreeSet<String>,
    authorized_fields: &BTreeSet<String>,
    existing_record: Option<&CollectionRecord>,
    source_record: &CollectionRecord,
    targets: &[CollectionRecord],
) -> Result<(), BusinessError> {
    check_relation_write_inner(
        relation,
        source,
        target,
        approved,
        actor_roles,
        authorized_fields,
        existing_record,
        source_record,
        targets,
    )
}

pub fn check_relation_write_set_with_existing(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    approved: &ApprovedFields,
    actor_roles: &BTreeSet<String>,
    authorized_fields: &BTreeSet<String>,
    existing_record: Option<&CollectionRecord>,
    source_record: &CollectionRecord,
    sources: &[CollectionRecord],
    targets: &[CollectionRecord],
) -> Result<(), BusinessError> {
    check_relation_write_inner(
        relation,
        source,
        target,
        approved,
        actor_roles,
        authorized_fields,
        existing_record,
        source_record,
        targets,
    )?;
    let mut substituted: Vec<CollectionRecord> = sources.to_vec();
    match existing_record {
        Some(existing) => {
            let Some(slot) = substituted.iter_mut().find(|record| *record == existing) else {
                return Err(invalid(
                    "The existing collection record is not in the source set.",
                ));
            };
            *slot = source_record.clone();
        }
        None => {
            substituted.push(source_record.clone());
        }
    }
    if self_relation(relation) {
        check_relation_set(
            relation,
            source,
            target,
            approved,
            &substituted,
            &substituted,
        )
    } else {
        check_relation_set(relation, source, target, approved, &substituted, targets)
    }
}

fn check_relation_write_inner(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    approved: &ApprovedFields,
    actor_roles: &BTreeSet<String>,
    authorized_fields: &BTreeSet<String>,
    existing_record: Option<&CollectionRecord>,
    source_record: &CollectionRecord,
    targets: &[CollectionRecord],
) -> Result<(), BusinessError> {
    relation.validate(source, target, approved)?;
    if !roles_valid(actor_roles) {
        return Err(invalid("Provide bounded collection relation actor roles."));
    }
    let source_field = field_of(source, &relation.source_field).ok_or_else(unknown_field)?;
    let target_field = field_of(target, &relation.target_key_field).ok_or_else(unknown_field)?;
    if !authorized_fields.contains(&relation.source_field)
        || !source_field.write_permitted(actor_roles)
        || (source_record.values.contains_key(&relation.source_field)
            && (!source_field.read_permitted(actor_roles)
                || !target_field.read_permitted(actor_roles)))
    {
        return Err(field_not_permitted());
    }
    check_record(source_record, source, approved)?;
    check_records(targets, target, approved)?;
    if let Some(existing) = existing_record {
        check_record(existing, source, approved)?;
    }
    let existing_key = if self_relation(relation) {
        existing_record
            .and_then(|record| record.values.get(&relation.target_key_field))
            .and_then(key_text)
    } else {
        None
    };
    let Some(key) = source_record.values.get(&relation.source_field) else {
        return Ok(());
    };
    let Some(rendered_key) = key_text(key) else {
        return Err(type_mismatch());
    };
    match_target(relation, targets, key)?;
    if !self_relation(relation) {
        return Ok(());
    }
    if source_record
        .values
        .get(&relation.target_key_field)
        .and_then(key_text)
        .as_deref()
        == Some(rendered_key.as_str())
    {
        return Err(cycle_reference());
    }
    if let Some(own_key) = source_record
        .values
        .get(&relation.target_key_field)
        .and_then(key_text)
    {
        for record in targets {
            if existing_record.is_some_and(|existing| existing == record) {
                continue;
            }
            if record
                .values
                .get(&relation.target_key_field)
                .and_then(key_text)
                .as_deref()
                == Some(own_key.as_str())
            {
                return Err(ambiguous_reference());
            }
        }
    }
    if relation.cardinality == RelationCardinality::OneToOne {
        let own_key = source_record
            .values
            .get(&relation.target_key_field)
            .and_then(key_text);
        for record in targets {
            let sibling_key = record
                .values
                .get(&relation.target_key_field)
                .and_then(key_text);
            if record == source_record || existing_record.is_some_and(|existing| existing == record)
            {
                continue;
            }
            if existing_record.is_some()
                && ((own_key.is_some() && own_key == sibling_key)
                    || (existing_key.is_some() && existing_key == sibling_key))
            {
                return Err(ambiguous_reference());
            }
            if (own_key.is_some() && own_key == sibling_key)
                || (existing_key.is_some() && existing_key == sibling_key)
            {
                continue;
            }
            if record
                .values
                .get(&relation.source_field)
                .and_then(key_text)
                .as_deref()
                == Some(rendered_key.as_str())
            {
                return Err(cardinality_violated());
            }
        }
    }
    let mut edges: BTreeMap<String, String> = BTreeMap::new();
    for record in targets {
        if existing_record.is_some_and(|existing| existing == record) {
            continue;
        }
        if let (Some(record_key), Some(next)) = (
            record
                .values
                .get(&relation.target_key_field)
                .and_then(key_text),
            record.values.get(&relation.source_field).and_then(key_text),
        ) {
            if existing_key.as_deref() == Some(record_key.as_str()) {
                continue;
            }
            insert_edge(&mut edges, record_key, next)?;
        }
    }
    if let Some(own_key) = source_record
        .values
        .get(&relation.target_key_field)
        .and_then(key_text)
    {
        edges.insert(own_key, rendered_key.clone());
    }
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut current = rendered_key;
    loop {
        if !visited.insert(current.clone()) {
            return Err(cycle_reference());
        }
        match edges.get(&current) {
            Some(next) => current = next.clone(),
            None => return Ok(()),
        }
    }
}

pub fn check_relation_set(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    approved: &ApprovedFields,
    sources: &[CollectionRecord],
    targets: &[CollectionRecord],
) -> Result<(), BusinessError> {
    relation.validate(source, target, approved)?;
    check_records(sources, source, approved)?;
    check_records(targets, target, approved)?;
    let mut target_keys: BTreeMap<String, usize> = BTreeMap::new();
    for record in targets {
        if let Some(value) = record.values.get(&relation.target_key_field) {
            let Some(rendered) = key_text(value) else {
                return Err(type_mismatch());
            };
            let count = target_keys.entry(rendered).or_insert(0);
            *count += 1;
            if *count > 1 {
                return Err(ambiguous_reference());
            }
        }
    }
    let mut references: BTreeMap<String, usize> = BTreeMap::new();
    for record in sources {
        let Some(key) = record.values.get(&relation.source_field) else {
            continue;
        };
        let Some(rendered) = key_text(key) else {
            return Err(type_mismatch());
        };
        if !target_keys.contains_key(&rendered) {
            return Err(dangling_reference());
        }
        let count = references.entry(rendered).or_insert(0);
        *count += 1;
        if relation.cardinality == RelationCardinality::OneToOne && *count > 1 {
            return Err(cardinality_violated());
        }
    }
    if !self_relation(relation) {
        return Ok(());
    }
    let mut edges: BTreeMap<String, String> = BTreeMap::new();
    for record in targets {
        if let (Some(record_key), Some(next)) = (
            record
                .values
                .get(&relation.target_key_field)
                .and_then(key_text),
            record.values.get(&relation.source_field).and_then(key_text),
        ) {
            insert_edge(&mut edges, record_key, next)?;
        }
    }
    let mut seen_source_keys: BTreeSet<String> = BTreeSet::new();
    for record in sources {
        let Some(record_key) = record
            .values
            .get(&relation.target_key_field)
            .and_then(key_text)
        else {
            continue;
        };
        if !seen_source_keys.insert(record_key.clone()) {
            return Err(ambiguous_reference());
        }
        match record.values.get(&relation.source_field).and_then(key_text) {
            Some(next) => {
                edges.insert(record_key, next);
            }
            None => {
                if record.values.contains_key(&relation.source_field) {
                    return Err(type_mismatch());
                }
                edges.remove(&record_key);
            }
        }
    }
    for start in edges.keys().cloned().collect::<Vec<_>>() {
        let mut visited: BTreeSet<String> = BTreeSet::new();
        let mut current = start;
        loop {
            if !visited.insert(current.clone()) {
                return Err(cycle_reference());
            }
            match edges.get(&current) {
                Some(next) => current = next.clone(),
                None => break,
            }
        }
    }
    Ok(())
}

pub fn plan_relation_delete(
    relation: &CollectionRelation,
    source: &MenuDefinition,
    target: &MenuDefinition,
    approved: &ApprovedFields,
    target_record: &CollectionRecord,
    sources: &[CollectionRecord],
) -> Result<RelationDeletionPlan, BusinessError> {
    relation.validate(source, target, approved)?;
    if let Err(error) = check_record(target_record, target, approved) {
        let key_absent = !target_record
            .values
            .contains_key(&relation.target_key_field);
        if !(error.code == "WORKSPACE_COLLECTION_REQUIRED_MISSING" && key_absent) {
            return Err(error);
        }
    }
    check_records(sources, source, approved)?;
    let Some(key) = target_record.values.get(&relation.target_key_field) else {
        return Err(target_key_missing());
    };
    let Some(target_key) = key_text(key) else {
        return Err(type_mismatch());
    };
    let mut seen_keys: BTreeSet<String> = BTreeSet::new();
    let mut seen_records: Vec<CollectionRecord> = Vec::new();
    let mut referencing: Vec<CollectionRecord> = Vec::new();
    for record in sources {
        if same_target(relation, target_record, &target_key, record) {
            continue;
        }
        if record
            .values
            .get(&relation.source_field)
            .and_then(key_text)
            .as_deref()
            != Some(target_key.as_str())
        {
            continue;
        }
        if !mark_seen(&mut seen_keys, &mut seen_records, record, relation) {
            continue;
        }
        referencing.push(record.clone());
    }
    match relation.on_delete {
        RelationOnDelete::Restrict => {
            if referencing.is_empty() {
                Ok(RelationDeletionPlan::default())
            } else {
                Err(delete_restricted())
            }
        }
        RelationOnDelete::Clear => {
            let source_field =
                field_of(source, &relation.source_field).ok_or_else(unknown_field)?;
            if source_field.required && !referencing.is_empty() {
                return Err(required_missing());
            }
            let mut cleared = Vec::new();
            for mut record in referencing {
                record.values.remove(&relation.source_field);
                cleared.push(record);
            }
            Ok(RelationDeletionPlan {
                cleared,
                cascade: Vec::new(),
            })
        }
        RelationOnDelete::Cascade => {
            let mut cascade = referencing;
            if self_relation(relation) {
                let mut frontier = cascade.clone();
                while !frontier.is_empty() {
                    let mut next = Vec::new();
                    for parent in &frontier {
                        let Some(parent_key) = parent
                            .values
                            .get(&relation.target_key_field)
                            .and_then(key_text)
                        else {
                            continue;
                        };
                        for record in sources {
                            if same_target(relation, target_record, &target_key, record) {
                                continue;
                            }
                            if record
                                .values
                                .get(&relation.source_field)
                                .and_then(key_text)
                                .as_deref()
                                != Some(parent_key.as_str())
                            {
                                continue;
                            }
                            if !mark_seen(&mut seen_keys, &mut seen_records, record, relation) {
                                continue;
                            }
                            next.push(record.clone());
                        }
                    }
                    cascade.extend(next.iter().cloned());
                    frontier = next;
                }
            }
            Ok(RelationDeletionPlan {
                cleared: Vec::new(),
                cascade,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::domain_supplementary_menu::{MenuDefinitionState, MenuStorageBinding};
    use serde_json::json;

    fn approved() -> ApprovedFields {
        ApprovedFields::new(
            [
                "shift.note",
                "shift.hours",
                "shift.lead",
                "shift.reviewed",
                "crew.code",
                "crew.display",
                "crew.level",
                "category.name",
                "category.parent",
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

    fn named<'a>(definition: &'a mut MenuDefinition, name: &str) -> &'a mut MenuField {
        definition
            .fields
            .iter_mut()
            .find(|field| field.name == name)
            .unwrap()
    }

    fn source_menu() -> MenuDefinition {
        let mut note = field("note", MenuFieldKind::Text, "shift.note");
        note.required = true;
        let mut lead = field("lead", MenuFieldKind::Text, "shift.lead");
        lead.audience = vec!["managers".to_owned()];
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
                lead,
                field("reviewed", MenuFieldKind::Boolean, "shift.reviewed"),
            ],
        }
    }

    fn target_menu() -> MenuDefinition {
        let mut code = field("code", MenuFieldKind::Text, "crew.code");
        code.required = true;
        code.read_audience = vec!["managers".to_owned()];
        MenuDefinition {
            id: "menu-crew-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Crew record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_crew_records".to_owned(),
            },
            fields: vec![
                code,
                field("display", MenuFieldKind::Text, "crew.display"),
                field("level", MenuFieldKind::Number, "crew.level"),
            ],
        }
    }

    fn category_menu() -> MenuDefinition {
        let mut name = field("name", MenuFieldKind::Text, "category.name");
        name.required = true;
        MenuDefinition {
            id: "menu-category-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Category record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_category_records".to_owned(),
            },
            fields: vec![
                name,
                field("parent", MenuFieldKind::Text, "category.parent"),
            ],
        }
    }

    fn relation() -> CollectionRelation {
        CollectionRelation {
            id: "shift-lead-relation".to_owned(),
            company_id: "company".to_owned(),
            source_menu_id: "menu-shift-record".to_owned(),
            source_collection: "ext_shift_records".to_owned(),
            source_field: "lead".to_owned(),
            target_menu_id: "menu-crew-record".to_owned(),
            target_collection: "ext_crew_records".to_owned(),
            target_key_field: "code".to_owned(),
            cardinality: RelationCardinality::ManyToOne,
            on_delete: RelationOnDelete::Restrict,
        }
    }

    fn category_relation() -> CollectionRelation {
        CollectionRelation {
            id: "category-parent-relation".to_owned(),
            company_id: "company".to_owned(),
            source_menu_id: "menu-category-record".to_owned(),
            source_collection: "ext_category_records".to_owned(),
            source_field: "parent".to_owned(),
            target_menu_id: "menu-category-record".to_owned(),
            target_collection: "ext_category_records".to_owned(),
            target_key_field: "name".to_owned(),
            cardinality: RelationCardinality::ManyToOne,
            on_delete: RelationOnDelete::Cascade,
        }
    }

    fn source_record(lead: Option<&str>) -> CollectionRecord {
        let mut values = BTreeMap::from([
            ("note".to_owned(), json!("hello")),
            ("hours".to_owned(), json!(8)),
        ]);
        if let Some(lead) = lead {
            values.insert("lead".to_owned(), json!(lead));
        }
        CollectionRecord {
            company_id: "company".to_owned(),
            menu_id: "menu-shift-record".to_owned(),
            collection: "ext_shift_records".to_owned(),
            version: 1,
            values,
            preserved: BTreeMap::new(),
        }
    }

    fn target_record(code: &str) -> CollectionRecord {
        CollectionRecord {
            company_id: "company".to_owned(),
            menu_id: "menu-crew-record".to_owned(),
            collection: "ext_crew_records".to_owned(),
            version: 1,
            values: BTreeMap::from([
                ("code".to_owned(), json!(code)),
                ("display".to_owned(), json!("Crew lead")),
                ("level".to_owned(), json!(3)),
            ]),
            preserved: BTreeMap::new(),
        }
    }

    fn category_record(name: &str, parent: Option<&str>) -> CollectionRecord {
        let mut values = BTreeMap::from([("name".to_owned(), json!(name))]);
        if let Some(parent) = parent {
            values.insert("parent".to_owned(), json!(parent));
        }
        CollectionRecord {
            company_id: "company".to_owned(),
            menu_id: "menu-category-record".to_owned(),
            collection: "ext_category_records".to_owned(),
            version: 1,
            values,
            preserved: BTreeMap::new(),
        }
    }

    fn roles(tags: &[&str]) -> BTreeSet<String> {
        tags.iter().map(|tag| tag.to_string()).collect()
    }

    fn authorized(name: &str) -> BTreeSet<String> {
        BTreeSet::from([name.to_owned()])
    }

    #[test]
    fn relation_labels_and_wire_form_are_stable() {
        assert_eq!(RelationCardinality::ManyToOne.as_str(), "many-to-one");
        assert_eq!(RelationCardinality::OneToOne.as_str(), "one-to-one");
        assert_eq!(RelationOnDelete::Restrict.as_str(), "restrict");
        assert_eq!(RelationOnDelete::Clear.as_str(), "clear");
        assert_eq!(RelationOnDelete::Cascade.as_str(), "cascade");
        let parsed: CollectionRelation = serde_json::from_value(json!({
            "id": "shift-lead-relation",
            "companyId": "company",
            "sourceMenuId": "menu-shift-record",
            "sourceCollection": "ext_shift_records",
            "sourceField": "lead",
            "targetMenuId": "menu-crew-record",
            "targetCollection": "ext_crew_records",
            "targetKeyField": "code",
            "cardinality": "many-to-one",
            "onDelete": "restrict"
        }))
        .unwrap();
        assert_eq!(parsed, relation());
    }

    #[test]
    fn validate_accepts_typed_relation_in_one_company_scope() {
        relation()
            .validate(&source_menu(), &target_menu(), &approved())
            .unwrap();
        category_relation()
            .validate(&category_menu(), &category_menu(), &approved())
            .unwrap();
        let mut number_relation = relation();
        number_relation.source_field = "hours".to_owned();
        number_relation.target_key_field = "level".to_owned();
        number_relation
            .validate(&source_menu(), &target_menu(), &approved())
            .unwrap();
    }

    #[test]
    fn validate_rejects_cross_scope_mismatched_and_unapproved_definitions() {
        let mut cross_company = relation();
        cross_company.company_id = "other".to_owned();
        assert_eq!(
            cross_company
                .validate(&source_menu(), &target_menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_RELATION_SCOPE_MISMATCH"
        );
        let mut cross_target = target_menu();
        cross_target.company_id = "other".to_owned();
        assert_eq!(
            relation()
                .validate(&source_menu(), &cross_target, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_RELATION_SCOPE_MISMATCH"
        );
        let mut wrong_collection = relation();
        wrong_collection.target_collection = "ext_other".to_owned();
        assert_eq!(
            wrong_collection
                .validate(&source_menu(), &target_menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_RELATION_SCOPE_MISMATCH"
        );
        let mut unapproved = source_menu();
        named(&mut unapproved, "hours").extension_field = "shift.unknown".to_owned();
        assert_eq!(
            relation()
                .validate(&unapproved, &target_menu(), &approved())
                .unwrap_err()
                .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
    }

    #[test]
    fn validate_rejects_unknown_core_and_mistyped_relation_fields() {
        let mut unknown_source = relation();
        unknown_source.source_field = "mentor".to_owned();
        assert_eq!(
            unknown_source
                .validate(&source_menu(), &target_menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_RELATION_UNKNOWN_FIELD"
        );
        let mut unknown_target = relation();
        unknown_target.target_key_field = "uid".to_owned();
        assert_eq!(
            unknown_target
                .validate(&source_menu(), &target_menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_RELATION_UNKNOWN_FIELD"
        );
        let mut core = relation();
        core.source_field = "core_lead".to_owned();
        assert_eq!(
            core.validate(&source_menu(), &target_menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_RELATION_INVALID"
        );
        let mut boolean_ref = relation();
        boolean_ref.source_field = "reviewed".to_owned();
        assert_eq!(
            boolean_ref
                .validate(&source_menu(), &target_menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_RELATION_TYPE_MISMATCH"
        );
        let mut kind_mismatch = relation();
        kind_mismatch.source_field = "hours".to_owned();
        assert_eq!(
            kind_mismatch
                .validate(&source_menu(), &target_menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_RELATION_TYPE_MISMATCH"
        );
    }

    #[test]
    fn validate_rejects_unpublished_pinned_endpoint_revisions() {
        let mut draft_source = source_menu();
        draft_source.state = MenuDefinitionState::Draft;
        let draft_err = relation()
            .validate(&draft_source, &target_menu(), &approved())
            .unwrap_err();
        assert_eq!(draft_err.code, "WORKSPACE_RELATION_MENU_NOT_PUBLISHED");
        assert_eq!(draft_err.kind, FailureKind::Conflict);
        let mut disabled_target = target_menu();
        disabled_target.state = MenuDefinitionState::Disabled;
        let disabled_err = relation()
            .validate(&source_menu(), &disabled_target, &approved())
            .unwrap_err();
        assert_eq!(disabled_err.code, "WORKSPACE_RELATION_MENU_NOT_PUBLISHED");
        assert_eq!(disabled_err.kind, FailureKind::Conflict);
    }

    #[test]
    fn authorized_relation_rejects_target_field_removed_in_selected_revision() {
        let mut revised = target_menu();
        revised.version = 2;
        revised.fields.retain(|field| field.name != "code");
        let targets = vec![target_record("crew-1")];
        assert_eq!(
            relation()
                .validate(&source_menu(), &revised, &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_RELATION_UNKNOWN_FIELD"
        );
        assert_eq!(
            resolve_relation(
                &relation(),
                &source_menu(),
                &revised,
                &approved(),
                &roles(&["managers"]),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_UNKNOWN_FIELD"
        );
        assert_eq!(
            check_relation_write(
                &relation(),
                &source_menu(),
                &revised,
                &approved(),
                &roles(&["managers"]),
                &authorized("lead"),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_UNKNOWN_FIELD"
        );
        assert_eq!(
            check_relation_set(
                &relation(),
                &source_menu(),
                &revised,
                &approved(),
                &[source_record(Some("crew-1"))],
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_UNKNOWN_FIELD"
        );
        assert_eq!(
            plan_relation_delete(
                &relation(),
                &source_menu(),
                &revised,
                &approved(),
                &target_record("crew-1"),
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_UNKNOWN_FIELD"
        );
    }

    #[test]
    fn relation_rejects_target_field_outside_approved_fields() {
        let mut unauthorized = target_menu();
        named(&mut unauthorized, "code").extension_field = "crew.unknown".to_owned();
        let targets = vec![target_record("crew-1")];
        assert_eq!(
            relation()
                .validate(&source_menu(), &unauthorized, &approved())
                .unwrap_err()
                .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
        assert_eq!(
            resolve_relation(
                &relation(),
                &source_menu(),
                &unauthorized,
                &approved(),
                &roles(&["managers"]),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err()
            .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
        assert_eq!(
            check_relation_write(
                &relation(),
                &source_menu(),
                &unauthorized,
                &approved(),
                &roles(&["managers"]),
                &authorized("lead"),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err()
            .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
        assert_eq!(
            check_relation_set(
                &relation(),
                &source_menu(),
                &unauthorized,
                &approved(),
                &[source_record(Some("crew-1"))],
                &targets,
            )
            .unwrap_err()
            .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
        assert_eq!(
            plan_relation_delete(
                &relation(),
                &source_menu(),
                &unauthorized,
                &approved(),
                &target_record("crew-1"),
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err()
            .code,
            "MENU_DEFINITION_UNAPPROVED_FIELD"
        );
    }

    #[test]
    fn validate_rejects_self_relation_across_republished_revisions() {
        let mut revised = category_menu();
        revised.version = 2;
        category_relation()
            .validate(&revised, &revised, &approved())
            .unwrap();
        let targets = vec![category_record("root", None)];
        let sources = vec![category_record("beta", Some("root"))];
        let validate_err = category_relation()
            .validate(&category_menu(), &revised, &approved())
            .unwrap_err();
        assert_eq!(validate_err.code, "WORKSPACE_RELATION_VERSION_MISMATCH");
        assert_eq!(validate_err.kind, FailureKind::Conflict);
        assert_eq!(
            resolve_relation(
                &category_relation(),
                &category_menu(),
                &revised,
                &approved(),
                &roles(&["staff"]),
                &sources[0],
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_VERSION_MISMATCH"
        );
        assert_eq!(
            check_relation_write(
                &category_relation(),
                &category_menu(),
                &revised,
                &approved(),
                &roles(&["staff"]),
                &authorized("parent"),
                &sources[0],
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_VERSION_MISMATCH"
        );
        assert_eq!(
            check_relation_set(
                &category_relation(),
                &category_menu(),
                &revised,
                &approved(),
                &sources,
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_VERSION_MISMATCH"
        );
        assert_eq!(
            plan_relation_delete(
                &category_relation(),
                &category_menu(),
                &revised,
                &approved(),
                &category_record("root", None),
                &sources,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_VERSION_MISMATCH"
        );
    }

    #[test]
    fn resolve_returns_the_unique_target_in_owner_scope() {
        let targets = vec![target_record("crew-1"), target_record("crew-2")];
        let resolved = resolve_relation(
            &relation(),
            &source_menu(),
            &target_menu(),
            &approved(),
            &roles(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap();
        assert_eq!(resolved.relation_id, "shift-lead-relation");
        assert_eq!(resolved.source_field, "lead");
        assert_eq!(resolved.target_menu_id, "menu-crew-record");
        assert_eq!(resolved.target_collection, "ext_crew_records");
        assert_eq!(resolved.target_key, Some(json!("crew-1")));
        assert_eq!(resolved.target, Some(target_record("crew-1")));
        let empty = resolve_relation(
            &relation(),
            &source_menu(),
            &target_menu(),
            &approved(),
            &roles(&["managers"]),
            &source_record(None),
            &targets,
        )
        .unwrap();
        assert_eq!(empty.target_key, None);
        assert_eq!(empty.target, None);
    }

    #[test]
    fn resolve_guards_source_and_target_field_read_access() {
        let targets = vec![target_record("crew-1")];
        let staff = resolve_relation(
            &relation(),
            &source_menu(),
            &target_menu(),
            &approved(),
            &roles(&["staff"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(staff.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(staff.kind, FailureKind::Forbidden);
        let mut source = source_menu();
        named(&mut source, "lead").read_audience = vec!["managers".to_owned()];
        let mut target = target_menu();
        named(&mut target, "code").read_audience = Vec::new();
        let staff_source = resolve_relation(
            &relation(),
            &source,
            &target,
            &approved(),
            &roles(&["staff"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(staff_source.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        resolve_relation(
            &relation(),
            &source,
            &target,
            &approved(),
            &roles(&["managers"]),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap();
    }

    #[test]
    fn resolve_rejects_dangling_ambiguous_and_cross_scope_targets() {
        let targets = vec![target_record("crew-1")];
        assert_eq!(
            resolve_relation(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &roles(&["managers"]),
                &source_record(Some("missing")),
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_DANGLING_REFERENCE"
        );
        let duplicated = vec![target_record("crew-1"), target_record("crew-1")];
        assert_eq!(
            resolve_relation(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &roles(&["managers"]),
                &source_record(Some("crew-1")),
                &duplicated,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE"
        );
        let mut cross_scope = target_record("crew-1");
        cross_scope.company_id = "other".to_owned();
        assert_eq!(
            resolve_relation(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &roles(&["managers"]),
                &source_record(Some("crew-1")),
                &[cross_scope],
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        let mut mistyped = source_record(Some("crew-1"));
        mistyped.values.insert("lead".to_owned(), json!(42));
        assert_eq!(
            resolve_relation(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &roles(&["managers"]),
                &mistyped,
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_TYPE_MISMATCH"
        );
    }

    #[test]
    fn write_set_and_delete_reject_cross_scope_targets() {
        let mut undeclared = relation();
        undeclared.target_menu_id = "menu-other-record".to_owned();
        assert_eq!(
            undeclared
                .validate(&source_menu(), &target_menu(), &approved())
                .unwrap_err()
                .code,
            "WORKSPACE_RELATION_SCOPE_MISMATCH"
        );
        let mut foreign = target_record("crew-1");
        foreign.company_id = "other".to_owned();
        assert_eq!(
            check_relation_write(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &roles(&["managers"]),
                &authorized("lead"),
                &source_record(Some("crew-1")),
                &[foreign.clone()],
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        assert_eq!(
            check_relation_set(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &[source_record(Some("crew-1"))],
                &[foreign.clone()],
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
        assert_eq!(
            plan_relation_delete(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &foreign,
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn resolve_number_keyed_relation_matches_typed_values() {
        let mut number_relation = relation();
        number_relation.source_field = "hours".to_owned();
        number_relation.target_key_field = "level".to_owned();
        let mut record = source_record(None);
        record.values.insert("hours".to_owned(), json!(3));
        let resolved = resolve_relation(
            &number_relation,
            &source_menu(),
            &target_menu(),
            &approved(),
            &roles(&["managers"]),
            &record,
            &[target_record("crew-1")],
        )
        .unwrap();
        assert_eq!(resolved.target_key, Some(json!(3)));
        assert_eq!(resolved.target, Some(target_record("crew-1")));
    }

    #[test]
    fn write_guard_requires_authorized_permitted_field_and_existing_target() {
        let targets = vec![target_record("crew-1")];
        let staff = check_relation_write(
            &relation(),
            &source_menu(),
            &target_menu(),
            &approved(),
            &roles(&["staff"]),
            &authorized("lead"),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(staff.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(staff.kind, FailureKind::Forbidden);
        assert_eq!(
            check_relation_write(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &roles(&["managers"]),
                &BTreeSet::new(),
                &source_record(Some("crew-1")),
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_FIELD_NOT_PERMITTED"
        );
        check_relation_write(
            &relation(),
            &source_menu(),
            &target_menu(),
            &approved(),
            &roles(&["managers"]),
            &authorized("lead"),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap();
        check_relation_write(
            &relation(),
            &source_menu(),
            &target_menu(),
            &approved(),
            &roles(&["managers"]),
            &authorized("lead"),
            &source_record(None),
            &targets,
        )
        .unwrap();
        assert_eq!(
            check_relation_write(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &roles(&["managers"]),
                &authorized("lead"),
                &source_record(Some("missing")),
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_DANGLING_REFERENCE"
        );
        let mut mistyped = source_record(Some("crew-1"));
        mistyped.values.insert("lead".to_owned(), json!(42));
        assert_eq!(
            check_relation_write(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &roles(&["managers"]),
                &authorized("lead"),
                &mistyped,
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_TYPE_MISMATCH"
        );
    }

    #[test]
    fn write_guard_rejects_linking_to_a_target_key_the_actor_cannot_read() {
        let mut target = target_menu();
        named(&mut target, "code").read_audience = vec!["supervisors".to_owned()];
        let targets = vec![target_record("crew-1")];
        let denied = check_relation_write(
            &relation(),
            &source_menu(),
            &target,
            &approved(),
            &roles(&["managers"]),
            &authorized("lead"),
            &source_record(Some("crew-1")),
            &targets,
        )
        .unwrap_err();
        assert_eq!(denied.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        check_relation_write(
            &relation(),
            &source_menu(),
            &target,
            &approved(),
            &roles(&["managers"]),
            &authorized("lead"),
            &source_record(None),
            &targets,
        )
        .unwrap();
    }

    #[test]
    fn set_check_rejects_dangling_ambiguous_and_one_to_one_duplicates() {
        let targets = vec![target_record("crew-1"), target_record("crew-2")];
        let sources = vec![
            source_record(Some("crew-1")),
            source_record(Some("crew-1")),
            source_record(None),
        ];
        check_relation_set(
            &relation(),
            &source_menu(),
            &target_menu(),
            &approved(),
            &sources,
            &targets,
        )
        .unwrap();
        let mut one_to_one = relation();
        one_to_one.cardinality = RelationCardinality::OneToOne;
        assert_eq!(
            check_relation_set(
                &one_to_one,
                &source_menu(),
                &target_menu(),
                &approved(),
                &sources,
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CARDINALITY"
        );
        assert_eq!(
            check_relation_set(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &[source_record(Some("missing"))],
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_DANGLING_REFERENCE"
        );
        let duplicated = vec![target_record("crew-1"), target_record("crew-1")];
        assert_eq!(
            check_relation_set(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &[source_record(Some("crew-1"))],
                &duplicated,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE"
        );
    }

    #[test]
    fn write_guard_rejects_one_to_one_duplicate_reference_in_self_relation() {
        let mut one_to_one = category_relation();
        one_to_one.cardinality = RelationCardinality::OneToOne;
        let records = vec![
            category_record("root", None),
            category_record("alpha", Some("root")),
            category_record("beta", Some("root")),
        ];
        assert_eq!(
            check_relation_write_with_existing(
                &one_to_one,
                &category_menu(),
                &category_menu(),
                &approved(),
                &roles(&["staff"]),
                &authorized("parent"),
                Some(&records[2]),
                &records[2],
                &records,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CARDINALITY"
        );
        check_relation_write_with_existing(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &roles(&["staff"]),
            &authorized("parent"),
            Some(&records[2]),
            &records[2],
            &records,
        )
        .unwrap();
        check_relation_write(
            &one_to_one,
            &category_menu(),
            &category_menu(),
            &approved(),
            &roles(&["staff"]),
            &authorized("parent"),
            &category_record("alpha", Some("root")),
            &[category_record("root", None)],
        )
        .unwrap();
    }

    #[test]
    fn write_guard_with_existing_allows_self_rename_keeping_parent() {
        let mut one_to_one = category_relation();
        one_to_one.cardinality = RelationCardinality::OneToOne;
        let records = vec![
            category_record("root", None),
            category_record("alpha", Some("root")),
        ];
        check_relation_write_with_existing(
            &one_to_one,
            &category_menu(),
            &category_menu(),
            &approved(),
            &roles(&["staff"]),
            &authorized("parent"),
            Some(&records[1]),
            &category_record("alpha2", Some("root")),
            &records,
        )
        .unwrap();
        assert_eq!(
            check_relation_write(
                &one_to_one,
                &category_menu(),
                &category_menu(),
                &approved(),
                &roles(&["staff"]),
                &authorized("parent"),
                &category_record("alpha2", Some("root")),
                &records,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CARDINALITY"
        );
        let with_sibling = vec![
            category_record("root", None),
            category_record("alpha", Some("root")),
            category_record("beta", Some("root")),
        ];
        assert_eq!(
            check_relation_write_with_existing(
                &one_to_one,
                &category_menu(),
                &category_menu(),
                &approved(),
                &roles(&["staff"]),
                &authorized("parent"),
                Some(&with_sibling[1]),
                &category_record("alpha2", Some("root")),
                &with_sibling,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CARDINALITY"
        );
        let substituted = vec![
            category_record("root", None),
            category_record("alpha2", Some("root")),
            category_record("beta", Some("root")),
        ];
        assert_eq!(
            check_relation_set(
                &one_to_one,
                &category_menu(),
                &category_menu(),
                &approved(),
                &substituted,
                &substituted,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CARDINALITY"
        );
    }

    #[test]
    fn write_set_guard_enforces_non_self_one_to_one_on_submit_and_edit() {
        let mut one_to_one = relation();
        one_to_one.cardinality = RelationCardinality::OneToOne;
        let targets = vec![target_record("crew-1"), target_record("crew-2")];
        let first = source_record(Some("crew-1"));
        let mut second = source_record(Some("crew-1"));
        second.values.insert("note".to_owned(), json!("second"));
        assert_eq!(
            check_relation_write_set_with_existing(
                &one_to_one,
                &source_menu(),
                &target_menu(),
                &approved(),
                &roles(&["managers"]),
                &authorized("lead"),
                None,
                &second,
                &[first.clone()],
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CARDINALITY"
        );
        assert_eq!(
            check_relation_write_set_with_existing(
                &one_to_one,
                &source_menu(),
                &target_menu(),
                &approved(),
                &roles(&["managers"]),
                &authorized("lead"),
                None,
                &first,
                &[first.clone()],
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CARDINALITY"
        );
        check_relation_write_set_with_existing(
            &relation(),
            &source_menu(),
            &target_menu(),
            &approved(),
            &roles(&["managers"]),
            &authorized("lead"),
            None,
            &second,
            &[first.clone()],
            &targets,
        )
        .unwrap();
        let mut edited_first = first.clone();
        edited_first
            .values
            .insert("note".to_owned(), json!("edited"));
        check_relation_write_set_with_existing(
            &one_to_one,
            &source_menu(),
            &target_menu(),
            &approved(),
            &roles(&["managers"]),
            &authorized("lead"),
            Some(&first),
            &edited_first,
            &[first.clone()],
            &targets,
        )
        .unwrap();
        let mut other = source_record(Some("crew-2"));
        other.values.insert("note".to_owned(), json!("other"));
        let mut stealing = other.clone();
        stealing.values.insert("lead".to_owned(), json!("crew-1"));
        let other_ref = other.clone();
        assert_eq!(
            check_relation_write_set_with_existing(
                &one_to_one,
                &source_menu(),
                &target_menu(),
                &approved(),
                &roles(&["managers"]),
                &authorized("lead"),
                Some(&other_ref),
                &stealing,
                &[first, other],
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CARDINALITY"
        );
    }

    #[test]
    fn write_set_guard_allows_self_rename_and_rejects_duplicate_target_key() {
        let mut one_to_one = category_relation();
        one_to_one.cardinality = RelationCardinality::OneToOne;
        let records = vec![
            category_record("root", None),
            category_record("alpha", Some("root")),
        ];
        check_relation_write_set_with_existing(
            &one_to_one,
            &category_menu(),
            &category_menu(),
            &approved(),
            &roles(&["staff"]),
            &authorized("parent"),
            Some(&records[1]),
            &category_record("alpha2", Some("root")),
            &records,
            &records,
        )
        .unwrap();
        let duplicated = vec![
            category_record("root", None),
            category_record("alpha", Some("root")),
            category_record("alpha2", None),
        ];
        assert_eq!(
            check_relation_write_with_existing(
                &one_to_one,
                &category_menu(),
                &category_menu(),
                &approved(),
                &roles(&["staff"]),
                &authorized("parent"),
                Some(&duplicated[1]),
                &category_record("alpha2", Some("root")),
                &duplicated,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE"
        );
        let cyclic = vec![
            category_record("alpha", Some("beta")),
            category_record("beta", Some("alpha")),
        ];
        check_relation_write_with_existing(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &roles(&["staff"]),
            &authorized("parent"),
            Some(&cyclic[0]),
            &category_record("alpha2", Some("beta")),
            &cyclic,
        )
        .unwrap();
        assert_eq!(
            check_relation_write(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &roles(&["staff"]),
                &authorized("parent"),
                &category_record("alpha2", Some("beta")),
                &cyclic,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CYCLE"
        );
    }

    #[test]
    fn set_check_accepts_acyclic_self_relation_and_rejects_cycles() {
        let chain = vec![
            category_record("root", None),
            category_record("mid", Some("root")),
            category_record("leaf", Some("mid")),
        ];
        check_relation_set(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &chain,
            &chain,
        )
        .unwrap();
        let cyclic = vec![
            category_record("alpha", Some("beta")),
            category_record("beta", Some("alpha")),
        ];
        assert_eq!(
            check_relation_set(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &cyclic,
                &cyclic,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CYCLE"
        );
        let self_loop = vec![category_record("alpha", Some("alpha"))];
        assert_eq!(
            check_relation_set(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &self_loop,
                &self_loop,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CYCLE"
        );
        assert_eq!(
            check_relation_set(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &[category_record("leaf", Some("missing"))],
                &[category_record("leaf", Some("missing"))],
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_DANGLING_REFERENCE"
        );
    }

    #[test]
    fn write_guard_rejects_self_relation_cycles() {
        let records = vec![
            category_record("alpha", Some("beta")),
            category_record("beta", Some("alpha")),
        ];
        assert_eq!(
            check_relation_write_with_existing(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &roles(&["staff"]),
                &authorized("parent"),
                Some(&records[0]),
                &records[0],
                &records,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CYCLE"
        );
        let self_loop = vec![category_record("alpha", Some("alpha"))];
        assert_eq!(
            check_relation_write_with_existing(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &roles(&["staff"]),
                &authorized("parent"),
                Some(&self_loop[0]),
                &self_loop[0],
                &self_loop,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CYCLE"
        );
        let chain = vec![
            category_record("root", None),
            category_record("leaf", Some("root")),
        ];
        check_relation_write_with_existing(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &roles(&["staff"]),
            &authorized("parent"),
            Some(&chain[1]),
            &chain[1],
            &chain,
        )
        .unwrap();
    }

    #[test]
    fn resolve_rejects_self_relation_cycles_before_returning_the_target() {
        let cyclic = vec![
            category_record("alpha", Some("beta")),
            category_record("beta", Some("alpha")),
        ];
        assert_eq!(
            resolve_relation(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &roles(&["staff"]),
                &cyclic[0],
                &cyclic,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CYCLE"
        );
        let self_loop = vec![category_record("alpha", Some("alpha"))];
        assert_eq!(
            resolve_relation(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &roles(&["staff"]),
                &self_loop[0],
                &self_loop,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CYCLE"
        );
        let chain = vec![
            category_record("root", None),
            category_record("beta", Some("root")),
            category_record("alpha", Some("beta")),
        ];
        let resolved = resolve_relation(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &roles(&["staff"]),
            &chain[2],
            &chain,
        )
        .unwrap();
        assert_eq!(resolved.target, Some(category_record("beta", Some("root"))));
    }

    #[test]
    fn delete_restrict_blocks_referenced_targets_only() {
        let sources = vec![
            source_record(Some("crew-1")),
            source_record(Some("crew-2")),
            source_record(None),
        ];
        let blocked = plan_relation_delete(
            &relation(),
            &source_menu(),
            &target_menu(),
            &approved(),
            &target_record("crew-1"),
            &sources,
        )
        .unwrap_err();
        assert_eq!(blocked.code, "WORKSPACE_RELATION_DELETE_RESTRICTED");
        assert_eq!(blocked.kind, FailureKind::Conflict);
        let unreferenced = target_record("crew-3");
        let plan = plan_relation_delete(
            &relation(),
            &source_menu(),
            &target_menu(),
            &approved(),
            &unreferenced,
            &sources,
        )
        .unwrap();
        assert_eq!(plan, RelationDeletionPlan::default());
    }

    #[test]
    fn delete_clear_removes_only_referencing_values() {
        let mut clearing = relation();
        clearing.on_delete = RelationOnDelete::Clear;
        let referencing = source_record(Some("crew-1"));
        let other = source_record(Some("crew-2"));
        let before = referencing.clone();
        let plan = plan_relation_delete(
            &clearing,
            &source_menu(),
            &target_menu(),
            &approved(),
            &target_record("crew-1"),
            &[referencing.clone(), other],
        )
        .unwrap();
        assert_eq!(referencing, before);
        assert!(plan.cascade.is_empty());
        assert_eq!(plan.cleared.len(), 1);
        assert!(!plan.cleared[0].values.contains_key("lead"));
        assert_eq!(plan.cleared[0].values.get("note"), Some(&json!("hello")));
        check_record(&plan.cleared[0], &source_menu(), &approved()).unwrap();
    }

    #[test]
    fn delete_clear_rejects_required_reference_fields() {
        let mut clearing = relation();
        clearing.on_delete = RelationOnDelete::Clear;
        let mut source = source_menu();
        named(&mut source, "lead").required = true;
        assert_eq!(
            plan_relation_delete(
                &clearing,
                &source,
                &target_menu(),
                &approved(),
                &target_record("crew-1"),
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_REQUIRED_MISSING"
        );
    }

    #[test]
    fn delete_cascade_returns_only_referencing_records() {
        let mut cascading = relation();
        cascading.on_delete = RelationOnDelete::Cascade;
        let referencing = source_record(Some("crew-1"));
        let other = source_record(Some("crew-2"));
        let plan = plan_relation_delete(
            &cascading,
            &source_menu(),
            &target_menu(),
            &approved(),
            &target_record("crew-1"),
            &[referencing.clone(), other],
        )
        .unwrap();
        assert!(plan.cleared.is_empty());
        assert_eq!(plan.cascade, vec![referencing]);
    }

    #[test]
    fn delete_rejects_target_without_key_value() {
        let mut keyless = target_record("crew-1");
        keyless.values.remove("code");
        assert_eq!(
            plan_relation_delete(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &keyless,
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_TARGET_KEY_MISSING"
        );
        let mut strict_target = target_menu();
        named(&mut strict_target, "display").required = true;
        let mut missing_other = target_record("crew-1");
        missing_other.values.remove("display");
        assert_eq!(
            plan_relation_delete(
                &relation(),
                &source_menu(),
                &strict_target,
                &approved(),
                &missing_other,
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_REQUIRED_MISSING"
        );
        let mut foreign_keyless = target_record("crew-1");
        foreign_keyless.company_id = "other".to_owned();
        foreign_keyless.values.remove("code");
        assert_eq!(
            plan_relation_delete(
                &relation(),
                &source_menu(),
                &target_menu(),
                &approved(),
                &foreign_keyless,
                &[source_record(Some("crew-1"))],
            )
            .unwrap_err()
            .code,
            "WORKSPACE_COLLECTION_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn delete_self_relation_cascades_children_not_the_target_itself() {
        let records = vec![
            category_record("root", None),
            category_record("child", Some("root")),
            category_record("other", None),
        ];
        let plan = plan_relation_delete(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &records[0],
            &records,
        )
        .unwrap();
        assert_eq!(plan.cascade, vec![category_record("child", Some("root"))]);
        assert!(plan.cleared.is_empty());
    }

    #[test]
    fn write_guard_rejects_cycle_closed_by_the_written_record() {
        let proposed = category_record("alpha", Some("beta"));
        let stored = vec![
            category_record("alpha", None),
            category_record("beta", Some("alpha")),
        ];
        assert_eq!(
            check_relation_write_with_existing(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &roles(&["staff"]),
                &authorized("parent"),
                Some(&stored[0]),
                &proposed,
                &stored,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CYCLE"
        );
        assert_eq!(
            check_relation_write(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &roles(&["staff"]),
                &authorized("parent"),
                &proposed,
                &[category_record("beta", Some("alpha"))],
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CYCLE"
        );
    }

    #[test]
    fn set_check_rejects_cycle_introduced_by_proposed_sources() {
        let targets = vec![
            category_record("alpha", None),
            category_record("beta", Some("alpha")),
        ];
        let sources = vec![
            category_record("alpha", Some("beta")),
            category_record("beta", Some("alpha")),
        ];
        assert_eq!(
            check_relation_set(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &sources,
                &targets,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_CYCLE"
        );
        check_relation_set(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &targets,
            &targets,
        )
        .unwrap();
    }

    #[test]
    fn delete_cascade_self_relation_includes_transitive_descendants() {
        let records = vec![
            category_record("root", None),
            category_record("child", Some("root")),
            category_record("grandchild", Some("child")),
            category_record("other", None),
        ];
        let plan = plan_relation_delete(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &records[0],
            &records,
        )
        .unwrap();
        assert_eq!(
            plan.cascade,
            vec![
                category_record("child", Some("root")),
                category_record("grandchild", Some("child")),
            ]
        );
        let cyclic = vec![
            category_record("alpha", Some("beta")),
            category_record("beta", Some("alpha")),
        ];
        let plan = plan_relation_delete(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &cyclic[0],
            &cyclic,
        )
        .unwrap();
        assert_eq!(plan.cascade, vec![category_record("beta", Some("alpha"))]);
    }

    #[test]
    fn key_text_canonicalizes_numeric_keys() {
        assert_eq!(key_text(&json!(2)), key_text(&json!(2.0)));
        assert_eq!(key_text(&json!(2)), key_text(&json!(2u64)));
        assert_eq!(key_text(&json!(-0.0)), key_text(&json!(0)));
        assert_eq!(key_text(&json!(2.5)), key_text(&json!(2.50)));
        assert_ne!(key_text(&json!("2")), key_text(&json!(2)));
        assert_eq!(key_text(&json!(true)), None);
        assert_eq!(key_text(&Value::Null), None);
        assert_eq!(key_text(&json!([2])), None);
    }

    #[test]
    fn set_check_applies_cleared_parent_and_rejects_duplicate_source_keys() {
        let stored = vec![
            category_record("alpha", Some("beta")),
            category_record("beta", Some("alpha")),
        ];
        let proposed = vec![
            category_record("alpha", None),
            category_record("beta", Some("alpha")),
        ];
        check_relation_set(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &proposed,
            &stored,
        )
        .unwrap();
        let duplicate = vec![
            category_record("alpha", Some("beta")),
            category_record("alpha", Some("beta")),
            category_record("beta", Some("alpha")),
        ];
        assert_eq!(
            check_relation_set(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &duplicate,
                &stored,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE"
        );
        let conflicting = vec![
            category_record("alpha", Some("beta")),
            category_record("alpha", None),
            category_record("beta", Some("alpha")),
        ];
        assert_eq!(
            check_relation_set(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &conflicting,
                &stored,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE"
        );
    }

    #[test]
    fn write_guard_allows_clearing_and_rejects_duplicate_target_keys() {
        let proposed = category_record("alpha", None);
        let stored = vec![
            category_record("alpha", Some("beta")),
            category_record("beta", Some("alpha")),
        ];
        check_relation_write(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &roles(&["staff"]),
            &authorized("parent"),
            &proposed,
            &stored,
        )
        .unwrap();
        let proposed = category_record("alpha", Some("beta"));
        let stored = vec![
            category_record("alpha", None),
            category_record("beta", Some("gamma")),
            category_record("gamma", Some("alpha")),
            category_record("gamma", Some("root")),
            category_record("root", None),
        ];
        assert_eq!(
            check_relation_write(
                &category_relation(),
                &category_menu(),
                &category_menu(),
                &approved(),
                &roles(&["staff"]),
                &authorized("parent"),
                &proposed,
                &stored,
            )
            .unwrap_err()
            .code,
            "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE"
        );
    }

    #[test]
    fn write_guard_rejects_duplicate_self_target_key_on_create() {
        let mut one_to_one = category_relation();
        one_to_one.cardinality = RelationCardinality::OneToOne;
        let stored = vec![
            category_record("root", None),
            category_record("alpha", Some("root")),
        ];
        for relation in [category_relation(), one_to_one] {
            assert_eq!(
                check_relation_write(
                    &relation,
                    &category_menu(),
                    &category_menu(),
                    &approved(),
                    &roles(&["staff"]),
                    &authorized("parent"),
                    &category_record("alpha", Some("root")),
                    &stored,
                )
                .unwrap_err()
                .code,
                "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE"
            );
            assert_eq!(
                check_relation_write_set_with_existing(
                    &relation,
                    &category_menu(),
                    &category_menu(),
                    &approved(),
                    &roles(&["staff"]),
                    &authorized("parent"),
                    None,
                    &category_record("alpha", Some("root")),
                    &stored,
                    &stored,
                )
                .unwrap_err()
                .code,
                "WORKSPACE_RELATION_AMBIGUOUS_REFERENCE"
            );
        }
        check_relation_write_with_existing(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &roles(&["staff"]),
            &authorized("parent"),
            Some(&stored[1]),
            &category_record("alpha", Some("root")),
            &stored,
        )
        .unwrap();
    }

    #[test]
    fn delete_cascade_dedupes_duplicate_descendant_rows() {
        let records = vec![
            category_record("root", None),
            category_record("child", Some("root")),
            category_record("child", Some("root")),
            category_record("grandchild", Some("child")),
            category_record("other", None),
        ];
        let plan = plan_relation_delete(
            &category_relation(),
            &category_menu(),
            &category_menu(),
            &approved(),
            &records[0],
            &records,
        )
        .unwrap();
        assert_eq!(
            plan.cascade,
            vec![
                category_record("child", Some("root")),
                category_record("grandchild", Some("child")),
            ]
        );
        assert!(plan.cleared.is_empty());
    }

    #[test]
    fn resolve_strips_target_fields_the_actor_cannot_read() {
        let mut target = target_menu();
        named(&mut target, "display").read_audience = vec!["supervisors".to_owned()];
        let mut stored = target_record("crew-1");
        stored
            .preserved
            .insert("legacy_display".to_owned(), json!("Crew lead"));
        let resolved = resolve_relation(
            &relation(),
            &source_menu(),
            &target,
            &approved(),
            &roles(&["managers"]),
            &source_record(Some("crew-1")),
            &[stored],
        )
        .unwrap();
        let resolved_target = resolved.target.unwrap();
        assert_eq!(resolved_target.values.get("code"), Some(&json!("crew-1")));
        assert!(!resolved_target.values.contains_key("display"));
        assert!(resolved_target.preserved.is_empty());
    }

    #[test]
    fn write_guard_rejects_linking_when_actor_cannot_read_source_field() {
        let mut source = source_menu();
        named(&mut source, "lead").read_audience = vec!["supervisors".to_owned()];
        let denied = check_relation_write(
            &relation(),
            &source,
            &target_menu(),
            &approved(),
            &roles(&["managers"]),
            &authorized("lead"),
            &source_record(Some("crew-1")),
            &[target_record("crew-1")],
        )
        .unwrap_err();
        assert_eq!(denied.code, "WORKSPACE_RELATION_FIELD_NOT_PERMITTED");
        assert_eq!(denied.kind, FailureKind::Forbidden);
        check_relation_write(
            &relation(),
            &source,
            &target_menu(),
            &approved(),
            &roles(&["managers"]),
            &authorized("lead"),
            &source_record(None),
            &[target_record("crew-1")],
        )
        .unwrap();
    }
}
