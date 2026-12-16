//! Counted menu selections. Catalogue definitions stay separate from the flat
//! immutable choice snapshot stored on each sale line.
use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PosModifierSelection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    pub choice_id: String,
    pub quantity: i64,
}
#[derive(Clone, Debug)]
pub struct SelectedPosModifier {
    pub value: Value,
    /// Extended price, while value.priceMinor remains the unit option price.
    pub price_minor: i64,
    pub quantity: i64,
}
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "POS_MODIFIER_INVALID",
        "Review the selected product options.",
    )
}
fn label(value: &Value) -> Result<String, BusinessError> {
    value
        .as_str()
        .filter(|s| {
            !s.is_empty() && s.encode_utf16().count() <= 200 && !s.chars().any(char::is_control)
        })
        .map(str::to_owned)
        .ok_or_else(invalid)
}
pub fn parse_modifier_selections(
    value: Option<&Value>,
) -> Result<Option<Vec<PosModifierSelection>>, BusinessError> {
    let Some(value) = value else { return Ok(None) };
    let entries = value
        .as_array()
        .filter(|rows| rows.len() <= 3000)
        .ok_or_else(invalid)?;
    let mut ids = BTreeSet::new();
    let mut selections = Vec::new();
    for entry in entries {
        let row = entry.as_object().ok_or_else(invalid)?;
        if row
            .keys()
            .any(|k| !matches!(k.as_str(), "groupId" | "choiceId" | "quantity"))
        {
            return Err(invalid());
        }
        let choice_id = label(entry.get("choiceId").ok_or_else(invalid)?)?;
        let quantity = entry
            .get("quantity")
            .and_then(Value::as_i64)
            .filter(|q| (1..=99).contains(q))
            .ok_or_else(invalid)?;
        let group_id = entry.get("groupId").map(label).transpose()?;
        if !ids.insert(choice_id.clone()) {
            return Err(invalid());
        }
        selections.push(PosModifierSelection {
            group_id,
            choice_id,
            quantity,
        });
    }
    Ok(Some(selections))
}

struct Choice {
    value: Value,
    group_id: Option<String>,
    group_name: Option<String>,
    maximum: i64,
    price: i64,
}
pub fn select_modifiers(
    raw: &str,
    legacy_ids: &[String],
    counted: Option<&[PosModifierSelection]>,
) -> Result<Vec<SelectedPosModifier>, BusinessError> {
    if counted.is_some() && !legacy_ids.is_empty() {
        return Err(invalid());
    }
    let value: Value = serde_json::from_str(raw).map_err(|_| invalid())?;
    let mut choices = BTreeMap::<String, Choice>::new();
    let mut limits = BTreeMap::<String, (i64, i64)>::new();
    let mut add_choice = |raw: &Value,
                          group_id: Option<&str>,
                          group_name: Option<&str>|
     -> Result<i64, BusinessError> {
        let id = label(raw.get("id").ok_or_else(invalid)?)?;
        label(raw.get("name").ok_or_else(invalid)?)?;
        let price = raw
            .get("priceMinor")
            .and_then(Value::as_i64)
            .filter(|p| (0..=9_007_199_254_740_991).contains(p))
            .ok_or_else(invalid)?;
        let maximum = match raw.get("maximumQuantity") {
            None => 1,
            Some(v) => v
                .as_i64()
                .filter(|q| (1..=99).contains(q))
                .ok_or_else(invalid)?,
        };
        if let Some(ingredients) = raw.get("ingredients") {
            if !ingredients.as_array().is_some_and(|rows| rows.len() <= 30) {
                return Err(invalid());
            }
        }
        if choices
            .insert(
                id,
                Choice {
                    value: raw.clone(),
                    group_id: group_id.map(str::to_owned),
                    group_name: group_name.map(str::to_owned),
                    maximum,
                    price,
                },
            )
            .is_some()
        {
            return Err(invalid());
        }
        Ok(maximum)
    };
    if let Some(flat) = value.as_array() {
        if flat.len() > 30 {
            return Err(invalid());
        }
        for choice in flat {
            add_choice(choice, None, None)?;
        }
    } else {
        if value.get("version").and_then(Value::as_i64) != Some(2) {
            return Err(invalid());
        }
        let groups = value
            .get("groups")
            .and_then(Value::as_array)
            .filter(|g| g.len() <= 30)
            .ok_or_else(invalid)?;
        for group in groups {
            let id = label(group.get("id").ok_or_else(invalid)?)?;
            let name = label(group.get("name").ok_or_else(invalid)?)?;
            let minimum = group
                .get("minSelections")
                .and_then(Value::as_i64)
                .filter(|q| (0..=99).contains(q))
                .ok_or_else(invalid)?;
            let maximum = group
                .get("maxSelections")
                .and_then(Value::as_i64)
                .filter(|q| (minimum..=99).contains(q))
                .ok_or_else(invalid)?;
            let items = group
                .get("choices")
                .and_then(Value::as_array)
                .filter(|c| c.len() <= 100)
                .ok_or_else(invalid)?;
            let mut capacity = 0;
            for choice in items {
                capacity += add_choice(choice, Some(&id), Some(&name))?;
            }
            if minimum > capacity || limits.insert(id, (minimum, maximum)).is_some() {
                return Err(invalid());
            }
        }
    }
    let selections: Vec<PosModifierSelection> = counted
        .map(<[PosModifierSelection]>::to_vec)
        .unwrap_or_else(|| {
            legacy_ids
                .iter()
                .map(|id| PosModifierSelection {
                    group_id: None,
                    choice_id: id.clone(),
                    quantity: 1,
                })
                .collect()
        });
    if selections.len() > 3000 {
        return Err(invalid());
    }
    let mut seen = BTreeSet::new();
    let mut quantities = BTreeMap::<String, i64>::new();
    let mut selected = Vec::new();
    let mut total_price = 0i64;
    for selection in selections {
        let choice = choices.get(&selection.choice_id).ok_or_else(invalid)?;
        if !seen.insert(selection.choice_id.clone())
            || !(1..=choice.maximum).contains(&selection.quantity)
            || selection
                .group_id
                .as_ref()
                .is_some_and(|id| Some(id) != choice.group_id.as_ref())
        {
            return Err(invalid());
        }
        if let Some(group) = &choice.group_id {
            *quantities.entry(group.clone()).or_default() += selection.quantity;
        }
        let price_minor = choice
            .price
            .checked_mul(selection.quantity)
            .filter(|p| *p <= 9_007_199_254_740_991)
            .ok_or_else(invalid)?;
        total_price = total_price
            .checked_add(price_minor)
            .filter(|p| *p <= 9_007_199_254_740_991)
            .ok_or_else(invalid)?;
        let mut snapshot = choice.value.clone();
        let row = snapshot.as_object_mut().ok_or_else(invalid)?;
        row.remove("groupId");
        row.remove("groupName");
        row.insert("quantity".into(), json!(selection.quantity));
        if let Some(group) = &choice.group_id {
            row.insert("groupId".into(), json!(group));
            row.insert("groupName".into(), json!(choice.group_name));
        }
        selected.push(SelectedPosModifier {
            value: snapshot,
            price_minor,
            quantity: selection.quantity,
        });
    }
    for (group, (minimum, maximum)) in limits {
        let quantity = *quantities.get(&group).unwrap_or(&0);
        if !(minimum..=maximum).contains(&quantity) {
            return Err(invalid());
        }
    }
    Ok(selected)
}

pub fn modifier_recipe_parts(
    selected: &[SelectedPosModifier],
) -> Result<Vec<Value>, BusinessError> {
    let mut parts = Vec::new();
    for modifier in selected {
        if let Some(ingredients) = modifier.value.get("ingredients").and_then(Value::as_array) {
            for ingredient in ingredients {
                let mut part = ingredient.clone();
                let row = part.as_object_mut().ok_or_else(invalid)?;
                let quantity = row
                    .get("quantityMilli")
                    .and_then(Value::as_i64)
                    .filter(|q| *q > 0)
                    .ok_or_else(invalid)?;
                let quantity = quantity
                    .checked_mul(modifier.quantity)
                    .filter(|q| *q <= 9_007_199_254_740_991)
                    .ok_or_else(invalid)?;
                row.insert("quantityMilli".into(), json!(quantity));
                parts.push(part);
            }
        }
    }
    Ok(parts)
}

/// Only a manager-marked substitution on an explicitly eligible menu uses the
/// bill's frozen substitution fee. Ordinary choices retain their menu price.
pub fn select_modifiers_with_policy(raw:&str,legacy_ids:&[String],counted:Option<&[PosModifierSelection]>,fee:Option<i64>)->Result<Vec<SelectedPosModifier>,BusinessError>{
    let mut value:Value=serde_json::from_str(raw).map_err(|_|invalid())?;
    let allowed=value.get("substitutionsAllowed").and_then(Value::as_bool)==Some(true);
    let mut disabled=BTreeSet::new();
    if let Some(groups)=value.get_mut("groups").and_then(Value::as_array_mut){
        for group in groups {
            for choice in group.get_mut("choices").and_then(Value::as_array_mut).ok_or_else(invalid)? {
                if choice.get("substitution").and_then(Value::as_bool)==Some(true){
                    if allowed && fee.is_some_and(|f|(0..=9_007_199_254_740_991).contains(&f)){
                        choice["priceMinor"]=json!(fee.ok_or_else(invalid)?);
                    }else{disabled.insert(label(choice.get("id").ok_or_else(invalid)?)?);}
                }
            }
        }
    }
    let selected=select_modifiers(&value.to_string(),legacy_ids,counted)?;
    if selected.iter().any(|m|m.value["id"].as_str().is_some_and(|id|disabled.contains(id)) || m.value["substitution"].as_bool()==Some(true)&&(!allowed||fee.is_none())){return Err(BusinessError::invalid("POS_SUBSTITUTION_UNAVAILABLE","This bill or menu does not allow ingredient substitutions."));}
    Ok(selected)
}

/// Replace each named base ingredient once, then add the selected replacement
/// quantities. Extras remain additive; replacement parts are never negative.
pub fn apply_modifiers_to_recipe(mut recipe:Vec<Value>,selected:&[SelectedPosModifier])->Result<Vec<Value>,BusinessError>{
    let mut replaced=BTreeSet::new();
    for modifier in selected {
        if modifier.value.get("substitution").and_then(Value::as_bool)==Some(true){
            if modifier.quantity!=1||modifier.value.get("ingredients").and_then(Value::as_array).is_none_or(Vec::is_empty){return Err(invalid());}
            let ids=modifier.value.get("replacesProductIds").and_then(Value::as_array).filter(|ids|!ids.is_empty()&&ids.len()<=30).ok_or_else(invalid)?;
            for id in ids {
                let id=label(id)?;
                if !replaced.insert(id.clone())||!recipe.iter().any(|p|p["productId"]==id){return Err(invalid());}
            }
        }
    }
    recipe.retain(|p|!p["productId"].as_str().is_some_and(|id|replaced.contains(id)));
    recipe.extend(modifier_recipe_parts(selected)?);
    Ok(recipe)
}

/// Presentation from the same frozen policy used by sale.add. Unavailable
/// substitutions remain visible and cannot be selected by the cashier.
pub fn public_modifier_policy(raw:&str,fee:Option<i64>)->Result<String,BusinessError>{
    let mut value:Value=serde_json::from_str(raw).map_err(|_|invalid())?;
    let allowed=value.get("substitutionsAllowed").and_then(Value::as_bool)==Some(true);
    if let Some(groups)=value.get_mut("groups").and_then(Value::as_array_mut){
        for group in groups {for choice in group.get_mut("choices").and_then(Value::as_array_mut).ok_or_else(invalid)? {
            if choice.get("substitution").and_then(Value::as_bool)==Some(true){
                choice["disabled"]=json!(!allowed||fee.is_none());
                if let Some(fee)=fee.filter(|_|allowed){choice["priceMinor"]=json!(fee);}
            }
        }}
    }
    Ok(value.to_string())
}
