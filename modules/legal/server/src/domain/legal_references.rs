//! Native Legal reference rules.
//!
//! Faithful port of the retained TypeScript domain
//! (`modules/legal/server/src/domain/references.ts`): the `reference.add`
//! wire shape, the target kinds, and the `referenceTarget` projection
//! (label fallback chain, version coercion and path prefix).
use super::legal_features::legal_invalid;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

/// Retained receipt operation for one reference add.
pub const REFERENCE_OPERATION: &str = "legal.reference";
/// Retained `legal_events.action` for one reference add.
pub const REFERENCE_ADDED_ACTION: &str = "reference.added";
/// Retained `legal_guard_reference_limit` bound.
pub const REFERENCE_LIMIT: i64 = 50;
/// Retained permission checked by `access(id, "legal.edit")`.
pub const REFERENCE_PERMISSION: &str = "legal.edit";
/// Retained permission checked by `requirePeople()` for person targets.
pub const REFERENCE_PEOPLE_PERMISSION: &str = "people.read";

/// One retained reference target kind (`legalReferenceKinds`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegalReferenceKind {
    CommerceOrder,
    Person,
    EmployeeRequest,
    Expense,
}

impl LegalReferenceKind {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "commerce_order" => Self::CommerceOrder,
            "person" => Self::Person,
            "employee_request" => Self::EmployeeRequest,
            "expense" => Self::Expense,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::CommerceOrder => "commerce_order",
            Self::Person => "person",
            Self::EmployeeRequest => "employee_request",
            Self::Expense => "expense",
        }
    }

    /// Retained path prefix per kind (`referenceTarget` paths map).
    pub fn path_prefix(self) -> &'static str {
        match self {
            Self::Person => "people",
            Self::CommerceOrder => "commerce/orders",
            Self::EmployeeRequest => "requests",
            Self::Expense => "expenses",
        }
    }
}

/// One validated `reference.add` input (retained `legalReferenceInput`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalReferenceInput {
    pub id: String,
    pub expected_version: i64,
    pub target_kind: LegalReferenceKind,
    pub target_id: String,
}

fn invalid(message: &'static str) -> BusinessError {
    legal_invalid(message)
}

/// Parse and shape-check one `reference.add` body against the retained zod
/// schema. Unknown keys are stripped, exactly like the retained object
/// schema. A parse failure is a plain retained `Error`; it maps to the
/// shared `LEGAL_INVALID` 422 fail-closed deviation of the sibling ports.
pub fn parse_reference_input(raw: &Value) -> Result<LegalReferenceInput, BusinessError> {
    let object = raw
        .as_object()
        .ok_or_else(|| invalid("Supply a valid Legal reference."))?;
    let string = |key: &str| -> Result<String, BusinessError> {
        object
            .get(key)
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .ok_or_else(|| invalid("Supply a valid Legal reference."))
    };
    let expected_version = object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|version| *version > 0)
        .ok_or_else(|| invalid("Supply a valid Legal reference."))?;
    let target_kind = LegalReferenceKind::parse(&string("targetKind")?)
        .ok_or_else(|| invalid("Supply a valid Legal reference."))?;
    Ok(LegalReferenceInput {
        id: string("id")?,
        expected_version,
        target_kind,
        target_id: string("targetId")?,
    })
}

/// The target-row facts `referenceTarget` reads. Cross-owner readers supply
/// only these fields; the label/version fallbacks stay owner-local.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ReferenceTargetRow {
    pub title: Option<String>,
    pub legal_name: Option<String>,
    pub order_number: Option<String>,
    pub version: Option<i64>,
}

/// One projected reference (retained `LegalReference`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalReference {
    pub kind: LegalReferenceKind,
    pub id: String,
    pub label: String,
    pub version: i64,
    pub path: String,
}

/// JS `encodeURIComponent`: every byte except `A-Za-z0-9-_.!~*'()` is
/// percent-encoded over the UTF-8 bytes.
fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        let plain = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if plain {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Retained `referenceTarget`: label is
/// `String(row.title ?? row.legal_name ?? row.order_number ?? id)`, version
/// is `Number(row.version ?? 0)`, and the path is the kind prefix plus the
/// URI-encoded id.
pub fn reference_target(
    kind: LegalReferenceKind,
    id: &str,
    row: &ReferenceTargetRow,
) -> LegalReference {
    let label = row
        .title
        .clone()
        .or_else(|| row.legal_name.clone())
        .or_else(|| row.order_number.clone())
        .unwrap_or_else(|| id.to_owned());
    LegalReference {
        kind,
        id: id.to_owned(),
        label,
        version: row.version.unwrap_or(0),
        path: format!("{}/{}", kind.path_prefix(), encode_uri_component(id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kinds_carry_retained_names_and_paths() {
        for (wire, kind, prefix) in [
            ("commerce_order", LegalReferenceKind::CommerceOrder, "commerce/orders"),
            ("person", LegalReferenceKind::Person, "people"),
            ("employee_request", LegalReferenceKind::EmployeeRequest, "requests"),
            ("expense", LegalReferenceKind::Expense, "expenses"),
        ] {
            let parsed = LegalReferenceKind::parse(wire).unwrap();
            assert_eq!(parsed, kind, "{wire}");
            assert_eq!(parsed.as_str(), wire, "{wire}");
            assert_eq!(parsed.path_prefix(), prefix, "{wire}");
        }
        assert!(LegalReferenceKind::parse("trust.add").is_none());
        assert!(LegalReferenceKind::parse("").is_none());
    }

    #[test]
    fn input_parses_like_the_retained_schema_and_strips_unknown_keys() {
        let input = parse_reference_input(&json!({
            "id":"item-one","expectedVersion":2,"targetKind":"person",
            "targetId":"person-one","extra":"ignored"
        }))
        .unwrap();
        assert_eq!(input.id, "item-one");
        assert_eq!(input.expected_version, 2);
        assert_eq!(input.target_kind, LegalReferenceKind::Person);
        assert_eq!(input.target_id, "person-one");
    }

    #[test]
    fn input_rejects_bad_shapes_fail_closed() {
        for bad in [
            json!([]),
            json!({"expectedVersion":2,"targetKind":"person","targetId":"p"}),
            json!({"id":7,"expectedVersion":2,"targetKind":"person","targetId":"p"}),
            json!({"id":"i","expectedVersion":0,"targetKind":"person","targetId":"p"}),
            json!({"id":"i","expectedVersion":-1,"targetKind":"person","targetId":"p"}),
            json!({"id":"i","expectedVersion":1.5,"targetKind":"person","targetId":"p"}),
            json!({"id":"i","expectedVersion":"2","targetKind":"person","targetId":"p"}),
            json!({"id":"i","expectedVersion":2,"targetKind":"other","targetId":"p"}),
            json!({"id":"i","expectedVersion":2,"targetKind":"person"}),
        ] {
            let error = parse_reference_input(&bad).unwrap_err();
            assert_eq!(error.code, "LEGAL_INVALID", "{bad}");
        }
    }

    #[test]
    fn target_label_falls_back_title_then_legal_name_then_order_number_then_id() {
        let row = ReferenceTargetRow {
            title: Some("Title".into()),
            legal_name: Some("Legal name".into()),
            order_number: Some("Order 9".into()),
            version: Some(4),
        };
        let projected = reference_target(LegalReferenceKind::Expense, "exp-1", &row);
        assert_eq!(projected.label, "Title");
        assert_eq!(projected.version, 4);

        let row = ReferenceTargetRow {
            legal_name: Some("Legal name".into()),
            ..row
        };
        let mut row = row;
        row.title = None;
        assert_eq!(
            reference_target(LegalReferenceKind::Person, "p-1", &row).label,
            "Legal name"
        );

        let row = ReferenceTargetRow {
            order_number: Some("Order 9".into()),
            ..ReferenceTargetRow::default()
        };
        assert_eq!(
            reference_target(LegalReferenceKind::CommerceOrder, "o-1", &row).label,
            "Order 9"
        );

        let projected = reference_target(
            LegalReferenceKind::EmployeeRequest,
            "req 1",
            &ReferenceTargetRow::default(),
        );
        assert_eq!(projected.label, "req 1");
        assert_eq!(projected.version, 0);
        assert_eq!(projected.path, "requests/req%201");
    }

    #[test]
    fn target_path_encodes_the_id_like_encode_uri_component() {
        let projected = reference_target(
            LegalReferenceKind::CommerceOrder,
            "a b&Réply.pdf",
            &ReferenceTargetRow::default(),
        );
        assert_eq!(projected.path, "commerce/orders/a%20b%26R%C3%A9ply.pdf");
        let projected = reference_target(
            LegalReferenceKind::Person,
            "-_.!~*'()",
            &ReferenceTargetRow::default(),
        );
        assert_eq!(projected.path, "people/-_.!~*'()");
    }
}
