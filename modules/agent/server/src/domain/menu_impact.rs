use super::supplementary_menu::{core_reference, MenuDefinition, MenuField, MenuFieldKind};
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuImpactLevel {
    Low,
    Medium,
    High,
    Unknown,
}

impl MenuImpactLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Unknown => "unknown",
        }
    }

    fn rank(self) -> u8 {
        match self {
            Self::Low => 0,
            Self::Medium => 1,
            Self::Unknown => 2,
            Self::High => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MenuImpactReason {
    NoChange,
    TitleChanged,
    FieldLabelChanged,
    FieldOrderChanged,
    FieldAdded,
    AudienceWidened,
    AudienceWidenedToUniversal,
    CoreStorageBinding,
    CoreFieldBinding,
    FieldRemoved,
    FieldKindChanged,
    MoneyFieldChanged,
    FieldRequiredChanged,
    FieldValidationChanged,
    FieldDefaultChanged,
    FieldBindingChanged,
    AudienceNarrowed,
    StorageChanged,
    MenuMismatch,
    CompanyMismatch,
    VersionNotAdvancing,
    MalformedDefinition,
    InitialPublicationNoBaseline,
}

impl MenuImpactReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoChange => "no-change",
            Self::TitleChanged => "title-changed",
            Self::FieldLabelChanged => "field-label-changed",
            Self::FieldOrderChanged => "field-order-changed",
            Self::FieldAdded => "field-added",
            Self::AudienceWidened => "audience-widened",
            Self::AudienceWidenedToUniversal => "audience-widened-to-universal",
            Self::CoreStorageBinding => "core-storage-binding",
            Self::CoreFieldBinding => "core-field-binding",
            Self::FieldRemoved => "field-removed",
            Self::FieldKindChanged => "field-kind-changed",
            Self::MoneyFieldChanged => "money-field-changed",
            Self::FieldRequiredChanged => "field-required-changed",
            Self::FieldValidationChanged => "field-validation-changed",
            Self::FieldDefaultChanged => "field-default-changed",
            Self::FieldBindingChanged => "field-binding-changed",
            Self::AudienceNarrowed => "audience-narrowed",
            Self::StorageChanged => "storage-changed",
            Self::MenuMismatch => "menu-mismatch",
            Self::CompanyMismatch => "company-mismatch",
            Self::VersionNotAdvancing => "version-not-advancing",
            Self::MalformedDefinition => "malformed-definition",
            Self::InitialPublicationNoBaseline => "initial-publication-no-baseline",
        }
    }

    pub fn level(self) -> MenuImpactLevel {
        match self {
            Self::NoChange
            | Self::TitleChanged
            | Self::FieldLabelChanged
            | Self::FieldOrderChanged => MenuImpactLevel::Low,
            Self::FieldAdded | Self::AudienceWidened => MenuImpactLevel::Medium,
            Self::CoreStorageBinding | Self::CoreFieldBinding => MenuImpactLevel::High,
            Self::FieldRemoved
            | Self::FieldKindChanged
            | Self::MoneyFieldChanged
            | Self::FieldRequiredChanged
            | Self::FieldValidationChanged
            | Self::FieldDefaultChanged
            | Self::FieldBindingChanged
            | Self::AudienceNarrowed
            | Self::AudienceWidenedToUniversal
            | Self::StorageChanged
            | Self::MenuMismatch
            | Self::CompanyMismatch
            | Self::VersionNotAdvancing
            | Self::InitialPublicationNoBaseline
            | Self::MalformedDefinition => MenuImpactLevel::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MenuHumanDecision {
    Pending,
    PublishApproved,
    PublishDenied,
    SentForReview,
}

impl MenuHumanDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::PublishApproved => "publish-approved",
            Self::PublishDenied => "publish-denied",
            Self::SentForReview => "sent-for-review",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuImpact {
    pub level: MenuImpactLevel,
    pub reasons: Vec<MenuImpactReason>,
}

impl MenuImpact {
    fn from_reasons(reasons: Vec<MenuImpactReason>) -> Self {
        let level = reasons
            .iter()
            .map(|reason| reason.level())
            .max_by_key(|level| level.rank())
            .unwrap_or(MenuImpactLevel::Low);
        Self { level, reasons }
    }

    pub fn contains(&self, reason: MenuImpactReason) -> bool {
        self.reasons.contains(&reason)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuImpactAssessment {
    pub menu_id: String,
    pub company_id: String,
    pub published_version: i64,
    pub draft_version: i64,
    pub impact: MenuImpact,
    #[serde(default)]
    pub content_hash: String,
}

impl MenuImpactAssessment {
    pub fn decide(
        self,
        decision: MenuHumanDecision,
        actor_id: Option<String>,
        version_in_use: i64,
    ) -> MenuImpactDecision {
        MenuImpactDecision {
            assessment: self,
            decision,
            actor_id,
            version_in_use,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuImpactDecision {
    pub assessment: MenuImpactAssessment,
    pub decision: MenuHumanDecision,
    pub actor_id: Option<String>,
    pub version_in_use: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldAccessAction {
    Read,
    Write,
    Export,
}

impl FieldAccessAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Export => "export",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionAccessChange {
    pub field: String,
    pub action: FieldAccessAction,
    pub sensitive: bool,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldPermissionImpact {
    pub name: String,
    pub sensitive: bool,
    pub added: bool,
    pub removed: bool,
    pub read_lost: Vec<String>,
    pub read_gained: Vec<String>,
    pub write_lost: Vec<String>,
    pub write_gained: Vec<String>,
    pub export_lost: Vec<String>,
    pub export_gained: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionImpact {
    pub menu_id: String,
    pub company_id: String,
    pub assessment: MenuImpactAssessment,
    pub affected_fields: Vec<FieldPermissionImpact>,
    pub denied_by_change: Vec<PermissionAccessChange>,
    pub gained_by_change: Vec<PermissionAccessChange>,
    #[serde(default)]
    pub affected_records: usize,
    #[serde(default)]
    pub records_examined: usize,
}

fn permission_impact_invalid() -> BusinessError {
    BusinessError::invalid(
        "MENU_PERMISSION_IMPACT_INVALID_TARGET",
        "Compare permission impact only between a published menu and a draft for the same menu and Company.",
    )
}

fn audience_set(tags: &[String]) -> BTreeSet<String> {
    if tags.is_empty() {
        return BTreeSet::from(["*".to_owned()]);
    }
    tags.iter().cloned().collect()
}

fn access_change(
    field: &str,
    action: FieldAccessAction,
    sensitive: bool,
    tags: &BTreeSet<String>,
) -> PermissionAccessChange {
    PermissionAccessChange {
        field: field.to_owned(),
        action,
        sensitive,
        tags: tags.iter().cloned().collect(),
    }
}

pub fn permission_impact(
    published: &MenuDefinition,
    draft: &MenuDefinition,
) -> Result<PermissionImpact, BusinessError> {
    let mut before = published.clone();
    before.materialize_audiences();
    let mut after = draft.clone();
    after.materialize_audiences();
    if blank(&before.id)
        || blank(&after.id)
        || blank(&before.company_id)
        || blank(&after.company_id)
        || before.id != after.id
        || before.company_id != after.company_id
        || malformed(&before)
        || malformed(&after)
        || core_reference(&before.storage.collection)
        || core_reference(&after.storage.collection)
        || before
            .fields
            .iter()
            .any(|field| core_reference(&field.extension_field))
        || after
            .fields
            .iter()
            .any(|field| core_reference(&field.extension_field))
    {
        return Err(permission_impact_invalid());
    }
    let assessment = classify_menu_impact(published, draft);
    let before_by_name: BTreeMap<&str, &MenuField> = before
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field))
        .collect();
    let after_by_name: BTreeMap<&str, &MenuField> = after
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field))
        .collect();
    let mut names: BTreeSet<&str> = BTreeSet::new();
    names.extend(before_by_name.keys());
    names.extend(after_by_name.keys());
    let mut affected_fields: Vec<FieldPermissionImpact> = Vec::new();
    let mut denied_by_change: Vec<PermissionAccessChange> = Vec::new();
    let mut gained_by_change: Vec<PermissionAccessChange> = Vec::new();
    for name in names {
        let before_field = before_by_name.get(name).copied();
        let after_field = after_by_name.get(name).copied();
        let sensitive = [before_field, after_field]
            .into_iter()
            .flatten()
            .any(|field| field.kind == MenuFieldKind::Money);
        let mut impact = FieldPermissionImpact {
            name: name.to_owned(),
            sensitive,
            added: before_field.is_none(),
            removed: after_field.is_none(),
            ..FieldPermissionImpact::default()
        };
        for (action, before_tags, after_tags, lost_slot, gained_slot) in [
            (
                FieldAccessAction::Read,
                before_field.map(|field| audience_set(&field.read_audience)),
                after_field.map(|field| audience_set(&field.read_audience)),
                &mut impact.read_lost,
                &mut impact.read_gained,
            ),
            (
                FieldAccessAction::Write,
                before_field.map(|field| audience_set(&field.audience)),
                after_field.map(|field| audience_set(&field.audience)),
                &mut impact.write_lost,
                &mut impact.write_gained,
            ),
            (
                FieldAccessAction::Export,
                before_field.map(|field| audience_set(&field.export_audience)),
                after_field.map(|field| audience_set(&field.export_audience)),
                &mut impact.export_lost,
                &mut impact.export_gained,
            ),
        ] {
            let empty: BTreeSet<String> = BTreeSet::new();
            let before_set = before_tags.as_ref().unwrap_or(&empty);
            let after_set = after_tags.as_ref().unwrap_or(&empty);
            let lost: BTreeSet<String> = before_set.difference(after_set).cloned().collect();
            let gained: BTreeSet<String> = after_set.difference(before_set).cloned().collect();
            *lost_slot = lost.iter().cloned().collect();
            *gained_slot = gained.iter().cloned().collect();
            if !lost.is_empty() {
                denied_by_change.push(access_change(name, action, sensitive, &lost));
            }
            if !gained.is_empty() {
                gained_by_change.push(access_change(name, action, sensitive, &gained));
            }
        }
        let changed = impact.added
            || impact.removed
            || !impact.read_lost.is_empty()
            || !impact.read_gained.is_empty()
            || !impact.write_lost.is_empty()
            || !impact.write_gained.is_empty()
            || !impact.export_lost.is_empty()
            || !impact.export_gained.is_empty();
        if changed {
            affected_fields.push(impact);
        }
    }
    Ok(PermissionImpact {
        menu_id: assessment.menu_id.clone(),
        company_id: assessment.company_id.clone(),
        assessment,
        affected_fields,
        denied_by_change,
        gained_by_change,
        affected_records: 0,
        records_examined: 0,
    })
}

fn push(reasons: &mut Vec<MenuImpactReason>, reason: MenuImpactReason) {
    if !reasons.contains(&reason) {
        reasons.push(reason);
    }
}

fn blank(value: &str) -> bool {
    value.trim().is_empty()
}

fn malformed(definition: &MenuDefinition) -> bool {
    if blank(&definition.id)
        || blank(&definition.company_id)
        || blank(&definition.title)
        || blank(&definition.storage.collection)
        || definition.version < 1
        || definition.fields.is_empty()
    {
        return true;
    }
    let mut names: BTreeSet<&str> = BTreeSet::new();
    let mut bindings: BTreeSet<&str> = BTreeSet::new();
    for field in &definition.fields {
        if blank(&field.name) || blank(&field.label) || blank(&field.extension_field) {
            return true;
        }
        if !names.insert(field.name.as_str()) || !bindings.insert(field.extension_field.as_str()) {
            return true;
        }
        for tags in [
            &field.audience,
            &field.read_audience,
            &field.export_audience,
        ] {
            let mut audience: BTreeSet<&str> = BTreeSet::new();
            for tag in tags {
                if blank(tag) || !audience.insert(tag.as_str()) {
                    return true;
                }
            }
        }
    }
    false
}

pub fn classify_menu_impact(
    published: &MenuDefinition,
    draft: &MenuDefinition,
) -> MenuImpactAssessment {
    let hash = draft.content_hash();
    let mut published = published.clone();
    published.materialize_audiences();
    let mut draft = draft.clone();
    draft.materialize_audiences();
    let published = &published;
    let draft = &draft;
    let mut reasons: Vec<MenuImpactReason> = Vec::new();
    if published.id != draft.id {
        push(&mut reasons, MenuImpactReason::MenuMismatch);
    }
    if published.company_id != draft.company_id {
        push(&mut reasons, MenuImpactReason::CompanyMismatch);
    }
    if malformed(published) || malformed(draft) {
        push(&mut reasons, MenuImpactReason::MalformedDefinition);
    }
    if core_reference(&draft.storage.collection) {
        push(&mut reasons, MenuImpactReason::CoreStorageBinding);
    }
    if draft
        .fields
        .iter()
        .any(|field| core_reference(&field.extension_field))
    {
        push(&mut reasons, MenuImpactReason::CoreFieldBinding);
    }
    if core_reference(&published.storage.collection)
        || published
            .fields
            .iter()
            .any(|field| core_reference(&field.extension_field))
    {
        push(&mut reasons, MenuImpactReason::MalformedDefinition);
    }
    let content_same = published.id == draft.id
        && published.company_id == draft.company_id
        && published.title == draft.title
        && published.storage.collection == draft.storage.collection
        && published.fields == draft.fields;
    let fully_same = content_same && published.version == draft.version;
    if !fully_same && draft.version <= published.version {
        push(&mut reasons, MenuImpactReason::VersionNotAdvancing);
    }
    if published.title != draft.title {
        push(&mut reasons, MenuImpactReason::TitleChanged);
    }
    if published.storage.collection != draft.storage.collection
        && !core_reference(&draft.storage.collection)
        && !core_reference(&published.storage.collection)
    {
        push(&mut reasons, MenuImpactReason::StorageChanged);
    }
    let mut published_by_name: BTreeMap<&str, &super::supplementary_menu::MenuField> =
        BTreeMap::new();
    for field in &published.fields {
        published_by_name.entry(field.name.as_str()).or_insert(field);
    }
    let mut draft_by_name: BTreeMap<&str, &super::supplementary_menu::MenuField> = BTreeMap::new();
    for field in &draft.fields {
        draft_by_name.entry(field.name.as_str()).or_insert(field);
    }
    for name in published_by_name.keys() {
        if !draft_by_name.contains_key(name) {
            push(&mut reasons, MenuImpactReason::FieldRemoved);
        }
    }
    for name in draft_by_name.keys() {
        if !published_by_name.contains_key(name) {
            push(&mut reasons, MenuImpactReason::FieldAdded);
        }
    }
    for (name, before) in &published_by_name {
        let Some(after) = draft_by_name.get(name) else {
            continue;
        };
        if before.label != after.label {
            push(&mut reasons, MenuImpactReason::FieldLabelChanged);
        }
        if before.kind != after.kind {
            push(&mut reasons, MenuImpactReason::FieldKindChanged);
            if (before.kind == MenuFieldKind::Money) != (after.kind == MenuFieldKind::Money) {
                push(&mut reasons, MenuImpactReason::MoneyFieldChanged);
            }
        }
        if before.required != after.required {
            push(&mut reasons, MenuImpactReason::FieldRequiredChanged);
        }
        if before.validation != after.validation {
            push(&mut reasons, MenuImpactReason::FieldValidationChanged);
        }
        if before.default != after.default {
            push(&mut reasons, MenuImpactReason::FieldDefaultChanged);
        }
        if before.extension_field != after.extension_field
            && !core_reference(&after.extension_field)
            && !core_reference(&before.extension_field)
        {
            push(&mut reasons, MenuImpactReason::FieldBindingChanged);
        }
        for (before_tags, after_tags) in [
            (&before.audience, &after.audience),
            (&before.read_audience, &after.read_audience),
            (&before.export_audience, &after.export_audience),
        ] {
            let before_audience: BTreeSet<&str> =
                before_tags.iter().map(String::as_str).collect();
            let after_audience: BTreeSet<&str> = after_tags.iter().map(String::as_str).collect();
            if before_audience.is_empty() && !after_audience.is_empty() {
                push(&mut reasons, MenuImpactReason::AudienceNarrowed);
            } else if !before_audience.is_empty() && after_audience.is_empty() {
                push(&mut reasons, MenuImpactReason::AudienceWidened);
                push(&mut reasons, MenuImpactReason::AudienceWidenedToUniversal);
            } else {
                let added = after_audience.difference(&before_audience).next().is_some();
                let removed = before_audience.difference(&after_audience).next().is_some();
                if added {
                    push(&mut reasons, MenuImpactReason::AudienceWidened);
                }
                if removed {
                    push(&mut reasons, MenuImpactReason::AudienceNarrowed);
                }
            }
        }
    }
    let before_names: Vec<&str> = published.fields.iter().map(|field| field.name.as_str()).collect();
    let after_names: Vec<&str> = draft.fields.iter().map(|field| field.name.as_str()).collect();
    let same_name_set = before_names.len() == after_names.len()
        && before_names
            .iter()
            .all(|name| after_names.contains(name));
    if same_name_set && before_names != after_names {
        push(&mut reasons, MenuImpactReason::FieldOrderChanged);
    }
    if reasons.is_empty() {
        push(&mut reasons, MenuImpactReason::NoChange);
    }
    MenuImpactAssessment {
        menu_id: draft.id.clone(),
        company_id: draft.company_id.clone(),
        published_version: published.version,
        draft_version: draft.version,
        impact: MenuImpact::from_reasons(reasons),
        content_hash: hash,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::supplementary_menu::{
        MenuDefinitionState, MenuField, MenuFieldRule, MenuStorageBinding,
    };
    use serde_json::json;

    fn published() -> MenuDefinition {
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
                MenuField {
                    name: "note".to_owned(),
                    label: "Note".to_owned(),
                    kind: MenuFieldKind::Text,
                    required: true,
                    validation: Some(MenuFieldRule {
                        min_length: Some(1),
                        max_length: Some(200),
                        min_value: None,
                        max_value: None,
                    }),
                    default: None,
                    audience: vec!["managers".to_owned()],
                    read_audience: Vec::new(),
                    export_audience: Vec::new(),
                    extension_field: "shift.note".to_owned(),
                },
                MenuField {
                    name: "hours".to_owned(),
                    label: "Hours".to_owned(),
                    kind: MenuFieldKind::Number,
                    required: false,
                    validation: None,
                    default: None,
                    audience: Vec::new(),
                    read_audience: Vec::new(),
                    export_audience: Vec::new(),
                    extension_field: "shift.hours".to_owned(),
                },
                MenuField {
                    name: "amount".to_owned(),
                    label: "Amount".to_owned(),
                    kind: MenuFieldKind::Money,
                    required: false,
                    validation: None,
                    default: None,
                    audience: Vec::new(),
                    read_audience: Vec::new(),
                    export_audience: Vec::new(),
                    extension_field: "shift.amount".to_owned(),
                },
                MenuField {
                    name: "reviewed".to_owned(),
                    label: "Reviewed".to_owned(),
                    kind: MenuFieldKind::Boolean,
                    required: false,
                    validation: None,
                    default: Some(json!(false)),
                    audience: Vec::new(),
                    read_audience: Vec::new(),
                    export_audience: Vec::new(),
                    extension_field: "shift.reviewed".to_owned(),
                },
            ],
        }
    }

    fn draft() -> MenuDefinition {
        let mut definition = published();
        definition.state = MenuDefinitionState::Draft;
        definition.version = 2;
        definition
    }

    fn classify(draft: &MenuDefinition) -> MenuImpactAssessment {
        classify_menu_impact(&published(), draft)
    }

    #[test]
    fn menu_impact_identical_definitions_are_low_no_change() {
        let mut same = published();
        same.state = MenuDefinitionState::Draft;
        let assessment = classify(&same);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Low);
        assert_eq!(assessment.impact.reasons, vec![MenuImpactReason::NoChange]);
    }

    #[test]
    fn menu_impact_version_bump_only_is_low_no_change() {
        let assessment = classify(&draft());
        assert_eq!(assessment.impact.level, MenuImpactLevel::Low);
        assert_eq!(assessment.impact.reasons, vec![MenuImpactReason::NoChange]);
        assert_eq!(assessment.published_version, 1);
        assert_eq!(assessment.draft_version, 2);
        assert_eq!(assessment.menu_id, "menu-shift-record");
        assert_eq!(assessment.company_id, "company");
    }

    #[test]
    fn menu_impact_presentation_changes_are_low() {
        let mut changed = draft();
        changed.title = "Shift notes".to_owned();
        changed.fields[0].label = "Shift note".to_owned();
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Low);
        assert!(assessment.impact.contains(MenuImpactReason::TitleChanged));
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldLabelChanged));
    }

    #[test]
    fn menu_impact_field_reorder_is_low_layout() {
        let mut changed = draft();
        changed.fields.swap(0, 1);
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Low);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldOrderChanged));
    }

    #[test]
    fn menu_impact_new_field_is_medium() {
        let mut changed = draft();
        changed.fields.push(MenuField {
            name: "extra".to_owned(),
            label: "Extra".to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: "shift.extra".to_owned(),
        });
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Medium);
        assert!(assessment.impact.contains(MenuImpactReason::FieldAdded));
    }

    #[test]
    fn menu_impact_wider_audience_is_medium() {
        let mut changed = draft();
        changed.fields[0].audience = vec!["managers".to_owned(), "auditors".to_owned()];
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Medium);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceWidened));
        assert!(!assessment
            .impact
            .contains(MenuImpactReason::AudienceNarrowed));
        assert!(!assessment
            .impact
            .contains(MenuImpactReason::AudienceWidenedToUniversal));
    }

    #[test]
    fn menu_impact_core_bindings_are_high() {
        let mut storage = draft();
        storage.storage.collection = "core_shift_records".to_owned();
        let assessment = classify(&storage);
        assert_eq!(assessment.impact.level, MenuImpactLevel::High);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::CoreStorageBinding));
        let mut binding = draft();
        binding.fields[0].extension_field = "core.shift.note".to_owned();
        let assessment = classify(&binding);
        assert_eq!(assessment.impact.level, MenuImpactLevel::High);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::CoreFieldBinding));
    }

    #[test]
    fn menu_impact_field_removal_is_unknown() {
        let mut changed = draft();
        changed.fields.retain(|field| field.name != "hours");
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment.impact.contains(MenuImpactReason::FieldRemoved));
    }

    #[test]
    fn menu_impact_field_rename_is_unknown() {
        let mut changed = draft();
        changed.fields[0].name = "memo".to_owned();
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment.impact.contains(MenuImpactReason::FieldRemoved));
        assert!(assessment.impact.contains(MenuImpactReason::FieldAdded));
    }

    #[test]
    fn menu_impact_kind_change_is_unknown() {
        let mut changed = draft();
        changed.fields[1].kind = MenuFieldKind::Text;
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldKindChanged));
        assert!(!assessment
            .impact
            .contains(MenuImpactReason::MoneyFieldChanged));
    }

    #[test]
    fn menu_impact_money_kind_change_is_unknown() {
        let mut changed = draft();
        changed.fields[2].kind = MenuFieldKind::Number;
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldKindChanged));
        assert!(assessment
            .impact
            .contains(MenuImpactReason::MoneyFieldChanged));
        let mut to_money = draft();
        to_money.fields[1].kind = MenuFieldKind::Money;
        let assessment = classify(&to_money);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::MoneyFieldChanged));
    }

    #[test]
    fn menu_impact_required_change_is_unknown() {
        let mut changed = draft();
        changed.fields[0].required = false;
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldRequiredChanged));
        let mut tightened = draft();
        tightened.fields[1].required = true;
        let assessment = classify(&tightened);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldRequiredChanged));
    }

    #[test]
    fn menu_impact_validation_change_is_unknown() {
        let mut changed = draft();
        changed.fields[0].validation = Some(MenuFieldRule {
            min_length: Some(1),
            max_length: Some(100),
            min_value: None,
            max_value: None,
        });
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldValidationChanged));
        let mut loosened = draft();
        loosened.fields[0].validation = None;
        let assessment = classify(&loosened);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldValidationChanged));
    }

    #[test]
    fn menu_impact_default_change_is_unknown() {
        let mut changed = draft();
        changed.fields[3].default = Some(json!(true));
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldDefaultChanged));
        let mut added = draft();
        added.fields[1].default = Some(json!(0));
        let assessment = classify(&added);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldDefaultChanged));
    }

    #[test]
    fn menu_impact_binding_change_is_unknown() {
        let mut changed = draft();
        changed.fields[1].extension_field = "shift.other_hours".to_owned();
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldBindingChanged));
    }

    #[test]
    fn menu_impact_storage_change_is_unknown() {
        let mut changed = draft();
        changed.storage.collection = "ext_shift_notes".to_owned();
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment.impact.contains(MenuImpactReason::StorageChanged));
    }

    #[test]
    fn menu_impact_audience_narrowed_is_unknown() {
        let mut base = published();
        base.fields[0].audience = vec!["managers".to_owned(), "auditors".to_owned()];
        let mut subset = draft();
        subset.fields[0].audience = vec!["managers".to_owned()];
        let assessment = classify_menu_impact(&base, &subset);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceNarrowed));
        assert!(!assessment
            .impact
            .contains(MenuImpactReason::AudienceWidened));
        let mut swapped = draft();
        swapped.fields[0].audience = vec!["auditors".to_owned()];
        let assessment = classify(&swapped);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceWidened));
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceNarrowed));
    }

    #[test]
    fn menu_impact_universal_to_named_is_unknown_narrowed() {
        let mut changed = draft();
        changed.fields[1].audience = vec!["managers".to_owned()];
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceNarrowed));
        assert!(!assessment
            .impact
            .contains(MenuImpactReason::AudienceWidened));
        assert!(!assessment
            .impact
            .contains(MenuImpactReason::AudienceWidenedToUniversal));
    }

    #[test]
    fn menu_impact_read_and_export_narrowing_is_unknown() {
        let mut changed = draft();
        changed.fields[1].read_audience = vec!["auditors".to_owned()];
        changed.fields[1].export_audience = vec!["directors".to_owned()];
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceNarrowed));
        let mut widened = published();
        widened.fields[0].read_audience = vec!["auditors".to_owned()];
        let mut draft_wide = draft();
        draft_wide.fields[0].read_audience = vec!["auditors".to_owned(), "directors".to_owned()];
        let assessment = classify_menu_impact(&widened, &draft_wide);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceWidened));
    }

    #[test]
    fn menu_impact_named_to_universal_is_unknown_widened() {
        let mut changed = draft();
        changed.fields[0].audience = Vec::new();
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceWidened));
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceWidenedToUniversal));
        assert!(!assessment
            .impact
            .contains(MenuImpactReason::AudienceNarrowed));
        assert_eq!(
            MenuImpactReason::AudienceWidenedToUniversal.as_str(),
            "audience-widened-to-universal"
        );
        assert_eq!(
            MenuImpactReason::AudienceWidenedToUniversal.level(),
            MenuImpactLevel::Unknown
        );
    }

    #[test]
    fn menu_impact_cross_menu_is_unknown() {
        let mut changed = draft();
        changed.id = "menu-other".to_owned();
        changed.title = "Other".to_owned();
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment.impact.contains(MenuImpactReason::MenuMismatch));
        assert!(assessment.impact.contains(MenuImpactReason::TitleChanged));
    }

    #[test]
    fn menu_impact_cross_company_is_unknown() {
        let mut changed = draft();
        changed.company_id = "company-two".to_owned();
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::CompanyMismatch));
    }

    #[test]
    fn menu_impact_version_not_advancing_is_unknown() {
        let mut same_version = draft();
        same_version.version = 1;
        same_version.fields[0].label = "Shift note".to_owned();
        let assessment = classify(&same_version);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::VersionNotAdvancing));
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldLabelChanged));
        let mut regressed = draft();
        regressed.version = 0;
        let assessment = classify(&regressed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::VersionNotAdvancing));
    }

    #[test]
    fn menu_impact_malformed_inputs_are_unknown() {
        let mut duplicate_name = draft();
        let extra = duplicate_name.fields[0].clone();
        duplicate_name.fields.push(extra);
        let assessment = classify(&duplicate_name);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::MalformedDefinition));
        let mut duplicate_binding = draft();
        duplicate_binding.fields[1].extension_field = "shift.note".to_owned();
        let assessment = classify(&duplicate_binding);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::MalformedDefinition));
        let mut empty_fields = draft();
        empty_fields.fields.clear();
        let assessment = classify(&empty_fields);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::MalformedDefinition));
        let mut duplicate_audience = draft();
        duplicate_audience.fields[0].audience =
            vec!["managers".to_owned(), "managers".to_owned()];
        let assessment = classify(&duplicate_audience);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::MalformedDefinition));
        let mut blank_title = draft();
        blank_title.title = " ".to_owned();
        let assessment = classify(&blank_title);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::MalformedDefinition));
    }

    #[test]
    fn menu_impact_mixed_low_and_medium_is_medium() {
        let mut changed = draft();
        changed.fields[0].label = "Shift note".to_owned();
        changed.fields.push(MenuField {
            name: "extra".to_owned(),
            label: "Extra".to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: "shift.extra".to_owned(),
        });
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Medium);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldLabelChanged));
        assert!(assessment.impact.contains(MenuImpactReason::FieldAdded));
    }

    #[test]
    fn menu_impact_unknown_dominates_medium() {
        let mut changed = draft();
        changed.fields.retain(|field| field.name != "hours");
        changed.fields.push(MenuField {
            name: "extra".to_owned(),
            label: "Extra".to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: "shift.extra".to_owned(),
        });
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment.impact.contains(MenuImpactReason::FieldRemoved));
        assert!(assessment.impact.contains(MenuImpactReason::FieldAdded));
    }

    #[test]
    fn menu_impact_high_dominates_other_changes() {
        let mut changed = draft();
        changed.title = "Shift notes".to_owned();
        changed.storage.collection = "core_shift_records".to_owned();
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::High);
        assert!(assessment.impact.contains(MenuImpactReason::TitleChanged));
        assert!(assessment
            .impact
            .contains(MenuImpactReason::CoreStorageBinding));
    }

    #[test]
    fn menu_impact_decision_record_carries_contract_facts() {
        let assessment = classify(&draft());
        let record = assessment.decide(
            MenuHumanDecision::Pending,
            Some("editor-1".to_owned()),
            1,
        );
        assert_eq!(record.decision, MenuHumanDecision::Pending);
        assert_eq!(record.actor_id.as_deref(), Some("editor-1"));
        assert_eq!(record.version_in_use, 1);
        assert_eq!(record.assessment.published_version, 1);
        assert_eq!(record.assessment.draft_version, 2);
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Low);
        let reviewed = classify(&draft()).decide(
            MenuHumanDecision::SentForReview,
            None,
            1,
        );
        assert_eq!(reviewed.decision, MenuHumanDecision::SentForReview);
        assert_eq!(reviewed.actor_id, None);
    }

    #[test]
    fn menu_impact_labels_are_stable() {
        assert_eq!(MenuImpactLevel::Low.as_str(), "low");
        assert_eq!(MenuImpactLevel::Medium.as_str(), "medium");
        assert_eq!(MenuImpactLevel::High.as_str(), "high");
        assert_eq!(MenuImpactLevel::Unknown.as_str(), "unknown");
        assert_eq!(MenuImpactReason::NoChange.as_str(), "no-change");
        assert_eq!(MenuImpactReason::FieldAdded.as_str(), "field-added");
        assert_eq!(
            MenuImpactReason::CoreStorageBinding.as_str(),
            "core-storage-binding"
        );
        assert_eq!(
            MenuImpactReason::MalformedDefinition.as_str(),
            "malformed-definition"
        );
        assert_eq!(MenuHumanDecision::Pending.as_str(), "pending");
        assert_eq!(
            MenuHumanDecision::PublishApproved.as_str(),
            "publish-approved"
        );
        assert_eq!(MenuHumanDecision::PublishDenied.as_str(), "publish-denied");
        assert_eq!(
            MenuHumanDecision::SentForReview.as_str(),
            "sent-for-review"
        );
        assert_eq!(MenuImpactReason::NoChange.level(), MenuImpactLevel::Low);
        assert_eq!(
            MenuImpactReason::FieldAdded.level(),
            MenuImpactLevel::Medium
        );
        assert_eq!(
            MenuImpactReason::CoreFieldBinding.level(),
            MenuImpactLevel::High
        );
        assert_eq!(
            MenuImpactReason::FieldRemoved.level(),
            MenuImpactLevel::Unknown
        );
    }

    #[test]
    fn menu_impact_assessment_binds_exact_draft_content() {
        let mut approved = draft();
        approved.title = "Shift notes".to_owned();
        let found = classify(&approved);
        assert_eq!(found.content_hash, approved.content_hash());
        let mut substituted = draft();
        substituted.title = "Other notes".to_owned();
        let other = classify(&substituted);
        assert_eq!(found.impact, other.impact);
        assert_eq!(found.published_version, other.published_version);
        assert_eq!(found.draft_version, other.draft_version);
        assert_ne!(found.content_hash, other.content_hash);
        assert_ne!(found, other);
    }

    #[test]
    fn menu_impact_role_expansion_across_fields_is_unknown() {
        let mut changed = draft();
        changed.fields[0].audience = Vec::new();
        changed.fields[1].audience = vec!["auditors".to_owned()];
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment.impact.contains(MenuImpactReason::AudienceWidened));
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceWidenedToUniversal));
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceNarrowed));
        let mut partial_and_narrowed = draft();
        partial_and_narrowed.fields[0].audience =
            vec!["managers".to_owned(), "auditors".to_owned()];
        partial_and_narrowed.fields[2].audience = vec!["auditors".to_owned()];
        let assessment = classify(&partial_and_narrowed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment.impact.contains(MenuImpactReason::AudienceWidened));
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceNarrowed));
        assert!(!assessment
            .impact
            .contains(MenuImpactReason::AudienceWidenedToUniversal));
    }

    #[test]
    fn menu_impact_audience_reorder_only_is_no_change() {
        let mut base = published();
        base.fields[0].audience = vec!["managers".to_owned(), "auditors".to_owned()];
        let mut reordered = draft();
        reordered.fields[0].audience = vec!["auditors".to_owned(), "managers".to_owned()];
        let assessment = classify_menu_impact(&base, &reordered);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Low);
        assert_eq!(assessment.impact.reasons, vec![MenuImpactReason::NoChange]);
    }

    #[test]
    fn menu_impact_named_to_universal_with_cosmetic_change_stays_unknown() {
        let mut changed = draft();
        changed.fields[0].label = "Shift note".to_owned();
        changed.fields[0].audience = Vec::new();
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::FieldLabelChanged));
        assert!(assessment
            .impact
            .contains(MenuImpactReason::AudienceWidenedToUniversal));
        assert!(!assessment
            .impact
            .contains(MenuImpactReason::AudienceNarrowed));
    }

    #[test]
    fn menu_impact_approval_preserves_role_expansion_assessment() {
        let mut widened = draft();
        widened.fields[0].audience = vec!["managers".to_owned(), "auditors".to_owned()];
        let found = classify(&widened);
        let expected = found.clone();
        let record = found.decide(
            MenuHumanDecision::PublishApproved,
            Some("reviewer-1".to_owned()),
            1,
        );
        assert_eq!(record.decision, MenuHumanDecision::PublishApproved);
        assert_eq!(record.actor_id.as_deref(), Some("reviewer-1"));
        assert_eq!(record.version_in_use, 1);
        assert_eq!(record.assessment, expected);
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Medium);
        let mut universal = draft();
        universal.fields[0].audience = Vec::new();
        let found = classify(&universal);
        let expected = found.clone();
        let record = found.decide(
            MenuHumanDecision::PublishApproved,
            Some("reviewer-1".to_owned()),
            1,
        );
        assert_eq!(record.assessment, expected);
        assert_eq!(record.assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(record
            .assessment
            .impact
            .contains(MenuImpactReason::AudienceWidenedToUniversal));
        let denied_expected = expected.clone();
        let denied = expected.decide(
            MenuHumanDecision::PublishDenied,
            Some("reviewer-1".to_owned()),
            1,
        );
        assert_eq!(denied.decision, MenuHumanDecision::PublishDenied);
        assert_eq!(denied.assessment, denied_expected);
    }

    #[test]
    fn permission_impact_narrowed_money_field_denies_sensitive_access() {
        let mut base = published();
        base.fields[2].audience = vec!["managers".to_owned()];
        base.fields[2].materialize_audiences();
        let mut changed = draft();
        changed.fields[2].audience = vec!["auditors".to_owned()];
        changed.fields[2].materialize_audiences();
        let impact = permission_impact(&base, &changed).unwrap();
        assert_eq!(impact.menu_id, "menu-shift-record");
        assert_eq!(impact.company_id, "company");
        assert_eq!(impact.affected_fields.len(), 1);
        let amount = &impact.affected_fields[0];
        assert_eq!(amount.name, "amount");
        assert!(amount.sensitive);
        assert!(!amount.added);
        assert!(!amount.removed);
        assert_eq!(amount.write_lost, vec!["managers".to_owned()]);
        assert_eq!(amount.write_gained, vec!["auditors".to_owned()]);
        assert_eq!(amount.read_lost, vec!["managers".to_owned()]);
        assert!(impact.denied_by_change.iter().any(|change| {
            change.field == "amount"
                && change.action == FieldAccessAction::Write
                && change.sensitive
                && change.tags == vec!["managers".to_owned()]
        }));
        assert!(impact.gained_by_change.iter().any(|change| {
            change.field == "amount"
                && change.action == FieldAccessAction::Write
                && change.tags == vec!["auditors".to_owned()]
        }));
        assert!(impact
            .assessment
            .impact
            .contains(MenuImpactReason::AudienceNarrowed));
        assert_eq!(impact.affected_records, 0);
        assert_eq!(impact.records_examined, 0);
    }

    #[test]
    fn permission_impact_title_only_edit_has_no_permission_change() {
        let mut changed = draft();
        changed.title = "Shift notes".to_owned();
        changed.fields[0].label = "Shift note".to_owned();
        let impact = permission_impact(&published(), &changed).unwrap();
        assert!(impact.affected_fields.is_empty());
        assert!(impact.denied_by_change.is_empty());
        assert!(impact.gained_by_change.is_empty());
        assert_eq!(impact.affected_records, 0);
        assert_eq!(impact.records_examined, 0);
        assert_eq!(impact.assessment.impact.level, MenuImpactLevel::Low);
        assert!(impact
            .assessment
            .impact
            .contains(MenuImpactReason::TitleChanged));
    }

    #[test]
    fn permission_impact_removed_universal_field_denies_everyone() {
        let mut changed = draft();
        changed.fields.retain(|field| field.name != "hours");
        let impact = permission_impact(&published(), &changed).unwrap();
        assert_eq!(impact.affected_fields.len(), 1);
        let hours = &impact.affected_fields[0];
        assert_eq!(hours.name, "hours");
        assert!(hours.removed);
        assert!(!hours.sensitive);
        assert_eq!(hours.write_lost, vec!["*".to_owned()]);
        assert!(impact.denied_by_change.iter().any(|change| {
            change.field == "hours"
                && change.action == FieldAccessAction::Write
                && change.tags == vec!["*".to_owned()]
        }));
        assert!(impact
            .assessment
            .impact
            .contains(MenuImpactReason::FieldRemoved));
    }

    #[test]
    fn permission_impact_added_field_gains_universal_access() {
        let mut changed = draft();
        changed.fields.push(MenuField {
            name: "extra".to_owned(),
            label: "Extra".to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: "shift.extra".to_owned(),
        });
        let impact = permission_impact(&published(), &changed).unwrap();
        assert_eq!(impact.affected_fields.len(), 1);
        let extra = &impact.affected_fields[0];
        assert_eq!(extra.name, "extra");
        assert!(extra.added);
        assert_eq!(extra.write_gained, vec!["*".to_owned()]);
        assert!(impact.denied_by_change.is_empty());
        assert!(impact
            .assessment
            .impact
            .contains(MenuImpactReason::FieldAdded));
    }

    #[test]
    fn permission_impact_invalid_targets_fail_closed() {
        let mut other_menu = draft();
        other_menu.id = "menu-other".to_owned();
        assert_eq!(
            permission_impact(&published(), &other_menu)
                .unwrap_err()
                .code,
            "MENU_PERMISSION_IMPACT_INVALID_TARGET"
        );
        let mut other_company = draft();
        other_company.company_id = "other-company".to_owned();
        assert!(permission_impact(&published(), &other_company).is_err());
        let mut empty = draft();
        empty.fields = Vec::new();
        assert!(permission_impact(&published(), &empty).is_err());
        let mut blank = draft();
        blank.id = "  ".to_owned();
        assert!(permission_impact(&published(), &blank).is_err());
    }

    #[test]
    fn menu_impact_duplicate_read_export_audience_tags_are_malformed() {
        let mut base = published();
        base.fields[0].read_audience = vec!["auditors".to_owned()];
        base.fields[0].export_audience = vec!["directors".to_owned()];
        let mut duplicated = draft();
        duplicated.fields[0].read_audience =
            vec!["auditors".to_owned(), "auditors".to_owned()];
        duplicated.fields[0].export_audience =
            vec!["directors".to_owned(), "directors".to_owned()];
        let assessment = classify_menu_impact(&base, &duplicated);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::MalformedDefinition));
    }

    #[test]
    fn menu_impact_blank_audience_tag_is_malformed() {
        let mut blank_read = draft();
        blank_read.fields[0].read_audience = vec![" ".to_owned()];
        let assessment = classify(&blank_read);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::MalformedDefinition));
        let mut blank_write = draft();
        blank_write.fields[0].audience = vec!["managers".to_owned(), " ".to_owned()];
        let assessment = classify(&blank_write);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::MalformedDefinition));
    }

    #[test]
    fn menu_impact_added_field_with_blank_binding_is_malformed() {
        let mut changed = draft();
        changed.fields.push(MenuField {
            name: "extra".to_owned(),
            label: "Extra".to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: " ".to_owned(),
        });
        let assessment = classify(&changed);
        assert_eq!(assessment.impact.level, MenuImpactLevel::Unknown);
        assert!(assessment
            .impact
            .contains(MenuImpactReason::MalformedDefinition));
    }

    #[test]
    fn permission_impact_core_binding_draft_fails_closed() {
        let mut core_storage = draft();
        core_storage.storage.collection = "core_shift_records".to_owned();
        assert_eq!(
            permission_impact(&published(), &core_storage)
                .unwrap_err()
                .code,
            "MENU_PERMISSION_IMPACT_INVALID_TARGET"
        );
        let mut core_field = draft();
        core_field.fields[0].extension_field = "core.shift.note".to_owned();
        assert_eq!(
            permission_impact(&published(), &core_field)
                .unwrap_err()
                .code,
            "MENU_PERMISSION_IMPACT_INVALID_TARGET"
        );
    }
}
