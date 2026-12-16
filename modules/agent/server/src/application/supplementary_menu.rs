use crate::domain::supplementary_menu::MenuDefinition;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::collections::BTreeSet;

pub fn parse_menu_definition(
    value: &Value,
    approved_extension_fields: &BTreeSet<String>,
) -> Result<MenuDefinition, BusinessError> {
    let definition = MenuDefinition::parse(value)?;
    definition.validate(approved_extension_fields)?;
    Ok(definition)
}

pub fn validate_menu_definition(
    definition: &MenuDefinition,
    approved_extension_fields: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    definition.validate(approved_extension_fields)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_and_validates_through_the_application_service() {
        let approved: BTreeSet<String> = ["shift.note".to_owned()].into_iter().collect();
        let definition = parse_menu_definition(
            &json!({
                "id": "menu-shift-record",
                "companyId": "company",
                "title": "Shift record",
                "version": 1,
                "storage": {"collection": "ext_shift_records"},
                "fields": [
                    {"name": "note", "label": "Note", "kind": "text", "required": true,
                     "extensionField": "shift.note"}
                ]
            }),
            &approved,
        )
        .unwrap();
        validate_menu_definition(&definition, &approved).unwrap();
        assert!(parse_menu_definition(
            &json!({
                "id": "menu-shift-record",
                "companyId": "company",
                "title": "Shift record",
                "version": 1,
                "storage": {"collection": "ext_shift_records"},
                "fields": [
                    {"name": "note", "label": "Note", "kind": "text",
                     "extensionField": "shift.other"}
                ]
            }),
            &approved,
        )
        .is_err());
    }
}
