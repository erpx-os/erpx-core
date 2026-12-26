//! Pure Workflow command-to-flow routing classification. This is a selector
//! only; the caller must still resolve current IAM/purchase/record authority.
use serde_json::Value;

use super::graph_action::PublishedAction;
use super::routing_attention::FlowKind;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowCommandTarget {
    pub kind: String,
    pub id: String,
    pub action: String,
}

impl FlowCommandTarget {
    pub fn rehydrate(
        kind: &str,
        id: &str,
        action: &str,
        schema_version: u32,
        published: &PublishedAction,
    ) -> Option<Self> {
        if id.is_empty()
            || denied_action(action)
            || FlowKind::parse(kind) != Some(published.owner())
            || action != published.name()
            || schema_version == 0
            || schema_version != published.schema_version()
        {
            return None;
        }
        Some(Self {
            kind: kind.to_owned(),
            id: id.to_owned(),
            action: action.to_owned(),
        })
    }
}

const EXCLUDED_OPERATIONS: &[&str] = &[
    "record.archive",
    "record.mention",
    "record.reference",
    "record.suggestion",
    "record.suggestion.decide",
];
const EXCLUDED_ACTIONS: &[&str] = &[
    "create",
    "update",
    "revise",
    "attachment.remove",
    "ai",
    "post.reverse",
    "recalculate",
    "review-export",
    "schedule",
    "delegate",
    "delegate-revoke",
    "reverse",
];
const EXCLUDED_PREFIXES: &[&str] = &[
    "ai.",
    "payment.",
    "mapping.",
    "correction.",
    "adjustment.",
    "final-pay.",
    "advance.",
    "accrual.",
];

const RULES: &[(&str, &str)] = &[
    ("expense.", "expense"),
    ("leave.", "leave"),
    ("task.", "staff_task"),
    ("employee.request.", "request"),
    ("inventory.count.", "stock_count"),
    ("inventory.transfer.", "transfer"),
    ("commerce.order.", "order"),
    ("commerce.invoice.settle", "invoice"),
    ("finance.invoice.post", "invoice"),
    ("finance.journal.post", "journal"),
    ("people.payroll.", "payroll"),
    ("record.", "record"),
];

fn excluded_action(action: &str) -> bool {
    EXCLUDED_ACTIONS.contains(&action)
        || EXCLUDED_PREFIXES
            .iter()
            .any(|prefix| action.starts_with(prefix))
}

fn denied_action(action: &str) -> bool {
    action.is_empty()
        || excluded_action(action)
        || action.split('.').any(|segment| {
            segment.is_empty()
                || EXCLUDED_ACTIONS.contains(&segment)
                || EXCLUDED_PREFIXES
                    .iter()
                    .any(|prefix| prefix.strip_suffix('.') == Some(segment))
        })
}

fn js_number(number: &serde_json::Number) -> String {
    match number.as_f64() {
        Some(value) if value.is_nan() => "NaN".to_owned(),
        Some(value) if value.is_infinite() => {
            if value > 0.0 {
                "Infinity".to_owned()
            } else {
                "-Infinity".to_owned()
            }
        }
        Some(0.0) => "0".to_owned(),
        Some(value) => {
            let mut buffer = ryu_js::Buffer::new();
            buffer.format_finite(value).to_owned()
        }
        None => number.to_string(),
    }
}

fn js_array_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => js_number(number),
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(js_array_text)
            .collect::<Vec<String>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

fn js_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => js_number(number),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(js_array_text)
            .collect::<Vec<String>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
    }
}

/// Mirror `flowCommandTarget(operation,id,input)`. No label or HTTP data is
/// trusted as authority; an unknown operation returns `None`.
pub fn flow_command_target(
    operation: &str,
    id: &str,
    input: Option<&Value>,
) -> Option<FlowCommandTarget> {
    if operation.starts_with("leave.self.")
        || operation.starts_with("leave.policy.")
        || operation.starts_with("leave.cancellation")
        || EXCLUDED_OPERATIONS.contains(&operation)
    {
        return None;
    }
    if operation == "finance.service-no-charge.confirm" {
        return Some(FlowCommandTarget {
            kind: "invoice".into(),
            id: id.into(),
            action: "post".into(),
        });
    }
    let (prefix, kind) = RULES.iter().find(|(prefix, _)| {
        if prefix.ends_with('.') {
            operation.starts_with(prefix)
        } else {
            operation == *prefix
        }
    })?;
    let mut action = if prefix.ends_with('.') {
        operation[prefix.len()..].to_owned()
    } else {
        operation
            .rsplit_once('.')
            .map_or_else(|| operation.to_owned(), |(_, action)| action.to_owned())
    };
    if action == "transition"
        && let Some(input) = input
        && matches!(input, Value::Object(_) | Value::Array(_))
    {
        action = match input {
            Value::Object(values) => js_string(values.get("action")),
            _ => String::new(),
        };
    }
    if denied_action(&action) {
        return None;
    }
    Some(FlowCommandTarget {
        kind: (*kind).into(),
        id: id.into(),
        action,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn target(kind: &str, id: &str, action: &str) -> Option<FlowCommandTarget> {
        Some(FlowCommandTarget {
            kind: kind.to_owned(),
            id: id.to_owned(),
            action: action.to_owned(),
        })
    }

    #[test]
    fn routing_matches_typescript_classification() {
        let cases: Vec<(&str, &str, Option<Value>, Option<FlowCommandTarget>)> = vec![
            (
                "expense.submit",
                "e1",
                None,
                target("expense", "e1", "submit"),
            ),
            (
                "expense.transition",
                "e1",
                Some(json!({"action": "approve"})),
                target("expense", "e1", "approve"),
            ),
            ("expense.transition", "e1", Some(json!({})), None),
            (
                "expense.transition",
                "e1",
                Some(json!({"action": null})),
                None,
            ),
            (
                "expense.transition",
                "e1",
                Some(json!({"action": 123})),
                target("expense", "e1", "123"),
            ),
            (
                "expense.transition",
                "e1",
                Some(json!({"action": true})),
                target("expense", "e1", "true"),
            ),
            (
                "expense.transition",
                "e1",
                Some(json!({"action": ["approve", "x"]})),
                target("expense", "e1", "approve,x"),
            ),
            (
                "expense.transition",
                "e1",
                Some(json!({"action": ["approve", null]})),
                target("expense", "e1", "approve,"),
            ),
            (
                "expense.transition",
                "e1",
                Some(json!({"action": {"x": 1}})),
                target("expense", "e1", "[object Object]"),
            ),
            ("expense.transition", "e1", Some(json!([])), None),
            (
                "expense.transition",
                "e1",
                None,
                target("expense", "e1", "transition"),
            ),
            ("leave.submit", "l1", None, target("leave", "l1", "submit")),
            ("leave.self.submit", "l1", None, None),
            ("leave.cancellation.approve", "l1", None, None),
            (
                "task.transition",
                "t1",
                Some(json!({"action": "complete"})),
                target("staff_task", "t1", "complete"),
            ),
            (
                "employee.request.submit",
                "r1",
                None,
                target("request", "r1", "submit"),
            ),
            (
                "inventory.count.approve",
                "c1",
                None,
                target("stock_count", "c1", "approve"),
            ),
            (
                "inventory.transfer.dispatch",
                "x1",
                None,
                target("transfer", "x1", "dispatch"),
            ),
            (
                "commerce.order.fulfill",
                "o1",
                None,
                target("order", "o1", "fulfill"),
            ),
            (
                "commerce.invoice.settle",
                "i1",
                None,
                target("invoice", "i1", "settle"),
            ),
            (
                "finance.invoice.post",
                "i1",
                None,
                target("invoice", "i1", "post"),
            ),
            (
                "finance.journal.post",
                "j1",
                None,
                target("journal", "j1", "post"),
            ),
            (
                "finance.service-no-charge.confirm",
                "i1",
                None,
                target("invoice", "i1", "post"),
            ),
            (
                "people.payroll.approve",
                "p1",
                None,
                target("payroll", "p1", "approve"),
            ),
            (
                "record.transition",
                "rec1",
                Some(json!({"action": "submit"})),
                target("record", "rec1", "submit"),
            ),
            ("finance.invoice.post.post", "i1", None, None),
            ("finance.invoice.postXYZ", "i1", None, None),
            ("commerce.invoice.settle.post", "i1", None, None),
            ("commerce.invoice.settleXYZ", "i1", None, None),
            ("finance.journal.post.evil", "j1", None, None),
            ("finance.journal.postXYZ", "j1", None, None),
            ("record.reference", "rec1", None, None),
            ("record.suggestion.decide", "rec1", None, None),
            ("commerce.order.create", "o1", None, None),
            ("commerce.order.payment.capture", "o1", None, None),
            ("unknown.operation", "u1", None, None),
            ("expense.", "e1", None, None),
            ("expense.submit.", "e1", None, None),
            ("expense..submit", "e1", None, None),
            ("expense.foo.create", "e1", None, None),
            ("expense.create.review", "e1", None, None),
            ("expense.foo.payment.capture", "e1", None, None),
            ("expense.payment", "e1", None, None),
            (
                "expense.transition",
                "e1",
                Some(json!({"action": "foo.create"})),
                None,
            ),
            (
                "expense.transition",
                "e1",
                Some(json!({"action": "approve."})),
                None,
            ),
            (
                "expense.transition",
                "e1",
                Some(json!({"action": "approve"})),
                target("expense", "e1", "approve"),
            ),
        ];
        for (operation, id, input, expected) in cases {
            assert_eq!(
                flow_command_target(operation, id, input.as_ref()),
                expected,
                "{operation}"
            );
        }
    }

    #[test]
    fn rehydrate_validates_owner_and_version_binding() {
        let published = PublishedAction::new(
            FlowKind::Invoice,
            "post",
            1,
            vec![],
            vec![],
            vec!["finance.write".to_owned()],
            true,
        )
        .unwrap();
        assert_eq!(
            FlowCommandTarget::rehydrate("invoice", "i1", "post", 1, &published),
            target("invoice", "i1", "post")
        );
        for (kind, id, action, version) in [
            ("journal", "i1", "post", 1),
            ("landed_cost", "i1", "post", 1),
            ("invoice", "", "post", 1),
            ("invoice", "i1", "settle", 1),
            ("invoice", "i1", "create", 1),
            ("invoice", "i1", "payment.capture", 1),
            ("invoice", "i1", "post", 0),
            ("invoice", "i1", "post", 2),
        ] {
            assert_eq!(
                FlowCommandTarget::rehydrate(kind, id, action, version, &published),
                None,
                "{kind} {action} v{version}"
            );
        }
    }
}
