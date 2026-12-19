use super::schema_projection::{DATE_LENGTH, MAX_MENU_FIELDS, field_name, field_type};
use super::supplementary_menu::{MenuField, MenuFieldKind, core_reference};
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const MAX_SYNTHETIC_ROWS: usize = 100;
pub(crate) const SYNTHETIC_ROW_ID_PREFIX: &str = "synthetic-";

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("MENU_SYNTHETIC_ROWS_INVALID", message)
}

fn core_binding() -> BusinessError {
    BusinessError::invalid(
        "MENU_SYNTHETIC_ROWS_CORE_BINDING",
        "Synthetic rows may be generated only for approved extension fields, never Core bindings.",
    )
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SyntheticRow {
    pub id: String,
    pub synthetic: bool,
    pub values: BTreeMap<String, Value>,
}

impl<'de> Deserialize<'de> for SyntheticRow {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Raw {
            id: String,
            synthetic: bool,
            values: BTreeMap<String, Value>,
        }
        let raw = Raw::deserialize(deserializer)?;
        let valid_id = raw
            .id
            .strip_prefix(SYNTHETIC_ROW_ID_PREFIX)
            .and_then(|numeric| numeric.parse::<usize>().ok())
            .is_some_and(|row| {
                (1..=MAX_SYNTHETIC_ROWS).contains(&row)
                    && format!("{SYNTHETIC_ROW_ID_PREFIX}{row:04}") == raw.id
            });
        let valid_values = !raw.values.is_empty()
            && raw.values.len() <= MAX_MENU_FIELDS
            && raw.values.iter().all(|(name, value)| {
                field_name(name) && (value.is_string() || value.is_i64() || value.is_boolean())
            });
        if !raw.synthetic || !valid_id || !valid_values {
            return Err(D::Error::custom("Invalid synthetic row."));
        }
        Ok(SyntheticRow {
            id: raw.id,
            synthetic: raw.synthetic,
            values: raw.values,
        })
    }
}

fn fit_text(value: String, field: &MenuField) -> String {
    let mut value = value;
    if let Some(rule) = &field.validation {
        if let Some(max) = rule.max_length {
            let max = max.max(0) as usize;
            if value.chars().count() > max {
                let mut fitted = String::with_capacity(max);
                for character in value.chars() {
                    if fitted.chars().count() >= max {
                        break;
                    }
                    fitted.push(character);
                }
                value = fitted;
            }
        }
        if let Some(min) = rule.min_length {
            let min = min.max(0) as usize;
            while value.chars().count() < min {
                value.push('x');
            }
        }
    }
    value
}

fn bounded_number(field: &MenuField, base: i64, step: i64, row: usize, count: usize) -> i64 {
    if let Some(rule) = &field.validation {
        if let (Some(floor), Some(cap)) = (rule.min_value, rule.max_value) {
            if count <= 1 || floor >= cap {
                return floor;
            }
            let span = cap.saturating_sub(floor);
            let stride = span / (count as i64 - 1);
            let stride = if stride == 0 { 1 } else { stride };
            return floor
                .saturating_add((row as i64 - 1).saturating_mul(stride))
                .min(cap);
        }
    }
    let mut candidate = base.saturating_add((row as i64 - 1).saturating_mul(step));
    if let Some(rule) = &field.validation {
        if let Some(floor) = rule.min_value {
            candidate = candidate.max(floor);
        }
        if let Some(cap) = rule.max_value {
            candidate = candidate.min(cap);
        }
    }
    candidate
}

fn value(field: &MenuField, row: usize, count: usize) -> Value {
    match field.kind {
        MenuFieldKind::Text => {
            Value::String(fit_text(format!("synthetic {} {row}", field.name), field))
        }
        MenuFieldKind::Date => Value::String(format!("2026-01-{:02}", (row - 1) % 28 + 1)),
        MenuFieldKind::Number => Value::from(bounded_number(field, 10, 7, row, count)),
        MenuFieldKind::Money => Value::from(bounded_number(field, 1250, 250, row, count)),
        MenuFieldKind::Boolean => Value::from(row % 2 == 1),
    }
}

pub fn synthetic_rows(
    fields: &[MenuField],
    count: usize,
) -> Result<Vec<SyntheticRow>, BusinessError> {
    if count > MAX_SYNTHETIC_ROWS {
        return Err(invalid("Provide at most 100 synthetic rows."));
    }
    if fields.is_empty() || fields.len() > MAX_MENU_FIELDS {
        return Err(invalid(
            "Provide between 1 and 100 fields for synthetic rows.",
        ));
    }
    let mut names: BTreeSet<&str> = BTreeSet::new();
    for field in fields {
        if field.default.is_some()
            || !field.audience.is_empty()
            || !field.read_audience.is_empty()
            || !field.export_audience.is_empty()
        {
            return Err(invalid(
                "Provide schema-only fields without user data for synthetic rows.",
            ));
        }
        if !field_name(&field.name) || !names.insert(field.name.as_str()) {
            return Err(invalid(
                "Provide unique snake_case fields for synthetic rows.",
            ));
        }
        if core_reference(&field.extension_field) {
            return Err(core_binding());
        }
        if let Some(rule) = &field.validation {
            let negative = [
                rule.min_length,
                rule.max_length,
                rule.min_value,
                rule.max_value,
            ]
            .into_iter()
            .flatten()
            .any(|value| value < 0);
            let inverted = rule
                .min_length
                .zip(rule.max_length)
                .is_some_and(|(min, max)| min > max)
                || rule
                    .min_value
                    .zip(rule.max_value)
                    .is_some_and(|(min, max)| min > max);
            if negative || inverted {
                return Err(invalid("Provide valid field bounds for synthetic rows."));
            }
            let descriptor = field_type(field.kind);
            let length = rule.min_length.is_some() || rule.max_length.is_some();
            let bounds = rule.min_value.is_some() || rule.max_value.is_some();
            if (length && !descriptor.length_bounds) || (bounds && !descriptor.value_bounds) {
                return Err(invalid(
                    "Provide bounds matching the field type for synthetic rows.",
                ));
            }
            if field.kind == MenuFieldKind::Date {
                let fits = rule
                    .min_length
                    .map_or(true, |min| min <= DATE_LENGTH as i64)
                    && rule
                        .max_length
                        .map_or(true, |max| max >= DATE_LENGTH as i64);
                if !fits {
                    return Err(invalid(
                        "Provide date length bounds that include the synthetic date.",
                    ));
                }
            }
        }
    }
    let mut rows = Vec::with_capacity(count);
    for row in 1..=count {
        rows.push(SyntheticRow {
            id: format!("{SYNTHETIC_ROW_ID_PREFIX}{row:04}"),
            synthetic: true,
            values: fields
                .iter()
                .map(|field| (field.name.clone(), value(field, row, count)))
                .collect(),
        });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::schema_projection::{FieldAccess, project_schema};
    use crate::domain::supplementary_menu::{
        MenuDefinition, MenuDefinitionState, MenuFieldRule, MenuStorageBinding,
    };
    use serde_json::json;

    fn field(name: &str, kind: MenuFieldKind, extension_field: &str) -> MenuField {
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
            extension_field: extension_field.to_owned(),
        }
    }

    fn fields() -> Vec<MenuField> {
        vec![
            field("note", MenuFieldKind::Text, "shift.note"),
            field("hours", MenuFieldKind::Number, "shift.hours"),
            field("amount", MenuFieldKind::Money, "shift.amount"),
            field("reviewed", MenuFieldKind::Boolean, "shift.reviewed"),
            field("starts_on", MenuFieldKind::Date, "shift.starts_on"),
        ]
    }

    #[test]
    fn generates_tagged_deterministic_rows_with_kind_shaped_values() {
        let rows = synthetic_rows(&fields(), 5).unwrap();
        assert_eq!(rows.len(), 5);
        for (index, row) in rows.iter().enumerate() {
            assert!(row.synthetic);
            assert_eq!(row.id, format!("synthetic-{:04}", index + 1));
            assert!(row.values["note"].is_string());
            assert!(row.values["hours"].is_i64());
            assert!(row.values["amount"].is_i64());
            assert!(row.values["reviewed"].is_boolean());
            assert_eq!(row.values["starts_on"].as_str().unwrap().len(), 10);
        }
        assert_eq!(rows[0].values["reviewed"], json!(true));
        assert_eq!(rows[1].values["reviewed"], json!(false));
        let again = synthetic_rows(&fields(), 5).unwrap();
        assert_eq!(rows, again);
        assert_eq!(
            serde_json::to_string(&rows).unwrap(),
            serde_json::to_string(&again).unwrap()
        );
    }

    #[test]
    fn never_copies_labels_or_planted_record_ids() {
        let mut planted = fields();
        planted[0].label = "PRODUCTION-SECRET-918273".to_owned();
        let rows = synthetic_rows(&planted, 3).unwrap();
        let payload = serde_json::to_string(&rows).unwrap();
        assert!(!payload.contains("PRODUCTION-SECRET-918273"), "{payload}");
        assert!(!payload.contains("shift.note"), "{payload}");
    }

    #[test]
    fn rejects_mixed_user_data_immediately() {
        let mut with_default = fields();
        with_default[0].default = Some(json!("PRODUCTION-SECRET-918273"));
        assert_eq!(
            synthetic_rows(&with_default, 1).unwrap_err().code,
            "MENU_SYNTHETIC_ROWS_INVALID"
        );
        let mut numeric_default = fields();
        numeric_default[1].default = Some(json!(918273));
        assert!(synthetic_rows(&numeric_default, 1).is_err());
        let mut with_audience = fields();
        with_audience[0].audience = vec!["managers".to_owned()];
        assert!(synthetic_rows(&with_audience, 1).is_err());
        let mut with_read_audience = fields();
        with_read_audience[0].read_audience = vec!["managers".to_owned()];
        assert_eq!(
            synthetic_rows(&with_read_audience, 1).unwrap_err().code,
            "MENU_SYNTHETIC_ROWS_INVALID"
        );
        let mut with_export_audience = fields();
        with_export_audience[0].export_audience = vec!["managers".to_owned()];
        assert!(synthetic_rows(&with_export_audience, 1).is_err());
    }

    #[test]
    fn respects_validation_bounds() {
        let mut bounded = fields();
        bounded[0].validation = Some(MenuFieldRule {
            min_length: Some(30),
            max_length: None,
            min_value: None,
            max_value: None,
        });
        bounded[1].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(5),
            max_value: Some(9),
        });
        bounded[2].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(1000),
            max_value: Some(2000),
        });
        bounded[4].validation = Some(MenuFieldRule {
            min_length: Some(5),
            max_length: Some(20),
            min_value: None,
            max_value: None,
        });
        let rows = synthetic_rows(&bounded, 4).unwrap();
        for row in &rows {
            assert!(row.values["note"].as_str().unwrap().len() >= 30);
            let hours = row.values["hours"].as_i64().unwrap();
            assert!((5..=9).contains(&hours), "{hours}");
            let amount = row.values["amount"].as_i64().unwrap();
            assert!((1000..=2000).contains(&amount), "{amount}");
            let starts_on = row.values["starts_on"].as_str().unwrap();
            assert_eq!(starts_on.len(), 10);
            assert!(starts_on.starts_with("2026-01-"));
        }
    }

    #[test]
    fn distributes_values_within_a_narrow_numeric_range() {
        let mut bounded = fields();
        bounded[1].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(5),
            max_value: Some(9),
        });
        let rows = synthetic_rows(&bounded, 3).unwrap();
        let hours: Vec<i64> = rows
            .iter()
            .map(|row| row.values["hours"].as_i64().unwrap())
            .collect();
        assert_eq!(hours, [5, 7, 9]);
    }

    #[test]
    fn rejects_bounds_that_do_not_apply_to_the_field_kind() {
        let mut text_value = fields();
        text_value[0].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(1),
            max_value: None,
        });
        assert_eq!(
            synthetic_rows(&text_value, 1).unwrap_err().code,
            "MENU_SYNTHETIC_ROWS_INVALID"
        );
        let mut money_length = fields();
        money_length[2].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: Some(5),
            min_value: None,
            max_value: None,
        });
        assert!(synthetic_rows(&money_length, 1).is_err());
        let mut boolean_bound = fields();
        boolean_bound[3].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(0),
            max_value: Some(1),
        });
        assert!(synthetic_rows(&boolean_bound, 1).is_err());
        let mut date_short = fields();
        date_short[4].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: Some(5),
            min_value: None,
            max_value: None,
        });
        assert!(synthetic_rows(&date_short, 1).is_err());
        let mut date_long = fields();
        date_long[4].validation = Some(MenuFieldRule {
            min_length: Some(11),
            max_length: None,
            min_value: None,
            max_value: None,
        });
        assert!(synthetic_rows(&date_long, 1).is_err());
        let mut date_value = fields();
        date_value[4].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(1),
            max_value: None,
        });
        assert!(synthetic_rows(&date_value, 1).is_err());
    }

    #[test]
    fn allows_zero_rows_and_rejects_malformed_input() {
        assert!(synthetic_rows(&fields(), 0).unwrap().is_empty());
        assert_eq!(
            synthetic_rows(&fields(), MAX_SYNTHETIC_ROWS + 1)
                .unwrap_err()
                .code,
            "MENU_SYNTHETIC_ROWS_INVALID"
        );
        assert!(synthetic_rows(&[], 1).is_err());
        let mut duplicate = fields();
        duplicate.push(field("note", MenuFieldKind::Text, "shift.other"));
        assert!(synthetic_rows(&duplicate, 1).is_err());
        let mut bad_name = fields();
        bad_name[0].name = "Bad Name".to_owned();
        assert!(synthetic_rows(&bad_name, 1).is_err());
        let mut inverted = fields();
        inverted[1].validation = Some(MenuFieldRule {
            min_length: None,
            max_length: None,
            min_value: Some(9),
            max_value: Some(5),
        });
        assert!(synthetic_rows(&inverted, 1).is_err());
        let mut negative = fields();
        negative[0].validation = Some(MenuFieldRule {
            min_length: Some(-1),
            max_length: None,
            min_value: None,
            max_value: None,
        });
        assert!(synthetic_rows(&negative, 1).is_err());
        let mut core = fields();
        core[0].extension_field = "core.shift.note".to_owned();
        assert_eq!(
            synthetic_rows(&core, 1).unwrap_err().code,
            "MENU_SYNTHETIC_ROWS_CORE_BINDING"
        );
    }

    #[test]
    fn rows_for_a_projected_schema_carry_only_permitted_fields() {
        let mut definition = MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Draft,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                field("note", MenuFieldKind::Text, "shift.note"),
                field("secret_note", MenuFieldKind::Text, "shift.secret"),
                field("amount", MenuFieldKind::Money, "shift.amount"),
            ],
        };
        definition.fields[1].label = "Secret Production Label".to_owned();
        let access = BTreeMap::from([
            (
                "note".to_owned(),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            ),
            (
                "secret_note".to_owned(),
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
        ]);
        let projected = project_schema(&definition, &access, false).unwrap();
        let rows = synthetic_rows(&projected.fields, 2).unwrap();
        let payload = serde_json::to_string(&rows).unwrap();
        assert!(payload.contains("note"));
        for forbidden in [
            "secret_note",
            "Secret Production Label",
            "shift.secret",
            "amount",
        ] {
            assert!(!payload.contains(forbidden), "{forbidden} in {payload}");
        }
        for row in &rows {
            assert!(row.synthetic);
            assert!(row.id.starts_with(SYNTHETIC_ROW_ID_PREFIX));
        }
    }

    #[test]
    fn wire_round_trips_generated_rows() {
        let rows = synthetic_rows(&fields(), 5).unwrap();
        let wire = serde_json::to_string(&rows).unwrap();
        let parsed: Vec<SyntheticRow> = serde_json::from_str(&wire).unwrap();
        assert_eq!(parsed, rows);
    }

    #[test]
    fn wire_rejects_real_unknown_and_untyped_rows() {
        let rejected = [
            r#"{"id":"real-0001","synthetic":false,"values":{"note":"x"}}"#,
            r#"{"id":"shift-0001","synthetic":true,"values":{"note":"x"}}"#,
            r#"{"id":"synthetic-1","synthetic":true,"values":{"note":"x"}}"#,
            r#"{"id":"synthetic-0000","synthetic":true,"values":{"note":"x"}}"#,
            r#"{"id":"synthetic-0101","synthetic":true,"values":{"note":"x"}}"#,
            r#"{"id":"synthetic-0001","synthetic":true,"values":{}}"#,
            r#"{"id":"synthetic-0001","synthetic":true,"values":{"Bad Key":"x"}}"#,
            r#"{"id":"synthetic-0001","synthetic":true,"values":{"note":null}}"#,
            r#"{"id":"synthetic-0001","synthetic":true,"values":{"note":1.5}}"#,
            r#"{"id":"synthetic-0001","synthetic":true,"values":{"note":[1]}}"#,
            r#"{"id":"synthetic-0001","synthetic":true,"values":{"note":{"a":1}}}"#,
            r#"{"id":"synthetic-0001","synthetic":true,"values":{"note":"x"},"extra":1}"#,
        ];
        for wire in rejected {
            assert!(
                serde_json::from_str::<SyntheticRow>(wire).is_err(),
                "{wire}"
            );
        }
        let accepted = r#"{"id":"synthetic-0001","synthetic":true,"values":{"note":"x","hours":10,"reviewed":true}}"#;
        assert!(serde_json::from_str::<SyntheticRow>(accepted).is_ok());
    }
}
