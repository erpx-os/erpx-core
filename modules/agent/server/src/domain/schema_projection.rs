use super::supplementary_menu::{MenuDefinition, MenuField, MenuFieldKind};
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(crate) const MAX_MENU_FIELDS: usize = 100;
pub(crate) const MAX_FIELD_NAME_LEN: usize = 64;

pub(crate) fn field_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_FIELD_NAME_LEN
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FieldAccess {
    pub locked: bool,
    pub readable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectedSchema {
    pub fields: Vec<MenuField>,
}

pub fn project_schema(
    definition: &MenuDefinition,
    access: &BTreeMap<String, FieldAccess>,
    money_read: bool,
) -> Result<ProjectedSchema, BusinessError> {
    let approved = definition
        .fields
        .iter()
        .map(|field| field.extension_field.clone())
        .collect();
    definition.validate(&approved)?;
    let fields = definition
        .fields
        .iter()
        .filter_map(|field| {
            let grant = access.get(&field.name)?;
            if grant.locked || !grant.readable {
                return None;
            }
            if field.kind == MenuFieldKind::Money && !money_read {
                return None;
            }
            Some(MenuField {
                name: field.name.clone(),
                label: field.label.clone(),
                kind: field.kind,
                required: field.required,
                validation: field.validation.clone(),
                default: None,
                audience: Vec::new(),
                extension_field: field.extension_field.clone(),
            })
        })
        .collect();
    Ok(ProjectedSchema { fields })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::supplementary_menu::{
        MenuDefinitionState, MenuFieldRule, MenuStorageBinding,
    };
    use serde_json::json;
    use std::collections::BTreeSet;

    fn field(name: &str, label: &str, kind: MenuFieldKind, extension_field: &str) -> MenuField {
        MenuField {
            name: name.to_owned(),
            label: label.to_owned(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            extension_field: extension_field.to_owned(),
        }
    }

    fn source() -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Draft,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                field("note", "Note", MenuFieldKind::Text, "shift.note"),
                field(
                    "locked_note",
                    "Locked Secret Label",
                    MenuFieldKind::Text,
                    "shift.locked",
                ),
                field(
                    "amount",
                    "Amount Label",
                    MenuFieldKind::Money,
                    "shift.amount",
                ),
                field("hours", "Hours", MenuFieldKind::Number, "shift.hours"),
            ],
        }
    }

    fn access() -> BTreeMap<String, FieldAccess> {
        BTreeMap::from([
            (
                "note".to_owned(),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            ),
            (
                "locked_note".to_owned(),
                FieldAccess {
                    locked: true,
                    readable: true,
                },
            ),
            (
                "amount".to_owned(),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            ),
            (
                "hours".to_owned(),
                FieldAccess {
                    locked: false,
                    readable: false,
                },
            ),
        ])
    }

    #[test]
    fn emits_only_the_readable_unlocked_field_without_money_permission() {
        let mut definition = source();
        definition.fields[0].default = Some(json!("copied production value"));
        definition.fields[0].audience = vec!["managers".to_owned()];
        definition.fields[0].validation = Some(MenuFieldRule {
            min_length: Some(1),
            max_length: Some(200),
            min_value: None,
            max_value: None,
        });
        let projected = project_schema(&definition, &access(), false).unwrap();
        assert_eq!(projected.fields.len(), 1);
        let note = &projected.fields[0];
        assert_eq!(note.name, "note");
        assert_eq!(note.label, "Note");
        assert_eq!(note.kind, MenuFieldKind::Text);
        assert_eq!(note.extension_field, "shift.note");
        assert!(note.default.is_none());
        assert!(note.audience.is_empty());
        assert!(note.validation.is_some());
        let payload = serde_json::to_string(&projected).unwrap();
        for forbidden in [
            "locked_note",
            "Locked Secret Label",
            "shift.locked",
            "amount",
            "Amount Label",
            "shift.amount",
            "hours",
            "shift.hours",
            "copied production value",
            "managers",
        ] {
            assert!(!payload.contains(forbidden), "{forbidden} in {payload}");
        }
    }

    #[test]
    fn emits_the_money_field_only_with_money_read_permission() {
        let projected = project_schema(&source(), &access(), true).unwrap();
        let names: Vec<&str> = projected
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        assert_eq!(names, ["note", "amount"]);
    }

    #[test]
    fn defaults_to_deny_for_missing_and_unreadable_grants() {
        let projected = project_schema(&source(), &BTreeMap::new(), true).unwrap();
        assert!(projected.fields.is_empty());
        let mut grants = access();
        grants.remove("note");
        let projected = project_schema(&source(), &grants, true).unwrap();
        assert!(projected.fields.iter().all(|field| field.name != "note"));
        assert!(projected.fields.iter().all(|field| field.name == "amount"));
    }

    #[test]
    fn rejects_malformed_definitions_and_core_bindings_without_leaking_field_facts() {
        let mut definition = source();
        definition.fields[1].label = "Production Secret Label".to_owned();
        definition.fields.push(field(
            "note",
            "Duplicate",
            MenuFieldKind::Text,
            "shift.hours",
        ));
        let error = project_schema(&definition, &access(), true).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_INVALID");
        assert!(!format!("{error:?}").contains("Production Secret Label"));

        let mut definition = source();
        definition.fields[0].extension_field = "core.shift.note".to_owned();
        let error = project_schema(&definition, &access(), true).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
        assert!(!format!("{error:?}").contains("core.shift.note"));

        let mut definition = source();
        definition.storage.collection = "core_shift_records".to_owned();
        assert_eq!(
            project_schema(&definition, &access(), true)
                .unwrap_err()
                .code,
            "MENU_DEFINITION_CORE_BINDING"
        );

        let mut definition = source();
        definition.version = 0;
        assert!(project_schema(&definition, &access(), true).is_err());
    }

    #[test]
    fn is_deterministic_and_preserves_source_order() {
        let mut grants = access();
        grants.insert(
            "hours".to_owned(),
            FieldAccess {
                locked: false,
                readable: true,
            },
        );
        let first = project_schema(&source(), &grants, true).unwrap();
        let second = project_schema(&source(), &grants, true).unwrap();
        assert_eq!(first, second);
        assert_eq!(
            serde_json::to_string(&first).unwrap(),
            serde_json::to_string(&second).unwrap()
        );
        let names: Vec<&str> = first
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        assert_eq!(names, ["note", "amount", "hours"]);
    }

    #[test]
    fn projected_fields_still_pass_definition_validation() {
        let projected = project_schema(&source(), &access(), true).unwrap();
        let mut definition = source();
        definition.fields = projected.fields;
        let approved: BTreeSet<String> = ["shift.note", "shift.amount"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        definition.validate(&approved).unwrap();
    }
}
