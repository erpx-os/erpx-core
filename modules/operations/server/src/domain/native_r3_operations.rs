//! Pure parity for the exact-path Operations route
//! (`GET|POST /api/v1/holdings/{holdingSlug}/operations`).
//!
//! Mirrors the retained Next handler
//! (`products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/operations/route.ts`):
//! the POST prelude order (present-Origin mismatch → key → JSON → entity),
//! the field-routing classifier (string-id lookups, then create shapes),
//! the GET detail-miss field-service fallback gate, the native receipt
//! expectation (`commandExpectation`/`matchesOperationsReceipt` in
//! `modules/operations/ui/src/adapters/server/native-operations.ts` and
//! `modules/field-service/ui/src/adapters/server/native-parts-setup.ts`),
//! and the browser envelope (transport `context` stripped).

use serde_json::Value;

/// Exact public path served by the native R3 Operations router.
pub const OPERATIONS_PATH: &str = "/api/v1/holdings/{holding_slug}/operations";

/// Module slug gating the GET detail-miss field-service fallback.
pub const FIELD_SERVICE_MODULE: &str = "field_service";

/// Source kind owned by the native Field Operations contract.
pub const FIELD_SERVICE_ORDER: &str = "field_service_order";

/// Retained POST body bound (`boundedCommandBody`): over this many bytes the
/// handler fails `422 VALIDATION_FAILED` before parsing.
pub const BODY_LIMIT: usize = 64 * 1024;

/// POST prelude failures, in retained handler order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreludeError {
    /// `Origin` header present and not the public origin → 403.
    OriginForbidden,
    /// Missing `Idempotency-Key` → 422.
    KeyRequired,
    /// Body over the bound → 422 (checked while reading, after the key gate).
    BodyTooLarge,
    /// Unparseable JSON → 422.
    InvalidJson,
    /// Missing/unknown `entity` → 422.
    EntityRequired,
}

/// First half of the retained POST prelude: a present-but-mismatched
/// `Origin` fails before the key check; an absent `Origin` passes here and
/// is re-checked strictly on the field-owned branch only.
pub fn prelude_origin(origin: Option<&str>, public_origin: &str) -> Result<(), PreludeError> {
    match origin {
        Some(value) if value != public_origin => Err(PreludeError::OriginForbidden),
        _ => Ok(()),
    }
}

/// Key gate: the retained handler rejects a missing key before reading the
/// body or resolving the work context.
#[cfg(test)]
pub fn prelude_key(key: Option<&str>) -> Result<(), PreludeError> {
    match key {
        Some(value) if !value.is_empty() => Ok(()),
        _ => Err(PreludeError::KeyRequired),
    }
}

/// Which owner executes one POST command, exactly as the retained handler
/// classifies it. String-`id` commands resolve through the routing reads;
/// creates classify on their source shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FieldRouting {
    /// `entity:"exception"` with a string `id`: field-owned when the stored
    /// exception's `source_kind` is `field_service_order`.
    LookupException(String),
    /// `entity:"policy"` with a string `id`: field-owned when the stored
    /// policy is field-only (`fieldOnlyPolicy`).
    LookupPolicy(String),
    /// Create shape classified field-owned without a lookup: a policy whose
    /// `sourceKinds` merely *contains* `field_service_order` (mixed lists
    /// included), or an exception whose `source.kind` is
    /// `field_service_order`.
    FieldCreate,
    /// Everything else stays with the Operations owner command.
    Operations,
}

/// Classify the routing fact for a parsed command object. The caller has
/// already applied the entity gate (`policy`/`exception` present).
pub fn classify_routing(input: &Value) -> FieldRouting {
    let entity = input.get("entity").and_then(Value::as_str);
    if let Some(id) = input.get("id").and_then(Value::as_str) {
        return match entity {
            Some("policy") => FieldRouting::LookupPolicy(id.to_owned()),
            Some("exception") => FieldRouting::LookupException(id.to_owned()),
            _ => FieldRouting::Operations,
        };
    }
    match entity {
        Some("policy") => match input.get("sourceKinds").and_then(Value::as_array) {
            Some(kinds)
                if kinds
                    .iter()
                    .any(|kind| kind.as_str() == Some(FIELD_SERVICE_ORDER)) =>
            {
                FieldRouting::FieldCreate
            }
            _ => FieldRouting::Operations,
        },
        Some("exception") => {
            let kind = input
                .get("source")
                .and_then(|source| source.get("kind"))
                .and_then(Value::as_str);
            if kind == Some(FIELD_SERVICE_ORDER) {
                FieldRouting::FieldCreate
            } else {
                FieldRouting::Operations
            }
        }
        _ => FieldRouting::Operations,
    }
}

/// GET fallback gate: the retained handler falls back to the Field
/// Operations detail only on a native `404` for a record id when the actor
/// holds the `field_service` module.
pub fn get_field_fallback(has_id: bool, detail_not_found: bool, modules: &[String]) -> bool {
    has_id && detail_not_found && modules.iter().any(|module| module == FIELD_SERVICE_MODULE)
}

/// Module slugs from a validated native work-context object.
#[cfg(test)]
pub fn context_modules(context: &Value) -> Vec<String> {
    match context.get("modules").and_then(Value::as_array) {
        Some(modules) => modules
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        None => Vec::new(),
    }
}

/// The receipt a field-owned command must return, mirroring
/// `commandExpectation` in the native Operations client.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReceiptExpectation {
    pub id: String,
    pub statuses: Vec<&'static str>,
    pub version: i64,
}

const POLICY_CHANGE_STATUSES: &[(&str, &str)] = &[
    ("publish", "published"),
    ("reject", "rejected"),
    ("retire", "retired"),
];

const EXCEPTION_CHANGE_STATUSES: &[(&str, &[&str])] = &[
    ("acknowledge", &["acknowledged"]),
    ("start", &["in_progress"]),
    ("resolve", &["awaiting_review"]),
    ("approve", &["resolved"]),
    ("reject", &["in_progress"]),
    ("close", &["closed"]),
    ("reopen", &["in_progress"]),
    (
        "assign",
        &["open", "acknowledged", "in_progress", "escalated"],
    ),
    (
        "prioritize",
        &["open", "acknowledged", "in_progress", "escalated"],
    ),
    ("escalate", &["escalated"]),
    ("cancel", &["cancelled"]),
];

fn identifier(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    if text.is_empty() || text.chars().count() > 200 {
        return None;
    }
    Some(text.to_owned())
}

fn positive_integer(value: Option<&Value>) -> Option<i64> {
    let number = value?.as_i64()?;
    (number >= 1).then_some(number)
}

fn non_empty_reason(value: Option<&Value>) -> bool {
    match value.and_then(Value::as_str) {
        Some(text) => text.trim().chars().count() >= 3 && text.chars().count() <= 4000,
        None => false,
    }
}

/// Expected receipt for one command body + idempotency key. `None` is the
/// client's `NATIVE_OPERATIONS_REQUEST_INVALID` outcome: the body is not a
/// well-formed Operations command at all.
pub fn expected_receipt(input: &Value, key: &str) -> Option<ReceiptExpectation> {
    let entity = input.get("entity").and_then(Value::as_str)?;
    let id = input.get("id");
    if entity == "policy" {
        if id.is_none() {
            let kinds = input.get("sourceKinds").and_then(Value::as_array)?;
            let valid = input.get("area").and_then(Value::as_str).is_some()
                && input.get("name").and_then(Value::as_str).is_some()
                && positive_integer(input.get("targetMinutes")).is_some()
                && (1..=7).contains(&kinds.len())
                && kinds.iter().all(Value::is_string);
            return valid.then(|| ReceiptExpectation {
                id: format!("queue-policy-{key}"),
                statuses: vec!["draft"],
                version: 1,
            });
        }
        let action = input.get("action").and_then(Value::as_str)?;
        let status = POLICY_CHANGE_STATUSES
            .iter()
            .find(|(name, _)| *name == action)
            .map(|(_, status)| *status)?;
        let expected = positive_integer(input.get("expectedVersion"))?;
        if !non_empty_reason(input.get("reason")) {
            return None;
        }
        return Some(ReceiptExpectation {
            id: identifier(id)?,
            statuses: vec![status],
            version: expected + 1,
        });
    }
    if entity == "exception" {
        if id.is_none() {
            let source = input.get("source")?;
            const SOURCES: &[&str] = &[
                "commerce_order",
                "support_ticket",
                "staff_task",
                "pos_sale",
                "pms_record",
                "asset",
                // The field-owned create carries the field source kind; the
                // native Operations client only ever sees non-field creates,
                // but the receipt shape is identical.
                FIELD_SERVICE_ORDER,
            ];
            let title = input.get("title").and_then(Value::as_str)?;
            let issue = input.get("issue").and_then(Value::as_str)?;
            let valid = SOURCES.contains(&source.get("kind").and_then(Value::as_str).unwrap_or(""))
                && identifier(source.get("id")).is_some()
                && positive_integer(source.get("version")).is_some()
                && identifier(input.get("policyId")).is_some()
                && positive_integer(input.get("policyVersion")).is_some()
                && identifier(input.get("ownerId")).is_some()
                && title.trim().chars().count() >= 3
                && title.chars().count() <= 160
                && issue.trim().chars().count() >= 3
                && issue.chars().count() <= 4000;
            return valid.then(|| ReceiptExpectation {
                id: format!("operations-exception-{key}"),
                statuses: vec!["open"],
                version: 1,
            });
        }
        let action = input.get("action").and_then(Value::as_str)?;
        let statuses = EXCEPTION_CHANGE_STATUSES
            .iter()
            .find(|(name, _)| *name == action)
            .map(|(_, statuses)| *statuses)?;
        let expected = positive_integer(input.get("expectedVersion"))?;
        if !non_empty_reason(input.get("reason")) {
            return None;
        }
        return Some(ReceiptExpectation {
            id: identifier(id)?,
            statuses: statuses.to_vec(),
            version: expected + 1,
        });
    }
    None
}

/// Whether a field-owned reply is exactly the expected `{id,status,version}`
/// receipt (`matchesOperationsReceipt`).
pub fn receipt_matches(expectation: &ReceiptExpectation, reply: &Value) -> bool {
    let Some(object) = reply.as_object() else {
        return false;
    };
    object.len() == 3
        && object.get("id").and_then(Value::as_str) == Some(expectation.id.as_str())
        && object
            .get("status")
            .and_then(Value::as_str)
            .is_some_and(|status| expectation.statuses.contains(&status))
        && object.get("version").and_then(Value::as_i64) == Some(expectation.version)
}

/// Merge the field workspace + detail into the browser detail shape,
/// exactly as the retained handler composes it: workspace fields, the
/// detail row with its native `source` grafted on, then history and the
/// write/review flags. Returns `None` when either payload is malformed.
pub fn merge_field_detail(mut workspace: Value, detail: &Value) -> Option<Value> {
    let workspace_object = workspace.as_object_mut()?;
    let row = detail.get("row")?.as_object()?;
    let mut merged_row = row.clone();
    merged_row.insert("source".to_owned(), detail.get("source")?.clone());
    workspace_object.insert("row".to_owned(), Value::Object(merged_row));
    workspace_object.insert("history".to_owned(), detail.get("history")?.clone());
    workspace_object.insert("canWrite".to_owned(), detail.get("canWrite")?.clone());
    workspace_object.insert("canReview".to_owned(), detail.get("canReview")?.clone());
    Some(workspace)
}

/// Browser envelope: the public route returns `{data}` only; the native
/// transport `context` never crosses. Destination-link canonicalisation
/// stays composition-owned at the public ingress.
pub fn browser_envelope(data: Value) -> Value {
    serde_json::json!({ "data": data })
}

#[cfg(test)]
fn safe_int(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_i64)
        .is_some_and(|number| (1..=9_007_199_254_740_991).contains(&number))
}

#[cfg(test)]
fn row_values(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.values().all(|item| {
            item.is_null()
                || item.is_string()
                || item
                    .as_i64()
                    .is_some_and(|n| (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(&n))
        })
    })
}

#[cfg(test)]
fn field_exception_ok(row: &Value, source: &Value, company: &str) -> bool {
    let Some(e) = row.as_object() else {
        return false;
    };
    let text = |key: &str| e.get(key).and_then(Value::as_str).is_some();
    let nullable = |key: &str| {
        e.get(key)
            .is_some_and(|value| value.is_null() || value.is_string())
    };
    if e.get("company_id").and_then(Value::as_str) != Some(company)
        || e.get("source_kind").and_then(Value::as_str) != Some(FIELD_SERVICE_ORDER)
        || !safe_int(e.get("version"))
        || !safe_int(e.get("source_version"))
        || !source.is_object()
        || ![
            "id",
            "area",
            "source_id",
            "source_reference_json",
            "policy_id",
            "policy_snapshot_json",
            "title",
            "issue",
            "priority",
            "status",
            "owner_id",
            "created_by",
        ]
        .iter()
        .all(|key| text(key))
        || ![
            "branch_id",
            "department_id",
            "escalation_owner_id",
            "resolution",
            "resolved_by",
            "reviewed_by",
        ]
        .iter()
        .all(|key| nullable(key))
        || !safe_int(e.get("updated_at"))
        || !safe_int(e.get("due_at"))
    {
        return false;
    }
    let Some(s) = source.as_object() else {
        return false;
    };
    s.get("kind").and_then(Value::as_str) == Some(FIELD_SERVICE_ORDER)
        && s.get("companyId").and_then(Value::as_str) == Some(company)
        && s.get("id") == e.get("source_id")
        && safe_int(s.get("version"))
        && ["title", "status", "href"]
            .iter()
            .all(|key| s.get(*key).and_then(Value::as_str).is_some())
        && ["branchId", "departmentId"].iter().all(|key| {
            s.get(*key)
                .is_some_and(|value| value.is_null() || value.is_string())
        })
}

/// Mirror of `validFieldOperationsWorkspace` (operations-work-model): the
/// field workspace reply shape a binding must prove before merging.
#[cfg(test)]
pub fn valid_field_workspace(value: &Value, company: &str) -> bool {
    let Some(v) = value.as_object() else {
        return false;
    };
    let (Some(exceptions), Some(policies), Some(people)) = (
        v.get("exceptions").and_then(Value::as_array),
        v.get("policies").and_then(Value::as_array),
        v.get("people").and_then(Value::as_array),
    ) else {
        return false;
    };
    if v.get("actorId").and_then(Value::as_str).is_none()
        || !v.get("canWrite").is_some_and(Value::is_boolean)
        || !v.get("canReview").is_some_and(Value::is_boolean)
    {
        return false;
    }
    let Some(summary) = v.get("summary").and_then(Value::as_object) else {
        return false;
    };
    if !["active", "awaitingReview", "escalated", "overdue"]
        .iter()
        .all(|key| {
            summary
                .get(*key)
                .and_then(Value::as_i64)
                .is_some_and(|n| (0..=9_007_199_254_740_991).contains(&n))
        })
        || !summary
            .get("byArea")
            .and_then(Value::as_object)
            .is_some_and(|areas| {
                areas.values().all(|count| {
                    count
                        .as_i64()
                        .is_some_and(|n| (0..=9_007_199_254_740_991).contains(&n))
                })
            })
    {
        return false;
    }
    let policies_ok = policies.iter().all(|policy| {
        row_values(policy)
            && policy.get("company_id").and_then(Value::as_str) == Some(company)
            && safe_int(policy.get("version"))
            && policy
                .get("source_kinds_json")
                .and_then(Value::as_str)
                .is_some()
    });
    let people_ok = people.iter().all(|person| {
        row_values(person)
            && person.get("id").and_then(Value::as_str).is_some()
            && person.get("name").and_then(Value::as_str).is_some()
    });
    policies_ok
        && people_ok
        && exceptions
            .iter()
            .all(|row| field_exception_ok(row, row.get("source").unwrap_or(&Value::Null), company))
}

/// Mirror of `validFieldOperationsDetailRead`: detail reply shape for `id`.
#[cfg(test)]
pub fn valid_field_detail_read(value: &Value, company: &str, id: &str) -> bool {
    let Some(v) = value.as_object() else {
        return false;
    };
    let Some(row) = v.get("row") else {
        return false;
    };
    if row.get("id").and_then(Value::as_str) != Some(id)
        || !field_exception_ok(row, v.get("source").unwrap_or(&Value::Null), company)
        || !v.get("canWrite").is_some_and(Value::is_boolean)
        || !v.get("canReview").is_some_and(Value::is_boolean)
    {
        return false;
    }
    let Some(history) = v.get("history").and_then(Value::as_array) else {
        return false;
    };
    history.iter().all(|event| {
        row_values(event)
            && event.get("exception_id").and_then(Value::as_str) == Some(id)
            && event.get("id").and_then(Value::as_str).is_some()
            && safe_int(event.get("version"))
            && event.get("action").and_then(Value::as_str).is_some()
            && event.get("reason").and_then(Value::as_str).is_some()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn prelude_order_matches_handler() {
        // Present-but-mismatched Origin fails before the key check.
        assert_eq!(
            prelude_origin(Some("https://evil.example"), "https://acme.example"),
            Err(PreludeError::OriginForbidden)
        );
        assert_eq!(
            prelude_origin(Some("https://evil.example"), "https://acme.example")
                .and_then(|()| prelude_key(None)),
            Err(PreludeError::OriginForbidden)
        );
        // Absent Origin passes the prelude.
        assert_eq!(prelude_origin(None, "https://acme.example"), Ok(()));
        assert_eq!(
            prelude_origin(Some("https://acme.example"), "https://acme.example"),
            Ok(())
        );
        assert_eq!(prelude_key(None), Err(PreludeError::KeyRequired));
        assert_eq!(prelude_key(Some("")), Err(PreludeError::KeyRequired));
        assert_eq!(prelude_key(Some("k1")), Ok(()));
    }

    #[test]
    fn routing_table_matches_handler() {
        // String ids resolve through the routing reads.
        assert_eq!(
            classify_routing(&json!({"entity":"policy","id":"p1"})),
            FieldRouting::LookupPolicy("p1".to_owned())
        );
        assert_eq!(
            classify_routing(&json!({"entity":"exception","id":"e1"})),
            FieldRouting::LookupException("e1".to_owned())
        );
        // Policy create: merely containing the field kind routes field,
        // even in a mixed list.
        assert_eq!(
            classify_routing(
                &json!({"entity":"policy","sourceKinds":["staff_task","field_service_order"]})
            ),
            FieldRouting::FieldCreate
        );
        assert_eq!(
            classify_routing(&json!({"entity":"policy","sourceKinds":["staff_task"]})),
            FieldRouting::Operations
        );
        assert_eq!(
            classify_routing(&json!({"entity":"policy"})),
            FieldRouting::Operations
        );
        // Exception create: source.kind decides.
        assert_eq!(
            classify_routing(
                &json!({"entity":"exception","source":{"kind":"field_service_order"}})
            ),
            FieldRouting::FieldCreate
        );
        assert_eq!(
            classify_routing(&json!({"entity":"exception","source":{"kind":"staff_task"}})),
            FieldRouting::Operations
        );
        assert_eq!(
            classify_routing(&json!({"entity":"exception"})),
            FieldRouting::Operations
        );
        // A non-string id is not a lookup; create classifiers apply.
        assert_eq!(
            classify_routing(
                &json!({"entity":"policy","id":7,"sourceKinds":["field_service_order"]})
            ),
            FieldRouting::FieldCreate
        );
        assert_eq!(
            classify_routing(
                &json!({"entity":"exception","id":7,"source":{"kind":"field_service_order"}})
            ),
            FieldRouting::FieldCreate
        );
    }

    #[test]
    fn get_fallback_gate_matches_handler() {
        let field = vec!["field_service".to_owned()];
        let plain = vec!["operations".to_owned()];
        assert!(get_field_fallback(true, true, &field));
        assert!(!get_field_fallback(false, true, &field));
        assert!(!get_field_fallback(true, false, &field));
        assert!(!get_field_fallback(true, true, &plain));
        assert!(!get_field_fallback(true, true, &[]));
    }

    #[test]
    fn context_modules_reads_validated_context() {
        assert_eq!(
            context_modules(&json!({"modules":["operations","field_service"]})),
            vec!["operations".to_owned(), "field_service".to_owned()]
        );
        assert!(context_modules(&json!({})).is_empty());
        assert!(context_modules(&json!({"modules":"field_service"})).is_empty());
    }

    #[test]
    fn expected_receipt_mirrors_client() {
        let draft = json!({"entity":"policy","area":"ops","name":"Queue","targetMinutes":30,"sourceKinds":["staff_task"]});
        assert_eq!(
            expected_receipt(&draft, "key-1"),
            Some(ReceiptExpectation {
                id: "queue-policy-key-1".to_owned(),
                statuses: vec!["draft"],
                version: 1,
            })
        );
        let review = json!({"entity":"policy","id":"p1","action":"publish","expectedVersion":2,"reason":"because ready"});
        assert_eq!(
            expected_receipt(&review, "key-1"),
            Some(ReceiptExpectation {
                id: "p1".to_owned(),
                statuses: vec!["published"],
                version: 3,
            })
        );
        let open = json!({"entity":"exception","source":{"kind":"staff_task","id":"t1","version":1},"policyId":"p1","policyVersion":1,"ownerId":"u1","title":"Late task","issue":"It is late"});
        assert_eq!(
            expected_receipt(&open, "key-1"),
            Some(ReceiptExpectation {
                id: "operations-exception-key-1".to_owned(),
                statuses: vec!["open"],
                version: 1,
            })
        );
        let change = json!({"entity":"exception","id":"e1","action":"assign","expectedVersion":4,"reason":"assigning now"});
        assert_eq!(
            expected_receipt(&change, "key-1"),
            Some(ReceiptExpectation {
                id: "e1".to_owned(),
                statuses: vec!["open", "acknowledged", "in_progress", "escalated"],
                version: 5,
            })
        );
        // Malformed commands have no expectation.
        assert_eq!(expected_receipt(&json!({"entity":"policy"}), "k"), None);
        assert_eq!(
            expected_receipt(
                &json!({"entity":"exception","id":"e1","action":"bogus","expectedVersion":1,"reason":"valid reason"}),
                "k"
            ),
            None
        );
        assert_eq!(
            expected_receipt(
                &json!({"entity":"exception","id":"e1","action":"close","expectedVersion":1,"reason":"no"}),
                "k"
            ),
            None
        );
    }

    #[test]
    fn receipt_match_is_exact() {
        let expectation = ReceiptExpectation {
            id: "e1".to_owned(),
            statuses: vec!["closed"],
            version: 2,
        };
        assert!(receipt_matches(
            &expectation,
            &json!({"id":"e1","status":"closed","version":2})
        ));
        assert!(!receipt_matches(
            &expectation,
            &json!({"id":"e1","status":"closed","version":2,"extra":1})
        ));
        assert!(!receipt_matches(
            &expectation,
            &json!({"id":"e1","status":"open","version":2})
        ));
        assert!(!receipt_matches(
            &expectation,
            &json!({"id":"e2","status":"closed","version":2})
        ));
    }

    #[test]
    fn merge_field_detail_grafts_source() {
        let merged = merge_field_detail(
            json!({"exceptions":[],"actorId":"u1"}),
            &json!({"row":{"id":"e1"},"source":{"kind":"field_service_order"},"history":[],"canWrite":true,"canReview":false}),
        );
        assert_eq!(
            merged,
            Some(
                json!({"exceptions":[],"actorId":"u1","row":{"id":"e1","source":{"kind":"field_service_order"}},"history":[],"canWrite":true,"canReview":false})
            )
        );
        assert_eq!(
            merge_field_detail(json!({}), &json!({"row":{"id":"e1"}})),
            None
        );
    }

    #[test]
    fn browser_envelope_strips_context() {
        assert_eq!(browser_envelope(json!({"a":1})), json!({"data":{"a":1}}));
    }

    fn field_row() -> Value {
        json!({
            "id":"e1","company_id":"company-1","branch_id":null,"department_id":null,
            "area":"field","source_kind":"field_service_order","source_id":"o1","source_version":1,
            "source_reference_json":"{}","policy_id":"p1","policy_snapshot_json":"{}",
            "title":"Late visit","issue":"It is late","priority":"normal","status":"open",
            "owner_id":"u1","escalation_owner_id":null,"resolution":null,"resolved_by":null,
            "reviewed_by":null,"version":1,"created_by":"u1","created_at":1,"updated_at":2,"due_at":3,
            "source":{"kind":"field_service_order","id":"o1","version":1,"title":"Visit","href":"/x","label":"Visit","companyId":"company-1","branchId":null,"departmentId":null,"status":"open"}
        })
    }

    #[test]
    fn field_validators_mirror_work_model() {
        let workspace = json!({
            "exceptions":[field_row()],
            "policies":[{"id":"p1","company_id":"company-1","version":1,"source_kinds_json":"[\"field_service_order\"]"}],
            "people":[{"id":"u1","name":"Ann"}],
            "actorId":"u1","canWrite":true,"canReview":false,
            "summary":{"active":1,"awaitingReview":0,"escalated":0,"overdue":0,"byArea":{"field":1}}
        });
        assert!(valid_field_workspace(&workspace, "company-1"));
        assert!(!valid_field_workspace(&workspace, "company-2"));
        let mut ops_row = field_row();
        ops_row["source_kind"] = json!("staff_task");
        let ops_workspace = json!({
            "exceptions":[ops_row],"policies":[],"people":[],"actorId":"u1",
            "canWrite":true,"canReview":false,
            "summary":{"active":0,"awaitingReview":0,"escalated":0,"overdue":0,"byArea":{}}
        });
        assert!(!valid_field_workspace(&ops_workspace, "company-1"));
        let detail = json!({
            "row": field_row(), "source": field_row()["source"],
            "history": [{"id":"ev1","exception_id":"e1","version":1,"action":"open","reason":"opened"}],
            "canWrite": true, "canReview": false
        });
        assert!(valid_field_detail_read(&detail, "company-1", "e1"));
        assert!(!valid_field_detail_read(&detail, "company-1", "e2"));
        assert!(!valid_field_detail_read(&detail, "company-2", "e1"));
    }

    #[test]
    fn text_bounds_count_unicode_scalars_not_bytes() {
        let wide = "é".repeat(200);
        assert_eq!(identifier(Some(&json!(wide))), Some(wide.clone()));
        assert_eq!(identifier(Some(&json!("é".repeat(201)))), None);
        let reason = |text: String| non_empty_reason(Some(&json!(text)));
        assert!(!reason("éé".to_owned()));
        assert!(reason("ééé".to_owned()));
        assert!(reason("漢".repeat(4000)));
        assert!(!reason("漢".repeat(4001)));
        let open = |title: String| {
            expected_receipt(
                &json!({"entity":"exception","source":{"kind":"staff_task","id":"t1","version":1},"policyId":"p1","policyVersion":1,"ownerId":"u1","title":title,"issue":"It is late"}),
                "k",
            )
            .is_some()
        };
        assert!(!open("éé".to_owned()));
        assert!(open("漢".repeat(160)));
        assert!(!open("漢".repeat(161)));
    }
}
