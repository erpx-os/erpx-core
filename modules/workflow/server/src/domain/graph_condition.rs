use serde::de::Error as DeError;
use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ConditionValue {
    Null,
    Boolean(bool),
    Integer(i64),
    Text(String),
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ComparisonOperator {
    Equal,
    NotEqual,
    LessThan,
    LessThanOrEqual,
    GreaterThan,
    GreaterThanOrEqual,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GraphConditionError {
    FieldDenied(String),
    FieldMissing(String),
    TypeMismatch(String),
    LimitExceeded(&'static str),
    InvalidShape(&'static str),
    MalformedJson(&'static str),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ConditionFieldPolicy {
    pub allowed_fields: HashSet<String>,
    pub denied_fields: HashSet<String>,
}

impl ConditionFieldPolicy {
    pub fn new(allowed_fields: &[&str]) -> Self {
        Self {
            allowed_fields: allowed_fields
                .iter()
                .map(|field| field.to_string())
                .collect(),
            denied_fields: HashSet::new(),
        }
    }
    pub fn with_denied(mut self, denied_fields: &[&str]) -> Self {
        self.denied_fields
            .extend(denied_fields.iter().map(|field| field.to_string()));
        self
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConditionLimits {
    pub max_depth: usize,
    pub max_nodes: usize,
    pub max_children: usize,
    pub max_in_values: usize,
    pub max_text_length: usize,
    pub max_record_fields: usize,
    pub max_input_bytes: usize,
    pub max_total_bytes: usize,
}

impl Default for ConditionLimits {
    fn default() -> Self {
        Self {
            max_depth: 16,
            max_nodes: 256,
            max_children: 32,
            max_in_values: 64,
            max_text_length: 256,
            max_record_fields: 128,
            max_input_bytes: 64 * 1024,
            max_total_bytes: 512 * 1024,
        }
    }
}

pub type ConditionRecord = [(String, ConditionValue)];

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GraphCondition {
    Literal(bool),
    Comparison {
        field: String,
        operator: ComparisonOperator,
        value: ConditionValue,
    },
    InList {
        field: String,
        values: Vec<ConditionValue>,
    },
    IsNull {
        field: String,
        negated: bool,
    },
    And(Vec<GraphCondition>),
    Or(Vec<GraphCondition>),
    Not(Box<GraphCondition>),
}

impl GraphCondition {
    pub fn parse_json(input: &str, limits: &ConditionLimits) -> Result<Self, GraphConditionError> {
        if input.len() > limits.max_input_bytes {
            return Err(GraphConditionError::LimitExceeded("bytes"));
        }
        check_raw_json_depth(input, limits)?;
        let condition: GraphCondition = serde_json::from_str(input).map_err(|error| {
            if error.to_string().contains("recursion limit") {
                GraphConditionError::LimitExceeded("depth")
            } else {
                GraphConditionError::MalformedJson("malformed")
            }
        })?;
        validate_condition_tree(&condition, None, limits, 1, &mut 0)?;
        Ok(condition)
    }

    pub fn encode_json(&self, limits: &ConditionLimits) -> Result<String, GraphConditionError> {
        let encoded = serde_json::to_string(self)
            .map_err(|_| GraphConditionError::MalformedJson("encoding"))?;
        if encoded.len() > limits.max_input_bytes {
            return Err(GraphConditionError::LimitExceeded("bytes"));
        }
        Ok(encoded)
    }
}

fn check_raw_json_depth(input: &str, limits: &ConditionLimits) -> Result<(), GraphConditionError> {
    let max_raw_depth = limits.max_depth.saturating_mul(2).saturating_add(4);
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for byte in input.bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                if depth > max_raw_depth {
                    return Err(GraphConditionError::LimitExceeded("depth"));
                }
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    Ok(())
}

impl Serialize for GraphCondition {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            GraphCondition::Literal(value) => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("kind", "literal")?;
                map.serialize_entry("value", value)?;
                map.end()
            }
            GraphCondition::Comparison {
                field,
                operator,
                value,
            } => {
                let mut map = serializer.serialize_map(Some(4))?;
                map.serialize_entry("kind", "compare")?;
                map.serialize_entry("field", field)?;
                map.serialize_entry("operator", operator)?;
                map.serialize_entry("value", value)?;
                map.end()
            }
            GraphCondition::InList { field, values } => {
                let mut map = serializer.serialize_map(Some(3))?;
                map.serialize_entry("kind", "in")?;
                map.serialize_entry("field", field)?;
                map.serialize_entry("values", values)?;
                map.end()
            }
            GraphCondition::IsNull { field, negated } => {
                let mut map = serializer.serialize_map(Some(3))?;
                map.serialize_entry("kind", "isNull")?;
                map.serialize_entry("field", field)?;
                map.serialize_entry("negated", negated)?;
                map.end()
            }
            GraphCondition::And(children) => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("kind", "and")?;
                map.serialize_entry("children", children)?;
                map.end()
            }
            GraphCondition::Or(children) => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("kind", "or")?;
                map.serialize_entry("children", children)?;
                map.end()
            }
            GraphCondition::Not(child) => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("kind", "not")?;
                map.serialize_entry("child", child)?;
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for ConditionValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ConditionValueVisitor;
        impl<'de> Visitor<'de> for ConditionValueVisitor {
            type Value = ConditionValue;
            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("null, boolean, integer, or text")
            }
            fn visit_unit<E>(self) -> Result<Self::Value, E>
            where
                E: DeError,
            {
                Ok(ConditionValue::Null)
            }
            fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E>
            where
                E: DeError,
            {
                Ok(ConditionValue::Boolean(value))
            }
            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
            where
                E: DeError,
            {
                Ok(ConditionValue::Integer(value))
            }
            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: DeError,
            {
                i64::try_from(value)
                    .map(ConditionValue::Integer)
                    .map_err(|_| E::custom("integer out of range"))
            }
            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: DeError,
            {
                Ok(ConditionValue::Text(value.to_string()))
            }
            fn visit_string<E>(self, value: String) -> Result<Self::Value, E>
            where
                E: DeError,
            {
                Ok(ConditionValue::Text(value))
            }
            fn visit_f64<E>(self, _value: f64) -> Result<Self::Value, E>
            where
                E: DeError,
            {
                Err(E::custom("non-integer number"))
            }
        }
        deserializer.deserialize_any(ConditionValueVisitor)
    }
}

impl<'de> Deserialize<'de> for GraphCondition {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ConditionVisitor;
        impl<'de> Visitor<'de> for ConditionVisitor {
            type Value = GraphCondition;
            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a workflow graph condition object")
            }
            fn visit_map<A>(self, mut access: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut kind: Option<String> = None;
                let mut value: Option<ConditionValue> = None;
                let mut field: Option<String> = None;
                let mut operator: Option<ComparisonOperator> = None;
                let mut values: Option<Vec<ConditionValue>> = None;
                let mut negated: Option<bool> = None;
                let mut children: Option<Vec<GraphCondition>> = None;
                let mut child: Option<Box<GraphCondition>> = None;
                while let Some(key) = access.next_key::<String>()? {
                    match key.as_str() {
                        "kind" => {
                            if kind.is_some() {
                                return Err(A::Error::custom("duplicate field"));
                            }
                            kind = Some(access.next_value()?);
                        }
                        "value" => {
                            if value.is_some() {
                                return Err(A::Error::custom("duplicate field"));
                            }
                            value = Some(access.next_value()?);
                        }
                        "field" => {
                            if field.is_some() {
                                return Err(A::Error::custom("duplicate field"));
                            }
                            field = Some(access.next_value()?);
                        }
                        "operator" => {
                            if operator.is_some() {
                                return Err(A::Error::custom("duplicate field"));
                            }
                            operator = Some(access.next_value()?);
                        }
                        "values" => {
                            if values.is_some() {
                                return Err(A::Error::custom("duplicate field"));
                            }
                            values = Some(access.next_value()?);
                        }
                        "negated" => {
                            if negated.is_some() {
                                return Err(A::Error::custom("duplicate field"));
                            }
                            negated = Some(access.next_value()?);
                        }
                        "children" => {
                            if children.is_some() {
                                return Err(A::Error::custom("duplicate field"));
                            }
                            children = Some(access.next_value()?);
                        }
                        "child" => {
                            if child.is_some() {
                                return Err(A::Error::custom("duplicate field"));
                            }
                            child = Some(access.next_value()?);
                        }
                        _ => return Err(A::Error::custom("unknown field")),
                    }
                }
                let kind = kind.ok_or_else(|| A::Error::custom("missing kind"))?;
                match kind.as_str() {
                    "literal" => {
                        if field.is_some()
                            || operator.is_some()
                            || values.is_some()
                            || negated.is_some()
                            || children.is_some()
                            || child.is_some()
                        {
                            return Err(A::Error::custom("unexpected field"));
                        }
                        match value {
                            Some(ConditionValue::Boolean(inner_value)) => {
                                Ok(GraphCondition::Literal(inner_value))
                            }
                            _ => Err(A::Error::custom("invalid literal value")),
                        }
                    }
                    "compare" => {
                        if values.is_some()
                            || negated.is_some()
                            || children.is_some()
                            || child.is_some()
                        {
                            return Err(A::Error::custom("unexpected field"));
                        }
                        Ok(GraphCondition::Comparison {
                            field: field.ok_or_else(|| A::Error::custom("missing field"))?,
                            operator: operator
                                .ok_or_else(|| A::Error::custom("missing operator"))?,
                            value: value.ok_or_else(|| A::Error::custom("missing value"))?,
                        })
                    }
                    "in" => {
                        if operator.is_some()
                            || value.is_some()
                            || negated.is_some()
                            || children.is_some()
                            || child.is_some()
                        {
                            return Err(A::Error::custom("unexpected field"));
                        }
                        Ok(GraphCondition::InList {
                            field: field.ok_or_else(|| A::Error::custom("missing field"))?,
                            values: values.ok_or_else(|| A::Error::custom("missing values"))?,
                        })
                    }
                    "isNull" => {
                        if operator.is_some()
                            || value.is_some()
                            || values.is_some()
                            || children.is_some()
                            || child.is_some()
                        {
                            return Err(A::Error::custom("unexpected field"));
                        }
                        Ok(GraphCondition::IsNull {
                            field: field.ok_or_else(|| A::Error::custom("missing field"))?,
                            negated: negated.ok_or_else(|| A::Error::custom("missing negated"))?,
                        })
                    }
                    "and" => {
                        if field.is_some()
                            || operator.is_some()
                            || value.is_some()
                            || values.is_some()
                            || negated.is_some()
                            || child.is_some()
                        {
                            return Err(A::Error::custom("unexpected field"));
                        }
                        Ok(GraphCondition::And(
                            children.ok_or_else(|| A::Error::custom("missing children"))?,
                        ))
                    }
                    "or" => {
                        if field.is_some()
                            || operator.is_some()
                            || value.is_some()
                            || values.is_some()
                            || negated.is_some()
                            || child.is_some()
                        {
                            return Err(A::Error::custom("unexpected field"));
                        }
                        Ok(GraphCondition::Or(
                            children.ok_or_else(|| A::Error::custom("missing children"))?,
                        ))
                    }
                    "not" => {
                        if field.is_some()
                            || operator.is_some()
                            || value.is_some()
                            || values.is_some()
                            || negated.is_some()
                            || children.is_some()
                        {
                            return Err(A::Error::custom("unexpected field"));
                        }
                        Ok(GraphCondition::Not(
                            child.ok_or_else(|| A::Error::custom("missing child"))?,
                        ))
                    }
                    _ => Err(A::Error::custom("unknown kind")),
                }
            }
        }
        deserializer.deserialize_map(ConditionVisitor)
    }
}

fn validate_field_access(
    field_name: &str,
    policy: Option<&ConditionFieldPolicy>,
    limits: &ConditionLimits,
) -> Result<(), GraphConditionError> {
    if field_name.is_empty() {
        return Err(GraphConditionError::InvalidShape("field"));
    }
    if field_name.len() > limits.max_text_length {
        return Err(GraphConditionError::LimitExceeded("text"));
    }
    if let Some(policy) = policy {
        if policy.denied_fields.contains(field_name) || !policy.allowed_fields.contains(field_name)
        {
            return Err(GraphConditionError::FieldDenied(field_name.to_string()));
        }
    }
    Ok(())
}

fn validate_value_text(
    value: &ConditionValue,
    limits: &ConditionLimits,
) -> Result<(), GraphConditionError> {
    if let ConditionValue::Text(text) = value {
        if text.len() > limits.max_text_length {
            return Err(GraphConditionError::LimitExceeded("text"));
        }
    }
    Ok(())
}

fn validate_condition_tree(
    condition: &GraphCondition,
    policy: Option<&ConditionFieldPolicy>,
    limits: &ConditionLimits,
    current_depth: usize,
    node_count: &mut usize,
) -> Result<(), GraphConditionError> {
    *node_count += 1;
    if *node_count > limits.max_nodes {
        return Err(GraphConditionError::LimitExceeded("nodes"));
    }
    if current_depth > limits.max_depth {
        return Err(GraphConditionError::LimitExceeded("depth"));
    }
    match condition {
        GraphCondition::Literal(_) => Ok(()),
        GraphCondition::Comparison { field, value, .. } => {
            validate_field_access(field, policy, limits)?;
            validate_value_text(value, limits)
        }
        GraphCondition::InList { field, values } => {
            validate_field_access(field, policy, limits)?;
            if values.is_empty() {
                return Err(GraphConditionError::InvalidShape("in"));
            }
            if values.len() > limits.max_in_values {
                return Err(GraphConditionError::LimitExceeded("in_values"));
            }
            for value in values {
                validate_value_text(value, limits)?;
            }
            Ok(())
        }
        GraphCondition::IsNull { field, .. } => validate_field_access(field, policy, limits),
        GraphCondition::And(children) | GraphCondition::Or(children) => {
            if children.is_empty() {
                return Err(GraphConditionError::InvalidShape("empty"));
            }
            if children.len() > limits.max_children {
                return Err(GraphConditionError::LimitExceeded("children"));
            }
            for child_condition in children {
                validate_condition_tree(
                    child_condition,
                    policy,
                    limits,
                    current_depth + 1,
                    node_count,
                )?;
            }
            Ok(())
        }
        GraphCondition::Not(child_condition) => validate_condition_tree(
            child_condition,
            policy,
            limits,
            current_depth + 1,
            node_count,
        ),
    }
}

fn validate_record(
    record: &ConditionRecord,
    limits: &ConditionLimits,
) -> Result<(), GraphConditionError> {
    if record.len() > limits.max_record_fields {
        return Err(GraphConditionError::LimitExceeded("record_fields"));
    }
    for (index, (key, value)) in record.iter().enumerate() {
        if key.is_empty() {
            return Err(GraphConditionError::InvalidShape("field"));
        }
        if key.len() > limits.max_text_length {
            return Err(GraphConditionError::LimitExceeded("text"));
        }
        validate_value_text(value, limits)?;
        if record[..index]
            .iter()
            .any(|(prior_key, _)| prior_key == key)
        {
            return Err(GraphConditionError::InvalidShape("dup"));
        }
    }
    Ok(())
}

fn lookup_field<'a>(
    record: &'a ConditionRecord,
    field_name: &str,
) -> Result<&'a ConditionValue, GraphConditionError> {
    record
        .iter()
        .find(|(key, _)| key.as_str() == field_name)
        .map(|(_, value)| value)
        .ok_or_else(|| GraphConditionError::FieldMissing(field_name.to_string()))
}

fn values_equal(
    field_name: &str,
    left: &ConditionValue,
    right: &ConditionValue,
) -> Result<bool, GraphConditionError> {
    match (left, right) {
        (ConditionValue::Null, ConditionValue::Null) => Ok(true),
        (ConditionValue::Null, _) | (_, ConditionValue::Null) => Ok(false),
        (ConditionValue::Boolean(left_value), ConditionValue::Boolean(right_value)) => {
            Ok(left_value == right_value)
        }
        (ConditionValue::Integer(left_value), ConditionValue::Integer(right_value)) => {
            Ok(left_value == right_value)
        }
        (ConditionValue::Text(left_value), ConditionValue::Text(right_value)) => {
            Ok(left_value == right_value)
        }
        _ => Err(GraphConditionError::TypeMismatch(field_name.to_string())),
    }
}

fn compare_values(
    field_name: &str,
    left: &ConditionValue,
    right: &ConditionValue,
) -> Result<Ordering, GraphConditionError> {
    match (left, right) {
        (ConditionValue::Integer(left_value), ConditionValue::Integer(right_value)) => {
            Ok(left_value.cmp(right_value))
        }
        (ConditionValue::Text(left_value), ConditionValue::Text(right_value)) => {
            Ok(left_value.cmp(right_value))
        }
        _ => Err(GraphConditionError::TypeMismatch(field_name.to_string())),
    }
}

fn evaluate_node(
    condition: &GraphCondition,
    record: &ConditionRecord,
) -> Result<bool, GraphConditionError> {
    match condition {
        GraphCondition::Literal(value) => Ok(*value),
        GraphCondition::Comparison {
            field,
            operator,
            value,
        } => {
            let field_value = lookup_field(record, field)?;
            match operator {
                ComparisonOperator::Equal => values_equal(field, field_value, value),
                ComparisonOperator::NotEqual => Ok(!values_equal(field, field_value, value)?),
                ComparisonOperator::LessThan => {
                    Ok(compare_values(field, field_value, value)? == Ordering::Less)
                }
                ComparisonOperator::LessThanOrEqual => {
                    Ok(compare_values(field, field_value, value)? != Ordering::Greater)
                }
                ComparisonOperator::GreaterThan => {
                    Ok(compare_values(field, field_value, value)? == Ordering::Greater)
                }
                ComparisonOperator::GreaterThanOrEqual => {
                    Ok(compare_values(field, field_value, value)? != Ordering::Less)
                }
            }
        }
        GraphCondition::InList { field, values } => {
            let field_value = lookup_field(record, field)?;
            for value in values {
                if values_equal(field, field_value, value)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        GraphCondition::IsNull { field, negated } => {
            let is_null = matches!(lookup_field(record, field)?, ConditionValue::Null);
            Ok(is_null != *negated)
        }
        GraphCondition::And(children) => {
            let mut outcome = true;
            for child_condition in children {
                outcome = evaluate_node(child_condition, record)? && outcome;
            }
            Ok(outcome)
        }
        GraphCondition::Or(children) => {
            let mut outcome = false;
            for child_condition in children {
                outcome = evaluate_node(child_condition, record)? || outcome;
            }
            Ok(outcome)
        }
        GraphCondition::Not(child_condition) => Ok(!evaluate_node(child_condition, record)?),
    }
}

pub fn validate_condition(
    condition: &GraphCondition,
    policy: &ConditionFieldPolicy,
    limits: &ConditionLimits,
) -> Result<(), GraphConditionError> {
    validate_condition_tree(condition, Some(policy), limits, 1, &mut 0)
}

pub fn evaluate_condition(
    condition: &GraphCondition,
    record: &ConditionRecord,
    policy: &ConditionFieldPolicy,
    limits: &ConditionLimits,
) -> Result<bool, GraphConditionError> {
    validate_condition(condition, policy, limits)?;
    validate_record(record, limits)?;
    evaluate_node(condition, record)
}

pub fn condition_holds(
    condition: &GraphCondition,
    record: &ConditionRecord,
    policy: &ConditionFieldPolicy,
    limits: &ConditionLimits,
) -> bool {
    evaluate_condition(condition, record, policy, limits).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_record(entries: &[(&str, ConditionValue)]) -> Vec<(String, ConditionValue)> {
        entries
            .iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect()
    }
    fn compare(field: &str, operator: ComparisonOperator, value: ConditionValue) -> GraphCondition {
        GraphCondition::Comparison {
            field: field.to_string(),
            operator,
            value,
        }
    }
    fn integer(value: i64) -> ConditionValue {
        ConditionValue::Integer(value)
    }
    fn text(value: &str) -> ConditionValue {
        ConditionValue::Text(value.to_string())
    }
    fn base_policy() -> ConditionFieldPolicy {
        ConditionFieldPolicy::new(&["amt", "st", "ok", "note"]).with_denied(&["secret"])
    }
    fn base_record() -> Vec<(String, ConditionValue)> {
        make_record(&[
            ("amt", integer(42)),
            ("st", text("open")),
            ("ok", ConditionValue::Boolean(true)),
            ("note", ConditionValue::Null),
        ])
    }
    fn evaluate(condition: &GraphCondition) -> Result<bool, GraphConditionError> {
        evaluate_condition(
            condition,
            &base_record(),
            &base_policy(),
            &ConditionLimits::default(),
        )
    }
    fn denied(field: &str) -> GraphConditionError {
        GraphConditionError::FieldDenied(field.to_string())
    }
    fn parse_default(input: &str) -> Result<GraphCondition, GraphConditionError> {
        GraphCondition::parse_json(input, &ConditionLimits::default())
    }
    fn malformed() -> GraphConditionError {
        GraphConditionError::MalformedJson("malformed")
    }

    #[test]
    fn int_cmp_ops() {
        assert_eq!(
            evaluate(&compare("amt", ComparisonOperator::Equal, integer(42))),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare("amt", ComparisonOperator::Equal, integer(41))),
            Ok(false)
        );
        assert_eq!(
            evaluate(&compare("amt", ComparisonOperator::NotEqual, integer(41))),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare("amt", ComparisonOperator::NotEqual, integer(42))),
            Ok(false)
        );
        assert_eq!(
            evaluate(&compare("amt", ComparisonOperator::LessThan, integer(43))),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare("amt", ComparisonOperator::LessThan, integer(42))),
            Ok(false)
        );
        assert_eq!(
            evaluate(&compare(
                "amt",
                ComparisonOperator::LessThanOrEqual,
                integer(42)
            )),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare(
                "amt",
                ComparisonOperator::LessThanOrEqual,
                integer(41)
            )),
            Ok(false)
        );
        assert_eq!(
            evaluate(&compare(
                "amt",
                ComparisonOperator::GreaterThan,
                integer(41)
            )),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare(
                "amt",
                ComparisonOperator::GreaterThan,
                integer(42)
            )),
            Ok(false)
        );
        assert_eq!(
            evaluate(&compare(
                "amt",
                ComparisonOperator::GreaterThanOrEqual,
                integer(42)
            )),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare(
                "amt",
                ComparisonOperator::GreaterThanOrEqual,
                integer(43)
            )),
            Ok(false)
        );
    }

    #[test]
    fn text_cmp_ops() {
        assert_eq!(
            evaluate(&compare("st", ComparisonOperator::Equal, text("open"))),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare("st", ComparisonOperator::NotEqual, text("paid"))),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare("st", ComparisonOperator::LessThan, text("paid"))),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare(
                "st",
                ComparisonOperator::GreaterThan,
                text("paid")
            )),
            Ok(false)
        );
        assert_eq!(
            evaluate(&compare(
                "st",
                ComparisonOperator::LessThanOrEqual,
                text("open")
            )),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare(
                "st",
                ComparisonOperator::GreaterThanOrEqual,
                text("open")
            )),
            Ok(true)
        );
    }

    #[test]
    fn bool_cmp_eq_ne_only() {
        assert_eq!(
            evaluate(&compare(
                "ok",
                ComparisonOperator::Equal,
                ConditionValue::Boolean(true)
            )),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare(
                "ok",
                ComparisonOperator::NotEqual,
                ConditionValue::Boolean(false)
            )),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare(
                "ok",
                ComparisonOperator::LessThan,
                ConditionValue::Boolean(true)
            )),
            Err(GraphConditionError::TypeMismatch("ok".to_string()))
        );
        assert_eq!(
            evaluate(&compare(
                "ok",
                ComparisonOperator::GreaterThanOrEqual,
                ConditionValue::Boolean(false)
            )),
            Err(GraphConditionError::TypeMismatch("ok".to_string()))
        );
    }

    #[test]
    fn null_cmp_eq_only() {
        assert_eq!(
            evaluate(&compare(
                "note",
                ComparisonOperator::Equal,
                ConditionValue::Null
            )),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare(
                "note",
                ComparisonOperator::NotEqual,
                ConditionValue::Null
            )),
            Ok(false)
        );
        assert_eq!(
            evaluate(&compare(
                "amt",
                ComparisonOperator::Equal,
                ConditionValue::Null
            )),
            Ok(false)
        );
        assert_eq!(
            evaluate(&compare(
                "amt",
                ComparisonOperator::NotEqual,
                ConditionValue::Null
            )),
            Ok(true)
        );
        assert_eq!(
            evaluate(&compare(
                "amt",
                ComparisonOperator::GreaterThan,
                ConditionValue::Null
            )),
            Err(GraphConditionError::TypeMismatch("amt".to_string()))
        );
        assert_eq!(
            evaluate(&compare(
                "note",
                ComparisonOperator::LessThan,
                ConditionValue::Null
            )),
            Err(GraphConditionError::TypeMismatch("note".to_string()))
        );
    }

    #[test]
    fn type_mismatch_is_error_not_false() {
        assert_eq!(
            evaluate(&compare("amt", ComparisonOperator::Equal, text("42"))),
            Err(GraphConditionError::TypeMismatch("amt".to_string()))
        );
        assert_eq!(
            evaluate(&compare("amt", ComparisonOperator::NotEqual, text("42"))),
            Err(GraphConditionError::TypeMismatch("amt".to_string()))
        );
        assert_eq!(
            evaluate(&compare("st", ComparisonOperator::LessThan, integer(1))),
            Err(GraphConditionError::TypeMismatch("st".to_string()))
        );
        assert!(!condition_holds(
            &compare("amt", ComparisonOperator::Equal, text("42")),
            &base_record(),
            &base_policy(),
            &ConditionLimits::default()
        ));
    }

    #[test]
    fn in_hit_miss_and_null() {
        let hit = GraphCondition::InList {
            field: "st".to_string(),
            values: vec![text("paid"), text("open")],
        };
        assert_eq!(evaluate(&hit), Ok(true));
        let miss = GraphCondition::InList {
            field: "st".to_string(),
            values: vec![text("paid"), text("void")],
        };
        assert_eq!(evaluate(&miss), Ok(false));
        let null_hit = GraphCondition::InList {
            field: "note".to_string(),
            values: vec![ConditionValue::Null, integer(1)],
        };
        assert_eq!(evaluate(&null_hit), Ok(true));
        let bad_type = GraphCondition::InList {
            field: "amt".to_string(),
            values: vec![text("42")],
        };
        assert_eq!(
            evaluate(&bad_type),
            Err(GraphConditionError::TypeMismatch("amt".to_string()))
        );
    }

    #[test]
    fn null_checks() {
        let is_null = GraphCondition::IsNull {
            field: "note".to_string(),
            negated: false,
        };
        assert_eq!(evaluate(&is_null), Ok(true));
        let is_not_null = GraphCondition::IsNull {
            field: "note".to_string(),
            negated: true,
        };
        assert_eq!(evaluate(&is_not_null), Ok(false));
        let amt_null = GraphCondition::IsNull {
            field: "amt".to_string(),
            negated: false,
        };
        assert_eq!(evaluate(&amt_null), Ok(false));
        let amt_not_null = GraphCondition::IsNull {
            field: "amt".to_string(),
            negated: true,
        };
        assert_eq!(evaluate(&amt_not_null), Ok(true));
    }

    #[test]
    fn bool_logic() {
        assert_eq!(evaluate(&GraphCondition::Literal(true)), Ok(true));
        assert_eq!(evaluate(&GraphCondition::Literal(false)), Ok(false));
        let both = GraphCondition::And(vec![
            compare("amt", ComparisonOperator::GreaterThanOrEqual, integer(42)),
            GraphCondition::Not(Box::new(compare(
                "st",
                ComparisonOperator::Equal,
                text("paid"),
            ))),
        ]);
        assert_eq!(evaluate(&both), Ok(true));
        let one_false = GraphCondition::And(vec![
            compare("amt", ComparisonOperator::GreaterThanOrEqual, integer(42)),
            GraphCondition::Literal(false),
        ]);
        assert_eq!(evaluate(&one_false), Ok(false));
        let one_true = GraphCondition::Or(vec![
            compare("amt", ComparisonOperator::LessThan, integer(1)),
            GraphCondition::Literal(true),
        ]);
        assert_eq!(evaluate(&one_true), Ok(true));
        let none_true = GraphCondition::Or(vec![
            compare("amt", ComparisonOperator::LessThan, integer(1)),
            GraphCondition::Literal(false),
        ]);
        assert_eq!(evaluate(&none_true), Ok(false));
        let negated = GraphCondition::Not(Box::new(compare(
            "ok",
            ComparisonOperator::Equal,
            ConditionValue::Boolean(true),
        )));
        assert_eq!(evaluate(&negated), Ok(false));
        let double_neg = GraphCondition::Not(Box::new(GraphCondition::Not(Box::new(
            GraphCondition::Literal(true),
        ))));
        assert_eq!(evaluate(&double_neg), Ok(true));
    }

    #[test]
    fn missing_field_is_error() {
        let thin_record = make_record(&[("amt", integer(1))]);
        let condition = compare("note", ComparisonOperator::Equal, ConditionValue::Null);
        assert_eq!(
            evaluate_condition(
                &condition,
                &thin_record,
                &base_policy(),
                &ConditionLimits::default()
            ),
            Err(GraphConditionError::FieldMissing("note".to_string()))
        );
        let null_condition = GraphCondition::IsNull {
            field: "note".to_string(),
            negated: false,
        };
        assert_eq!(
            evaluate_condition(
                &null_condition,
                &thin_record,
                &base_policy(),
                &ConditionLimits::default()
            ),
            Err(GraphConditionError::FieldMissing("note".to_string()))
        );
        assert!(!condition_holds(
            &condition,
            &thin_record,
            &base_policy(),
            &ConditionLimits::default()
        ));
    }

    #[test]
    fn denied_field_fails_closed_even_when_negated() {
        let direct = compare("secret", ComparisonOperator::Equal, integer(1));
        assert_eq!(evaluate(&direct), Err(denied("secret")));
        let negated = GraphCondition::Not(Box::new(compare(
            "secret",
            ComparisonOperator::Equal,
            integer(1),
        )));
        assert_eq!(evaluate(&negated), Err(denied("secret")));
        assert!(!condition_holds(
            &negated,
            &base_record(),
            &base_policy(),
            &ConditionLimits::default()
        ));
        let double_neg = GraphCondition::Not(Box::new(GraphCondition::Not(Box::new(compare(
            "secret",
            ComparisonOperator::Equal,
            integer(1),
        )))));
        assert_eq!(evaluate(&double_neg), Err(denied("secret")));
        assert!(!condition_holds(
            &double_neg,
            &base_record(),
            &base_policy(),
            &ConditionLimits::default()
        ));
    }

    #[test]
    fn denied_field_hidden_by_logic_still_denied() {
        let and_false = GraphCondition::And(vec![
            GraphCondition::Literal(false),
            compare("secret", ComparisonOperator::Equal, integer(1)),
        ]);
        assert_eq!(evaluate(&and_false), Err(denied("secret")));
        let or_true = GraphCondition::Or(vec![
            GraphCondition::Literal(true),
            GraphCondition::Not(Box::new(compare(
                "secret",
                ComparisonOperator::Equal,
                integer(1),
            ))),
        ]);
        assert_eq!(evaluate(&or_true), Err(denied("secret")));
        let deep = GraphCondition::Not(Box::new(GraphCondition::And(vec![
            compare("amt", ComparisonOperator::Equal, integer(42)),
            GraphCondition::Or(vec![
                compare("secret", ComparisonOperator::NotEqual, integer(1)),
                GraphCondition::Literal(false),
            ]),
        ])));
        assert_eq!(evaluate(&deep), Err(denied("secret")));
        let in_denied = GraphCondition::InList {
            field: "secret".to_string(),
            values: vec![integer(1)],
        };
        assert_eq!(evaluate(&in_denied), Err(denied("secret")));
        let null_denied = GraphCondition::IsNull {
            field: "secret".to_string(),
            negated: true,
        };
        assert_eq!(evaluate(&null_denied), Err(denied("secret")));
    }

    #[test]
    fn not_allowed_and_deny_wins() {
        assert_eq!(
            evaluate(&compare("ghost", ComparisonOperator::Equal, integer(1))),
            Err(denied("ghost"))
        );
        assert_eq!(
            evaluate(&compare("secret", ComparisonOperator::Equal, integer(1))),
            Err(denied("secret"))
        );
        let both_policy = ConditionFieldPolicy::new(&["amt"]).with_denied(&["amt"]);
        assert_eq!(
            evaluate_condition(
                &compare("amt", ComparisonOperator::Equal, integer(42)),
                &base_record(),
                &both_policy,
                &ConditionLimits::default()
            ),
            Err(denied("amt"))
        );
        let empty_policy = ConditionFieldPolicy::new(&[]);
        assert_eq!(
            evaluate_condition(
                &compare("amt", ComparisonOperator::Equal, integer(42)),
                &base_record(),
                &empty_policy,
                &ConditionLimits::default()
            ),
            Err(denied("amt"))
        );
        assert_eq!(
            evaluate_condition(
                &compare("amt", ComparisonOperator::Equal, integer(42)),
                &base_record(),
                &ConditionFieldPolicy::default(),
                &ConditionLimits::default()
            ),
            Err(denied("amt"))
        );
    }

    #[test]
    fn negation_of_error_stays_error() {
        let thin_record = make_record(&[("amt", integer(1))]);
        let negated_missing = GraphCondition::Not(Box::new(compare(
            "note",
            ComparisonOperator::Equal,
            ConditionValue::Null,
        )));
        assert_eq!(
            evaluate_condition(
                &negated_missing,
                &thin_record,
                &base_policy(),
                &ConditionLimits::default()
            ),
            Err(GraphConditionError::FieldMissing("note".to_string()))
        );
        assert!(!condition_holds(
            &negated_missing,
            &thin_record,
            &base_policy(),
            &ConditionLimits::default()
        ));
        let negated_type = GraphCondition::Not(Box::new(compare(
            "amt",
            ComparisonOperator::Equal,
            text("42"),
        )));
        assert_eq!(
            evaluate(&negated_type),
            Err(GraphConditionError::TypeMismatch("amt".to_string()))
        );
        assert!(!condition_holds(
            &negated_type,
            &base_record(),
            &base_policy(),
            &ConditionLimits::default()
        ));
    }

    #[test]
    fn depth_and_node_limits() {
        let mut deep_condition = GraphCondition::Literal(true);
        for _ in 0..20 {
            deep_condition = GraphCondition::Not(Box::new(deep_condition));
        }
        assert_eq!(
            evaluate(&deep_condition),
            Err(GraphConditionError::LimitExceeded("depth"))
        );
        assert!(!condition_holds(
            &deep_condition,
            &base_record(),
            &base_policy(),
            &ConditionLimits::default()
        ));
        let tiny_node_limits = ConditionLimits {
            max_nodes: 2,
            ..ConditionLimits::default()
        };
        let wide_condition = GraphCondition::And(vec![
            GraphCondition::Literal(true),
            GraphCondition::Literal(true),
            GraphCondition::Literal(true),
        ]);
        assert_eq!(
            evaluate_condition(
                &wide_condition,
                &base_record(),
                &base_policy(),
                &tiny_node_limits
            ),
            Err(GraphConditionError::LimitExceeded("nodes"))
        );
        let tiny_child_limits = ConditionLimits {
            max_children: 1,
            ..ConditionLimits::default()
        };
        let pair_condition = GraphCondition::Or(vec![
            GraphCondition::Literal(true),
            GraphCondition::Literal(false),
        ]);
        assert_eq!(
            evaluate_condition(
                &pair_condition,
                &base_record(),
                &base_policy(),
                &tiny_child_limits
            ),
            Err(GraphConditionError::LimitExceeded("children"))
        );
    }

    #[test]
    fn in_text_and_record_limits() {
        let many_values = GraphCondition::InList {
            field: "amt".to_string(),
            values: (0..65).map(integer).collect(),
        };
        assert_eq!(
            evaluate(&many_values),
            Err(GraphConditionError::LimitExceeded("in_values"))
        );
        let long_text = "x".repeat(257);
        assert_eq!(
            evaluate(&compare("st", ComparisonOperator::Equal, text(&long_text))),
            Err(GraphConditionError::LimitExceeded("text"))
        );
        let long_in_value = GraphCondition::InList {
            field: "st".to_string(),
            values: vec![text(&long_text)],
        };
        assert_eq!(
            evaluate(&long_in_value),
            Err(GraphConditionError::LimitExceeded("text"))
        );
        let fat_record: Vec<(String, ConditionValue)> = (0..129)
            .map(|index| (format!("f{index}"), integer(index)))
            .collect();
        assert_eq!(
            evaluate_condition(
                &GraphCondition::Literal(true),
                &fat_record,
                &base_policy(),
                &ConditionLimits::default()
            ),
            Err(GraphConditionError::LimitExceeded("record_fields"))
        );
        assert!(!condition_holds(
            &GraphCondition::Literal(true),
            &fat_record,
            &base_policy(),
            &ConditionLimits::default()
        ));
    }

    #[test]
    fn shape_errors() {
        assert_eq!(
            evaluate(&GraphCondition::And(vec![])),
            Err(GraphConditionError::InvalidShape("empty"))
        );
        assert_eq!(
            evaluate(&GraphCondition::Or(vec![])),
            Err(GraphConditionError::InvalidShape("empty"))
        );
        let empty_in = GraphCondition::InList {
            field: "st".to_string(),
            values: vec![],
        };
        assert_eq!(
            evaluate(&empty_in),
            Err(GraphConditionError::InvalidShape("in"))
        );
        assert_eq!(
            evaluate(&compare("", ComparisonOperator::Equal, integer(1))),
            Err(GraphConditionError::InvalidShape("field"))
        );
        let duplicate_record = make_record(&[("amt", integer(1)), ("amt", integer(2))]);
        assert_eq!(
            evaluate_condition(
                &GraphCondition::Literal(true),
                &duplicate_record,
                &base_policy(),
                &ConditionLimits::default()
            ),
            Err(GraphConditionError::InvalidShape("dup"))
        );
        let blank_key_record = vec![(String::new(), integer(1))];
        assert_eq!(
            evaluate_condition(
                &GraphCondition::Literal(true),
                &blank_key_record,
                &base_policy(),
                &ConditionLimits::default()
            ),
            Err(GraphConditionError::InvalidShape("field"))
        );
    }

    #[test]
    fn holds_only_on_ok_true() {
        assert!(condition_holds(
            &compare("amt", ComparisonOperator::Equal, integer(42)),
            &base_record(),
            &base_policy(),
            &ConditionLimits::default()
        ));
        assert!(!condition_holds(
            &compare("amt", ComparisonOperator::Equal, integer(41)),
            &base_record(),
            &base_policy(),
            &ConditionLimits::default()
        ));
        assert!(!condition_holds(
            &GraphCondition::And(vec![]),
            &base_record(),
            &base_policy(),
            &ConditionLimits::default()
        ));
    }

    #[test]
    fn json_round_trip_all_branches() {
        let condition = GraphCondition::And(vec![
            compare("amt", ComparisonOperator::GreaterThanOrEqual, integer(42)),
            GraphCondition::InList {
                field: "st".to_string(),
                values: vec![text("open"), text("paid")],
            },
            GraphCondition::IsNull {
                field: "note".to_string(),
                negated: true,
            },
            GraphCondition::Or(vec![
                GraphCondition::Literal(false),
                GraphCondition::Not(Box::new(compare(
                    "ok",
                    ComparisonOperator::Equal,
                    ConditionValue::Boolean(false),
                ))),
            ]),
        ]);
        let encoded = condition.encode_json(&ConditionLimits::default()).unwrap();
        let decoded = parse_default(&encoded).unwrap();
        assert_eq!(decoded, condition);
        assert_eq!(evaluate(&decoded), evaluate(&condition));
        let reencoded = decoded.encode_json(&ConditionLimits::default()).unwrap();
        assert_eq!(reencoded, encoded);
        assert_eq!(parse_default(&reencoded).unwrap(), condition);
    }

    #[test]
    fn json_each_kind_decodes_and_evaluates() {
        let cases: Vec<(&str, Result<bool, GraphConditionError>)> = vec![
            ("{\"kind\":\"literal\",\"value\":true}", Ok(true)),
            ("{\"kind\":\"literal\",\"value\":false}", Ok(false)),
            (
                "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":42}",
                Ok(true),
            ),
            (
                "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"lessThan\",\"value\":43}",
                Ok(true),
            ),
            (
                "{\"kind\":\"compare\",\"field\":\"st\",\"operator\":\"notEqual\",\"value\":\"paid\"}",
                Ok(true),
            ),
            (
                "{\"kind\":\"compare\",\"field\":\"ok\",\"operator\":\"equal\",\"value\":true}",
                Ok(true),
            ),
            (
                "{\"kind\":\"compare\",\"field\":\"note\",\"operator\":\"equal\",\"value\":null}",
                Ok(true),
            ),
            (
                "{\"kind\":\"in\",\"field\":\"st\",\"values\":[\"paid\",\"open\"]}",
                Ok(true),
            ),
            (
                "{\"kind\":\"isNull\",\"field\":\"note\",\"negated\":false}",
                Ok(true),
            ),
            (
                "{\"kind\":\"isNull\",\"field\":\"note\",\"negated\":true}",
                Ok(false),
            ),
            (
                "{\"kind\":\"not\",\"child\":{\"kind\":\"literal\",\"value\":false}}",
                Ok(true),
            ),
            (
                "{\"kind\":\"and\",\"children\":[{\"kind\":\"literal\",\"value\":true},{\"kind\":\"literal\",\"value\":false}]}",
                Ok(false),
            ),
            (
                "{\"kind\":\"or\",\"children\":[{\"kind\":\"literal\",\"value\":false},{\"kind\":\"literal\",\"value\":true}]}",
                Ok(true),
            ),
        ];
        for (input, expected) in cases {
            let decoded = parse_default(input).unwrap();
            assert_eq!(evaluate(&decoded), expected);
        }
    }

    #[test]
    fn json_rejects_unknown_and_script_fields_in_every_branch() {
        let inputs = [
            "{\"kind\":\"literal\",\"value\":true,\"script\":\"run()\"}",
            "{\"kind\":\"literal\",\"value\":true,\"extra\":1}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":42,\"expression\":\"amt > 1\"}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":42,\"code\":\"run()\"}",
            "{\"kind\":\"in\",\"field\":\"st\",\"values\":[\"open\"],\"eval\":\"lookup()\"}",
            "{\"kind\":\"isNull\",\"field\":\"note\",\"negated\":false,\"script\":\"run()\"}",
            "{\"kind\":\"and\",\"children\":[{\"kind\":\"literal\",\"value\":true}],\"expression\":\"x\"}",
            "{\"kind\":\"or\",\"children\":[{\"kind\":\"literal\",\"value\":true}],\"extra\":true}",
            "{\"kind\":\"not\",\"child\":{\"kind\":\"literal\",\"value\":true},\"ref\":\"secret\"}",
            "{\"kind\":\"not\",\"child\":{\"kind\":\"literal\",\"value\":true},\"$ref\":\"secret\"}",
            "{\"kind\":\"and\",\"children\":[{\"kind\":\"literal\",\"value\":true,\"script\":\"run()\"}]}",
            "{\"kind\":\"or\",\"children\":[{\"kind\":\"not\",\"child\":{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":42,\"expression\":\"x\"}}]}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":42,\"Script\":\"run()\"}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":42,\"SCRIPT\":\"run()\"}",
        ];
        for input in inputs {
            assert_eq!(parse_default(input), Err(malformed()));
        }
    }

    #[test]
    fn json_rejects_hidden_references_and_non_scalar_values() {
        let inputs = [
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":{\"field\":\"secret\"}}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":{\"$ref\":\"secret\"}}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":{\"ref\":\"secret\"}}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":{\"script\":\"run()\"}}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":[42]}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":1.5}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":1.0}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":1e2}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"eval\",\"value\":42}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":42,\"value\":42}",
            "{\"kind\":\"in\",\"field\":\"amt\",\"values\":[1,{\"field\":\"secret\"}]}",
            "{\"kind\":\"in\",\"field\":\"amt\",\"values\":[[1]]}",
            "{\"kind\":\"in\",\"field\":\"amt\",\"values\":[1.5]}",
            "{\"kind\":\"literal\",\"value\":{\"value\":true}}",
            "{\"kind\":\"literal\",\"value\":[true]}",
            "{\"kind\":\"literal\",\"value\":1}",
            "{\"kind\":\"not\",\"child\":{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":{\"field\":\"secret\"}}}",
        ];
        for input in inputs {
            assert_eq!(parse_default(input), Err(malformed()));
        }
    }

    #[test]
    fn json_rejects_duplicate_keys_in_every_branch() {
        let inputs = [
            "{\"kind\":\"literal\",\"kind\":\"literal\",\"value\":true}",
            "{\"kind\":\"literal\",\"value\":true,\"value\":false}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"field\":\"st\",\"operator\":\"equal\",\"value\":42}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"operator\":\"lessThan\",\"value\":42}",
            "{\"kind\":\"in\",\"field\":\"st\",\"values\":[\"open\"],\"values\":[\"paid\"]}",
            "{\"kind\":\"isNull\",\"field\":\"note\",\"negated\":false,\"negated\":true}",
            "{\"kind\":\"and\",\"children\":[{\"kind\":\"literal\",\"value\":true}],\"children\":[]}",
            "{\"kind\":\"not\",\"child\":{\"kind\":\"literal\",\"value\":true},\"child\":{\"kind\":\"literal\",\"value\":false}}",
            "{\"kind\":\"not\",\"child\":{\"kind\":\"literal\",\"value\":true,\"value\":false}}",
            "{\"kind\":\"and\",\"children\":[{\"kind\":\"compare\",\"field\":\"amt\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":42}]}",
        ];
        for input in inputs {
            assert_eq!(parse_default(input), Err(malformed()));
        }
    }

    #[test]
    fn json_rejects_kind_and_shape_violations() {
        let inputs = [
            "{}",
            "{\"value\":true}",
            "{\"kind\":\"Literal\",\"value\":true}",
            "{\"Kind\":\"literal\",\"value\":true}",
            "{\"kind\":\"unknown\",\"value\":true}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"value\":42}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\"}",
            "{\"kind\":\"compare\",\"operator\":\"equal\",\"value\":42}",
            "{\"kind\":\"literal\",\"value\":true,\"field\":\"amt\"}",
            "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":42,\"children\":[]}",
            "{\"kind\":\"in\",\"field\":\"st\",\"values\":[\"open\"],\"value\":\"open\"}",
            "{\"kind\":\"isNull\",\"field\":\"note\"}",
            "{\"kind\":\"and\"}",
            "{\"kind\":\"not\"}",
            "{\"kind\":\"not\",\"children\":[{\"kind\":\"literal\",\"value\":true}]}",
            "[{\"kind\":\"literal\",\"value\":true}]",
            "\"literal\"",
            "true",
            "42",
            "null",
            "",
            "not json",
            "{\"kind\":\"literal\",\"value\":true",
        ];
        for input in inputs {
            assert_eq!(parse_default(input), Err(malformed()));
        }
    }

    #[test]
    fn json_byte_limits_reject_before_parsing() {
        let tiny_byte_limits = ConditionLimits {
            max_input_bytes: 16,
            ..ConditionLimits::default()
        };
        assert_eq!(
            GraphCondition::parse_json("{\"kind\":\"literal\",\"value\":true}", &tiny_byte_limits),
            Err(GraphConditionError::LimitExceeded("bytes"))
        );
        assert_eq!(
            GraphCondition::Literal(true).encode_json(&tiny_byte_limits),
            Err(GraphConditionError::LimitExceeded("bytes"))
        );
        let padded = format!("{}   ", "{\"kind\":\"literal\",\"value\":true}");
        assert_eq!(parse_default(&padded), Ok(GraphCondition::Literal(true)));
    }

    #[test]
    fn json_malicious_nested_input_hits_depth_limit() {
        let mut deeply_nested = String::new();
        for _ in 0..100 {
            deeply_nested.push_str("{\"kind\":\"not\",\"child\":");
        }
        deeply_nested.push_str("{\"kind\":\"literal\",\"value\":true}");
        for _ in 0..100 {
            deeply_nested.push('}');
        }
        assert_eq!(
            parse_default(&deeply_nested),
            Err(GraphConditionError::LimitExceeded("depth"))
        );
        let mut moderately_nested = String::new();
        for _ in 0..20 {
            moderately_nested.push_str("{\"kind\":\"not\",\"child\":");
        }
        moderately_nested.push_str("{\"kind\":\"literal\",\"value\":true}");
        for _ in 0..20 {
            moderately_nested.push('}');
        }
        assert_eq!(
            parse_default(&moderately_nested),
            Err(GraphConditionError::LimitExceeded("depth"))
        );
        let brackets_in_text =
            "{\"kind\":\"compare\",\"field\":\"st\",\"operator\":\"equal\",\"value\":\"[[{{}}]]\"}";
        let decoded_brackets = parse_default(brackets_in_text).unwrap();
        assert_eq!(evaluate(&decoded_brackets), Ok(false));
    }

    #[test]
    fn json_nested_and_within_depth_limit_parses() {
        let mut nested_and = String::new();
        for _ in 0..10 {
            nested_and.push_str("{\"kind\":\"and\",\"children\":[");
        }
        nested_and.push_str("{\"kind\":\"literal\",\"value\":true}");
        for _ in 0..10 {
            nested_and.push_str("]}");
        }
        let decoded = parse_default(&nested_and).unwrap();
        assert_eq!(evaluate(&decoded), Ok(true));
    }

    #[test]
    fn json_list_node_text_and_shape_limits() {
        let tiny_child_limits = ConditionLimits {
            max_children: 1,
            ..ConditionLimits::default()
        };
        assert_eq!(
            GraphCondition::parse_json(
                "{\"kind\":\"and\",\"children\":[{\"kind\":\"literal\",\"value\":true},{\"kind\":\"literal\",\"value\":true}]}",
                &tiny_child_limits
            ),
            Err(GraphConditionError::LimitExceeded("children"))
        );
        let tiny_value_limits = ConditionLimits {
            max_in_values: 1,
            ..ConditionLimits::default()
        };
        assert_eq!(
            GraphCondition::parse_json(
                "{\"kind\":\"in\",\"field\":\"amt\",\"values\":[1,2]}",
                &tiny_value_limits
            ),
            Err(GraphConditionError::LimitExceeded("in_values"))
        );
        let tiny_node_limits = ConditionLimits {
            max_nodes: 2,
            ..ConditionLimits::default()
        };
        assert_eq!(
            GraphCondition::parse_json(
                "{\"kind\":\"and\",\"children\":[{\"kind\":\"literal\",\"value\":true},{\"kind\":\"literal\",\"value\":true},{\"kind\":\"literal\",\"value\":true}]}",
                &tiny_node_limits
            ),
            Err(GraphConditionError::LimitExceeded("nodes"))
        );
        let long_text_input = format!(
            "{{\"kind\":\"compare\",\"field\":\"st\",\"operator\":\"equal\",\"value\":\"{}\"}}",
            "x".repeat(300)
        );
        assert_eq!(
            parse_default(&long_text_input),
            Err(GraphConditionError::LimitExceeded("text"))
        );
        let long_field_input = format!(
            "{{\"kind\":\"compare\",\"field\":\"{}\",\"operator\":\"equal\",\"value\":1}}",
            "f".repeat(300)
        );
        assert_eq!(
            parse_default(&long_field_input),
            Err(GraphConditionError::LimitExceeded("text"))
        );
        assert_eq!(
            parse_default("{\"kind\":\"and\",\"children\":[]}"),
            Err(GraphConditionError::InvalidShape("empty"))
        );
        assert_eq!(
            parse_default("{\"kind\":\"or\",\"children\":[]}"),
            Err(GraphConditionError::InvalidShape("empty"))
        );
        assert_eq!(
            parse_default("{\"kind\":\"in\",\"field\":\"st\",\"values\":[]}"),
            Err(GraphConditionError::InvalidShape("in"))
        );
        assert_eq!(
            parse_default(
                "{\"kind\":\"compare\",\"field\":\"\",\"operator\":\"equal\",\"value\":1}"
            ),
            Err(GraphConditionError::InvalidShape("field"))
        );
        let mut many_children_input = String::from("{\"kind\":\"and\",\"children\":[");
        for index in 0..33 {
            if index > 0 {
                many_children_input.push(',');
            }
            many_children_input.push_str("{\"kind\":\"literal\",\"value\":true}");
        }
        many_children_input.push_str("]}");
        assert_eq!(
            parse_default(&many_children_input),
            Err(GraphConditionError::LimitExceeded("children"))
        );
    }

    #[test]
    fn json_replay_is_deterministic_and_trailing_data_rejected() {
        let input = "  { \"value\" : true , \"kind\" : \"literal\" }  ";
        let first = parse_default(input).unwrap();
        let second = parse_default(input).unwrap();
        assert_eq!(first, second);
        let encoded_first = first.encode_json(&ConditionLimits::default()).unwrap();
        let encoded_second = second.encode_json(&ConditionLimits::default()).unwrap();
        assert_eq!(encoded_first, encoded_second);
        assert_eq!(encoded_first, "{\"kind\":\"literal\",\"value\":true}");
        let replayed = parse_default(&encoded_first).unwrap();
        assert_eq!(replayed, first);
        let reencoded = replayed.encode_json(&ConditionLimits::default()).unwrap();
        assert_eq!(reencoded, encoded_first);
        let shuffled_compare =
            "{\"value\":42,\"operator\":\"equal\",\"field\":\"amt\",\"kind\":\"compare\"}";
        assert_eq!(
            parse_default(shuffled_compare),
            Ok(compare("amt", ComparisonOperator::Equal, integer(42)))
        );
        assert_eq!(
            parse_default(
                "{\"kind\":\"literal\",\"value\":true} {\"kind\":\"literal\",\"value\":false}"
            ),
            Err(malformed())
        );
        assert_eq!(
            parse_default("{\"kind\":\"literal\",\"value\":true} garbage"),
            Err(malformed())
        );
        assert_eq!(
            parse_default(
                "{\"kind\":\"literal\",\"value\":true}{\"kind\":\"literal\",\"value\":true}"
            ),
            Err(malformed())
        );
    }

    #[test]
    fn json_invalid_branch_under_negation_stays_invalid() {
        let scripted_under_not = "{\"kind\":\"not\",\"child\":{\"kind\":\"and\",\"children\":[{\"kind\":\"literal\",\"value\":true},{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":42,\"script\":\"run()\"}]}}";
        assert_eq!(parse_default(scripted_under_not), Err(malformed()));
        let hidden_ref_under_not = "{\"kind\":\"not\",\"child\":{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":{\"field\":\"secret\"}}}";
        assert_eq!(parse_default(hidden_ref_under_not), Err(malformed()));
        let denied_under_not =
            parse_default("{\"kind\":\"not\",\"child\":{\"kind\":\"compare\",\"field\":\"secret\",\"operator\":\"equal\",\"value\":1}}")
                .unwrap();
        assert_eq!(evaluate(&denied_under_not), Err(denied("secret")));
        assert!(!condition_holds(
            &denied_under_not,
            &base_record(),
            &base_policy(),
            &ConditionLimits::default()
        ));
        let denied_deep_under_not = parse_default(
            "{\"kind\":\"not\",\"child\":{\"kind\":\"and\",\"children\":[{\"kind\":\"literal\",\"value\":true},{\"kind\":\"compare\",\"field\":\"secret\",\"operator\":\"equal\",\"value\":1}]}}",
        )
        .unwrap();
        assert_eq!(evaluate(&denied_deep_under_not), Err(denied("secret")));
        let denied_under_or_true = parse_default(
            "{\"kind\":\"or\",\"children\":[{\"kind\":\"literal\",\"value\":true},{\"kind\":\"not\",\"child\":{\"kind\":\"compare\",\"field\":\"secret\",\"operator\":\"equal\",\"value\":1}}]}",
        )
        .unwrap();
        assert_eq!(evaluate(&denied_under_or_true), Err(denied("secret")));
        let valid_under_not =
            parse_default("{\"kind\":\"not\",\"child\":{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":42}}")
                .unwrap();
        assert_eq!(evaluate(&valid_under_not), Ok(false));
        let double_negated_denied = parse_default(
            "{\"kind\":\"not\",\"child\":{\"kind\":\"not\",\"child\":{\"kind\":\"in\",\"field\":\"secret\",\"values\":[1]}}}",
        )
        .unwrap();
        assert_eq!(evaluate(&double_negated_denied), Err(denied("secret")));
    }

    #[test]
    fn json_integer_bounds_are_strict() {
        assert_eq!(
            parse_default(
                "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":9223372036854775807}"
            ),
            Ok(compare("amt", ComparisonOperator::Equal, integer(i64::MAX)))
        );
        assert_eq!(
            parse_default(
                "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":-9223372036854775808}"
            ),
            Ok(compare("amt", ComparisonOperator::Equal, integer(i64::MIN)))
        );
        assert_eq!(
            parse_default(
                "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":9223372036854775808}"
            ),
            Err(malformed())
        );
        assert_eq!(
            parse_default(
                "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":-9223372036854775809}"
            ),
            Err(malformed())
        );
        assert_eq!(
            parse_default(
                "{\"kind\":\"compare\",\"field\":\"amt\",\"operator\":\"equal\",\"value\":-1}"
            ),
            Ok(compare("amt", ComparisonOperator::Equal, integer(-1)))
        );
    }

    #[test]
    fn validate_checks_policy_without_evaluating() {
        let limits = ConditionLimits::default();
        let mismatched = compare("amt", ComparisonOperator::Equal, text("42"));
        assert_eq!(
            validate_condition(&mismatched, &base_policy(), &limits),
            Ok(())
        );
        assert_eq!(
            evaluate(&mismatched),
            Err(GraphConditionError::TypeMismatch("amt".to_string()))
        );
        let absent = compare("note", ComparisonOperator::Equal, integer(1));
        assert_eq!(validate_condition(&absent, &base_policy(), &limits), Ok(()));
        assert_eq!(
            validate_condition(
                &compare("secret", ComparisonOperator::Equal, integer(1)),
                &base_policy(),
                &limits
            ),
            Err(denied("secret"))
        );
        let hidden = GraphCondition::Or(vec![
            GraphCondition::Literal(true),
            GraphCondition::Not(Box::new(compare(
                "secret",
                ComparisonOperator::Equal,
                integer(1),
            ))),
        ]);
        assert_eq!(
            validate_condition(&hidden, &base_policy(), &limits),
            Err(denied("secret"))
        );
        assert_eq!(
            validate_condition(
                &compare("ghost", ComparisonOperator::Equal, integer(1)),
                &base_policy(),
                &limits
            ),
            Err(denied("ghost"))
        );
        let both_policy = ConditionFieldPolicy::new(&["amt"]).with_denied(&["amt"]);
        assert_eq!(
            validate_condition(&mismatched, &both_policy, &limits),
            Err(denied("amt"))
        );
        let empty_policy = ConditionFieldPolicy::new(&[]);
        assert_eq!(
            validate_condition(&GraphCondition::Literal(true), &empty_policy, &limits),
            Ok(())
        );
        assert_eq!(
            validate_condition(&mismatched, &empty_policy, &limits),
            Err(denied("amt"))
        );
    }

    #[test]
    fn validate_enforces_limits_without_record() {
        let limits = ConditionLimits::default();
        let mut deep_condition = GraphCondition::Literal(true);
        for _ in 0..20 {
            deep_condition = GraphCondition::Not(Box::new(deep_condition));
        }
        assert_eq!(
            validate_condition(&deep_condition, &base_policy(), &limits),
            Err(GraphConditionError::LimitExceeded("depth"))
        );
        let long_text = "x".repeat(257);
        assert_eq!(
            validate_condition(
                &compare("st", ComparisonOperator::Equal, text(&long_text)),
                &base_policy(),
                &limits
            ),
            Err(GraphConditionError::LimitExceeded("text"))
        );
        assert_eq!(
            validate_condition(&GraphCondition::And(vec![]), &base_policy(), &limits),
            Err(GraphConditionError::InvalidShape("empty"))
        );
        assert_eq!(
            validate_condition(
                &GraphCondition::InList {
                    field: "st".to_string(),
                    values: vec![],
                },
                &base_policy(),
                &limits
            ),
            Err(GraphConditionError::InvalidShape("in"))
        );
    }
}
