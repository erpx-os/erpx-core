use super::supplementary_menu::{
    ApprovedFields, MAX_FIELDS, MenuDefinition, MenuField, MenuFieldKind, MenuFieldRule,
};
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FieldAccess {
    pub locked: bool,
    pub readable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldValueType {
    String,
    Integer,
    Boolean,
}

impl FieldValueType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Integer => "integer",
            Self::Boolean => "boolean",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FieldTypeDescriptor {
    pub kind: MenuFieldKind,
    pub value_type: FieldValueType,
    pub money: bool,
    pub length_bounds: bool,
    pub value_bounds: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_length: Option<usize>,
}

pub(crate) const DATE_LENGTH: usize = 10;

pub fn field_type(kind: MenuFieldKind) -> FieldTypeDescriptor {
    match kind {
        MenuFieldKind::Text => FieldTypeDescriptor {
            kind,
            value_type: FieldValueType::String,
            money: false,
            length_bounds: true,
            value_bounds: false,
            fixed_length: None,
        },
        MenuFieldKind::Number => FieldTypeDescriptor {
            kind,
            value_type: FieldValueType::Integer,
            money: false,
            length_bounds: false,
            value_bounds: true,
            fixed_length: None,
        },
        MenuFieldKind::Money => FieldTypeDescriptor {
            kind,
            value_type: FieldValueType::Integer,
            money: true,
            length_bounds: false,
            value_bounds: true,
            fixed_length: None,
        },
        MenuFieldKind::Boolean => FieldTypeDescriptor {
            kind,
            value_type: FieldValueType::Boolean,
            money: false,
            length_bounds: false,
            value_bounds: false,
            fixed_length: None,
        },
        MenuFieldKind::Date => FieldTypeDescriptor {
            kind,
            value_type: FieldValueType::String,
            money: false,
            length_bounds: true,
            value_bounds: false,
            fixed_length: Some(DATE_LENGTH),
        },
    }
}

pub fn field_types() -> Vec<FieldTypeDescriptor> {
    [
        MenuFieldKind::Text,
        MenuFieldKind::Number,
        MenuFieldKind::Money,
        MenuFieldKind::Boolean,
        MenuFieldKind::Date,
    ]
    .into_iter()
    .map(field_type)
    .collect()
}

fn projected_validation(field: &MenuField) -> Option<MenuFieldRule> {
    let rule = field.validation.as_ref()?;
    let descriptor = field_type(field.kind);
    let mut min_length = if descriptor.length_bounds {
        rule.min_length
    } else {
        None
    };
    let mut max_length = if descriptor.length_bounds {
        rule.max_length
    } else {
        None
    };
    if field.kind == MenuFieldKind::Date {
        let fits = min_length.map_or(true, |min| min <= DATE_LENGTH as i64)
            && max_length.map_or(true, |max| max >= DATE_LENGTH as i64);
        if !fits {
            min_length = None;
            max_length = None;
        }
    }
    let projected = MenuFieldRule {
        min_length,
        max_length,
        min_value: if descriptor.value_bounds {
            rule.min_value
        } else {
            None
        },
        max_value: if descriptor.value_bounds {
            rule.max_value
        } else {
            None
        },
    };
    if projected.min_length.is_none()
        && projected.max_length.is_none()
        && projected.min_value.is_none()
        && projected.max_value.is_none()
    {
        return None;
    }
    Some(projected)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectedSchema {
    pub fields: Vec<MenuField>,
    #[serde(default)]
    pub field_types: Vec<FieldTypeDescriptor>,
}

impl<'de> Deserialize<'de> for ProjectedSchema {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Raw {
            fields: Vec<MenuField>,
            #[serde(default)]
            field_types: Option<Vec<FieldTypeDescriptor>>,
        }
        let raw = Raw::deserialize(deserializer)?;
        let schema_only = raw.fields.len() <= MAX_FIELDS
            && raw.fields.iter().all(|field| {
                field.label == field.name
                    && field.default.is_none()
                    && field.audience.is_empty()
                    && field.read_audience.is_empty()
                    && field.export_audience.is_empty()
            });
        let consistent = raw
            .field_types
            .as_ref()
            .is_none_or(|declared| declared == &present_descriptors(&raw.fields));
        if !schema_only || !consistent {
            return Err(D::Error::custom("Invalid projected schema."));
        }
        Ok(ProjectedSchema {
            fields: raw.fields,
            field_types: raw.field_types.unwrap_or_default(),
        })
    }
}

fn present_descriptors(fields: &[MenuField]) -> Vec<FieldTypeDescriptor> {
    let mut present: Vec<MenuFieldKind> = Vec::new();
    for field in fields {
        if !present.contains(&field.kind) {
            present.push(field.kind);
        }
    }
    field_types()
        .into_iter()
        .filter(|descriptor| present.contains(&descriptor.kind))
        .collect()
}

pub fn project_schema(
    definition: &MenuDefinition,
    approved: &ApprovedFields,
    access: &BTreeMap<String, FieldAccess>,
    money_read: bool,
) -> Result<ProjectedSchema, BusinessError> {
    definition.validate_approved(approved)?;
    let fields: Vec<MenuField> = definition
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
                label: field.name.clone(),
                kind: field.kind,
                required: field.required,
                validation: projected_validation(field),
                default: None,
                audience: Vec::new(),
                read_audience: Vec::new(),
                export_audience: Vec::new(),
                extension_field: field.extension_field.clone(),
            })
        })
        .collect();
    let field_types: Vec<FieldTypeDescriptor> = present_descriptors(&fields);
    Ok(ProjectedSchema {
        fields,
        field_types,
    })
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
            read_audience: Vec::new(),
            export_audience: Vec::new(),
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

    fn approved() -> ApprovedFields {
        ApprovedFields::new([
            "shift.note".to_owned(),
            "shift.locked".to_owned(),
            "shift.amount".to_owned(),
            "shift.hours".to_owned(),
            "shift.flag".to_owned(),
            "shift.starts_on".to_owned(),
        ])
    }

    #[test]
    fn emits_only_the_readable_unlocked_field_without_money_permission() {
        let mut definition = source();
        definition.fields[0].label = "Customer Visible Label".to_owned();
        definition.fields[0].default = Some(
            json!({"nested": ["copied production value", {"deep": "PRODUCTION-SECRET-918273", "count": 918273}]}),
        );
        definition.fields[0].audience = vec!["managers".to_owned()];
        definition.fields[0].validation = Some(MenuFieldRule {
            min_length: Some(1),
            max_length: Some(200),
            min_value: None,
            max_value: None,
        });
        let projected = project_schema(&definition, &approved(), &access(), false).unwrap();
        assert_eq!(projected.fields.len(), 1);
        let note = &projected.fields[0];
        assert_eq!(note.name, "note");
        assert_eq!(note.label, "note");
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
            "Customer Visible Label",
            "PRODUCTION-SECRET-918273",
            "918273",
            "managers",
        ] {
            assert!(!payload.contains(forbidden), "{forbidden} in {payload}");
        }
    }

    #[test]
    fn emits_the_money_field_only_with_money_read_permission() {
        let projected = project_schema(&source(), &approved(), &access(), true).unwrap();
        let names: Vec<&str> = projected
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        assert_eq!(names, ["note", "amount"]);
    }

    #[test]
    fn defaults_to_deny_for_missing_and_unreadable_grants() {
        let projected = project_schema(&source(), &approved(), &BTreeMap::new(), true).unwrap();
        assert!(projected.fields.is_empty());
        let mut grants = access();
        grants.remove("note");
        let projected = project_schema(&source(), &approved(), &grants, true).unwrap();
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
        let error = project_schema(&definition, &approved(), &access(), true).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_INVALID");
        assert!(!format!("{error:?}").contains("Production Secret Label"));

        let mut definition = source();
        definition.fields[0].extension_field = "core.shift.note".to_owned();
        let error = project_schema(&definition, &approved(), &access(), true).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
        assert!(!format!("{error:?}").contains("core.shift.note"));

        let mut definition = source();
        definition.storage.collection = "core_shift_records".to_owned();
        assert_eq!(
            project_schema(&definition, &approved(), &access(), true)
                .unwrap_err()
                .code,
            "MENU_DEFINITION_CORE_BINDING"
        );

        let mut definition = source();
        definition.version = 0;
        assert!(project_schema(&definition, &approved(), &access(), true).is_err());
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
        let first = project_schema(&source(), &approved(), &grants, true).unwrap();
        let second = project_schema(&source(), &approved(), &grants, true).unwrap();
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
        let projected = project_schema(&source(), &approved(), &access(), true).unwrap();
        let mut definition = source();
        definition.fields = projected.fields;
        let approved: BTreeSet<String> = ["shift.note", "shift.amount"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        definition.validate(&approved).unwrap();
    }

    #[test]
    fn catalog_describes_every_kind_by_value_type_and_bounds() {
        let catalog = field_types();
        let kinds: Vec<MenuFieldKind> = catalog.iter().map(|d| d.kind).collect();
        assert_eq!(
            kinds,
            [
                MenuFieldKind::Text,
                MenuFieldKind::Number,
                MenuFieldKind::Money,
                MenuFieldKind::Boolean,
                MenuFieldKind::Date,
            ]
        );
        assert_eq!(
            field_type(MenuFieldKind::Text).value_type,
            FieldValueType::String
        );
        assert_eq!(
            field_type(MenuFieldKind::Date).value_type,
            FieldValueType::String
        );
        assert_eq!(
            field_type(MenuFieldKind::Number).value_type,
            FieldValueType::Integer
        );
        assert_eq!(
            field_type(MenuFieldKind::Money).value_type,
            FieldValueType::Integer
        );
        assert_eq!(
            field_type(MenuFieldKind::Boolean).value_type,
            FieldValueType::Boolean
        );
        assert_eq!(
            field_type(MenuFieldKind::Text).value_type.as_str(),
            "string"
        );
        assert_eq!(
            field_type(MenuFieldKind::Money).value_type.as_str(),
            "integer"
        );
        assert_eq!(
            field_type(MenuFieldKind::Boolean).value_type.as_str(),
            "boolean"
        );
        assert!(field_type(MenuFieldKind::Money).money);
        assert!(!field_type(MenuFieldKind::Number).money);
        assert!(field_type(MenuFieldKind::Text).length_bounds);
        assert!(!field_type(MenuFieldKind::Text).value_bounds);
        assert!(field_type(MenuFieldKind::Money).value_bounds);
        assert!(!field_type(MenuFieldKind::Money).length_bounds);
        assert!(!field_type(MenuFieldKind::Boolean).length_bounds);
        assert!(!field_type(MenuFieldKind::Boolean).value_bounds);
        assert_eq!(field_type(MenuFieldKind::Date).fixed_length, Some(10));
        assert_eq!(field_type(MenuFieldKind::Text).fixed_length, None);
    }

    #[test]
    fn projected_field_types_cover_only_present_kinds_in_catalog_order() {
        let projected = project_schema(&source(), &approved(), &access(), true).unwrap();
        let kinds: Vec<MenuFieldKind> = projected.field_types.iter().map(|d| d.kind).collect();
        assert_eq!(kinds, [MenuFieldKind::Text, MenuFieldKind::Money]);
        let projected = project_schema(&source(), &approved(), &access(), false).unwrap();
        let kinds: Vec<MenuFieldKind> = projected.field_types.iter().map(|d| d.kind).collect();
        assert_eq!(kinds, [MenuFieldKind::Text]);
        let empty = project_schema(&source(), &approved(), &BTreeMap::new(), true).unwrap();
        assert!(empty.field_types.is_empty());
    }

    #[test]
    fn strips_bounds_that_do_not_apply_to_the_field_kind() {
        let mut definition = source();
        definition.fields[0].validation = Some(MenuFieldRule {
            min_length: Some(1),
            max_length: Some(9),
            min_value: Some(3),
            max_value: Some(4),
        });
        definition.fields[2].validation = Some(MenuFieldRule {
            min_length: Some(2),
            max_length: Some(8),
            min_value: Some(10),
            max_value: Some(20),
        });
        definition
            .fields
            .push(field("flag", "Flag", MenuFieldKind::Boolean, "shift.flag"));
        definition.fields[4].validation = Some(MenuFieldRule {
            min_length: Some(1),
            max_length: None,
            min_value: Some(1),
            max_value: Some(2),
        });
        definition.fields.push(field(
            "starts_on",
            "Starts On",
            MenuFieldKind::Date,
            "shift.starts_on",
        ));
        definition.fields[5].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: Some(5),
            min_value: None,
            max_value: None,
        });
        let mut grants = access();
        grants.insert(
            "flag".to_owned(),
            FieldAccess {
                locked: false,
                readable: true,
            },
        );
        grants.insert(
            "starts_on".to_owned(),
            FieldAccess {
                locked: false,
                readable: true,
            },
        );
        let projected = project_schema(&definition, &approved(), &grants, true).unwrap();
        let by_name: BTreeMap<&str, &MenuField> = projected
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f))
            .collect();
        let note = by_name["note"]
            .validation
            .as_ref()
            .expect("text length bounds kept");
        assert_eq!(note.min_length, Some(1));
        assert_eq!(note.max_length, Some(9));
        assert_eq!(note.min_value, None);
        assert_eq!(note.max_value, None);
        let amount = by_name["amount"]
            .validation
            .as_ref()
            .expect("money value bounds kept");
        assert_eq!(amount.min_length, None);
        assert_eq!(amount.max_length, None);
        assert_eq!(amount.min_value, Some(10));
        assert_eq!(amount.max_value, Some(20));
        assert!(by_name["flag"].validation.is_none());
        assert!(by_name["starts_on"].validation.is_none());
        let kinds: Vec<MenuFieldKind> = projected.field_types.iter().map(|d| d.kind).collect();
        assert_eq!(
            kinds,
            [
                MenuFieldKind::Text,
                MenuFieldKind::Money,
                MenuFieldKind::Boolean,
                MenuFieldKind::Date,
            ]
        );
    }

    #[test]
    fn wire_rejects_unknown_fields_variants_and_mixed_user_data() {
        assert!(
            serde_json::from_str::<FieldAccess>(r#"{"locked":false,"readable":true,"extra":1}"#)
                .is_err()
        );
        assert!(serde_json::from_str::<FieldAccess>(r#"{"locked":false}"#).is_err());
        assert!(serde_json::from_str::<FieldValueType>("\"text\"").is_err());
        assert_eq!(
            serde_json::from_str::<FieldValueType>("\"integer\"").unwrap(),
            FieldValueType::Integer
        );
        assert!(serde_json::from_str::<FieldTypeDescriptor>(
            r#"{"kind":"text","valueType":"string","money":false,"lengthBounds":true,"valueBounds":false,"fixedLength":null,"extra":1}"#
        )
        .is_err());
    }

    #[test]
    fn wire_projected_schema_must_be_schema_only_and_consistent() {
        let projected = project_schema(&source(), &approved(), &access(), true).unwrap();
        let wire = serde_json::to_string(&projected).unwrap();
        let round_trip: ProjectedSchema = serde_json::from_str(&wire).unwrap();
        assert_eq!(round_trip, projected);

        let mut value: serde_json::Value = serde_json::from_str(&wire).unwrap();
        value["surprise"] = json!(1);
        assert!(serde_json::from_value::<ProjectedSchema>(value).is_err());

        let mut value: serde_json::Value = serde_json::from_str(&wire).unwrap();
        value["fields"][0]["default"] = json!("copied production value");
        assert!(serde_json::from_value::<ProjectedSchema>(value).is_err());

        let mut value: serde_json::Value = serde_json::from_str(&wire).unwrap();
        value["fields"][0]["default"] =
            json!({"nested": ["copied production value", {"deep": 918273}]});
        assert!(serde_json::from_value::<ProjectedSchema>(value).is_err());

        let mut value: serde_json::Value = serde_json::from_str(&wire).unwrap();
        value["fields"][0]["label"] = json!("Customer Visible Label");
        assert!(serde_json::from_value::<ProjectedSchema>(value).is_err());

        let mut value: serde_json::Value = serde_json::from_str(&wire).unwrap();
        value["fields"][0]["audience"] = json!(["managers"]);
        assert!(serde_json::from_value::<ProjectedSchema>(value).is_err());

        let mut value: serde_json::Value = serde_json::from_str(&wire).unwrap();
        value["fields"][0]["readAudience"] = json!(["auditors"]);
        assert!(serde_json::from_value::<ProjectedSchema>(value).is_err());

        let mut value: serde_json::Value = serde_json::from_str(&wire).unwrap();
        value["fields"][0]["exportAudience"] = json!(["directors"]);
        assert!(serde_json::from_value::<ProjectedSchema>(value).is_err());

        let mut value: serde_json::Value = serde_json::from_str(&wire).unwrap();
        value["fields"][0]["surprise"] = json!(1);
        assert!(serde_json::from_value::<ProjectedSchema>(value).is_err());

        let mut value: serde_json::Value = serde_json::from_str(&wire).unwrap();
        value["fieldTypes"] = json!([]);
        assert!(serde_json::from_value::<ProjectedSchema>(value).is_err());

        let mut value: serde_json::Value = serde_json::from_str(&wire).unwrap();
        value.as_object_mut().unwrap().remove("fieldTypes");
        let legacy: ProjectedSchema = serde_json::from_value(value).unwrap();
        assert!(legacy.field_types.is_empty());
        assert_eq!(legacy.fields, projected.fields);
    }

    #[test]
    fn rejects_source_fields_outside_the_owner_registry() {
        let registry = ApprovedFields::new([
            "shift.note".to_owned(),
            "shift.locked".to_owned(),
            "shift.amount".to_owned(),
        ]);
        let error = project_schema(&source(), &registry, &access(), true).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
        assert!(!format!("{error:?}").contains("shift.hours"));
    }

    #[test]
    fn never_self_approves_core_segment_fields_even_if_registered() {
        let mut definition = source();
        definition.fields[0].extension_field = "shift.core.note".to_owned();
        let error = project_schema(&definition, &approved(), &access(), true).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
        let poisoned = ApprovedFields::new(["shift.core.note".to_owned()]);
        let error = project_schema(&definition, &poisoned, &access(), true).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_CORE_BINDING");
    }

    #[test]
    fn over_cap_registry_fails_closed_through_projection() {
        let fields: Vec<String> = (0..=100).map(|index| format!("shift.f{index}")).collect();
        let registry = ApprovedFields::new(fields);
        let error = project_schema(&source(), &registry, &access(), true).unwrap_err();
        assert_eq!(error.code, "MENU_DEFINITION_UNAPPROVED_FIELD");
    }
}
