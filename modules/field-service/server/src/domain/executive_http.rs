//! Pure Field executive readback facts and invariants.
//!
//! This module performs no SQL, no HTTP and no I/O. It pins the exact
//! `{context,data}` envelope the retained executive route returned: an access
//! probe carries only `data.available`, an evidence page only
//! `data.evidence`, and an aggregate read `data.raw` plus `data.sources`.
use serde_json::Value;

fn text(value: &Value) -> bool {
    value.as_str().is_some_and(|value| !value.is_empty())
}
fn optional_text(value: &Value) -> bool {
    value.is_null() || value.as_str().is_some()
}
fn raw_row_valid(row: &Value) -> bool {
    let Some(row) = row.as_object() else {
        return false;
    };
    let known = ["label", "value", "numerator", "denominator"];
    row.len() <= known.len()
        && known.iter().all(|key| match row.get(*key) {
            Some(value) => {
                if *key == "label" {
                    text(value)
                } else {
                    // Aggregate rows omit the inapplicable fields entirely;
                    // a present field must be a string counter.
                    optional_text(value) && !value.is_null()
                }
            }
            None => *key != "label",
        })
}
fn evidence_row_valid(row: &Value) -> bool {
    let Some(row) = row.as_object() else {
        return false;
    };
    row.len() == 5
        && text(&row["id"])
        && text(&row["status"])
        && (row["scheduled_at"].is_null() || row["scheduled_at"].is_number())
        && (row["visit_completed_at"].is_null() || row["visit_completed_at"].is_number())
        && row["version"].is_number()
}

/// Witness over one already-executed owner executive read. It never
/// constructs a row, label or total.
pub struct FieldExecutiveReadbackWitness<'a> {
    pub value: &'a Value,
}

impl FieldExecutiveReadbackWitness<'_> {
    pub fn is_valid(&self) -> bool {
        let value = self.value;
        let Some(top) = value.as_object() else {
            return false;
        };
        if top.len() != 2
            || !top.get("context").is_some_and(Value::is_object)
            || !top.get("data").is_some_and(Value::is_object)
        {
            return false;
        }
        let data = &value["data"];
        let keys: Vec<&str> = data
            .as_object()
            .map(|object| object.keys().map(String::as_str).collect())
            .unwrap_or_default();
        match keys.as_slice() {
            ["available"] => data["available"].is_boolean(),
            ["evidence"] => data["evidence"]
                .as_array()
                .is_some_and(|rows| rows.iter().all(evidence_row_valid)),
            ["raw", "sources"] => {
                data["raw"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().all(raw_row_valid))
                    && data["sources"].is_array()
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn valid(data: Value) -> Value {
        json!({"data": data, "context": {"userId": "u1"}})
    }
    fn admitted(value: Value) -> bool {
        FieldExecutiveReadbackWitness { value: &value }.is_valid()
    }

    #[test]
    fn exact_envelopes_are_admitted() {
        assert!(admitted(valid(json!({"available": true}))));
        assert!(admitted(valid(
            json!({"evidence": [{"id": "o1", "scheduled_at": 1, "visit_completed_at": null, "status": "scheduled", "version": 1}]})
        )));
        assert!(admitted(valid(
            json!({"raw": [{"label": "Open", "value": "2"}], "sources": []})
        )));
        assert!(admitted(valid(
            json!({"raw": [{"label": "Field visits", "numerator": "1", "denominator": "2"}], "sources": []})
        )));
    }

    #[test]
    fn drifted_envelopes_are_rejected() {
        assert!(!admitted(json!({"data": {"available": true}})));
        assert!(!admitted(valid(json!({"available": "yes"}))));
        assert!(!admitted(valid(json!({"evidence": [], "raw": []}))));
        assert!(!admitted(valid(
            json!({"raw": [{"value": "1"}], "sources": []})
        )));
        assert!(!admitted(valid(json!({"raw": [], "sources": {}}))));
        assert!(!admitted(
            json!({"data": {"available": true}, "context": {}, "extra": 1})
        ));
    }
}
