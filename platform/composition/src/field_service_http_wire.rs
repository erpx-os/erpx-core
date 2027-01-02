//! Shared POST branch selection and wire failure provenance. Data only.
use erpx_field_service_server::public::parts::{
    FieldServiceRawOrderTarget, FieldServiceWireFailure, NormalizedFieldServiceParts,
    normalize_field_service_parts,
};
use erpx_workflow_server::public::commands::CommandJson;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OtherPostBranch {
    Request,
    AgreementChange,
    AgreementCreate,
    OrderChange,
    OrderCreate,
}
pub enum SharedPostWire {
    Parts {
        target: FieldServiceRawOrderTarget,
        normalized: NormalizedFieldServiceParts,
    },
    Other {
        branch: OtherPostBranch,
        id_utf16: Option<Vec<u16>>,
    },
}
#[derive(Debug)]
pub enum SharedPostWireFailure {
    InvalidJson,
    Schema(FieldServiceWireFailure),
}
/// Caller invokes this only after selected Identity. The original immutable
/// bytes remain available for the selected branch and serializable retries.
pub fn classify_shared_post(bytes: &[u8]) -> Result<SharedPostWire, SharedPostWireFailure> {
    let text = String::from_utf8_lossy(bytes);
    let document = CommandJson::parse(text.strip_prefix('\u{feff}').unwrap_or(&text))
        .map_err(|_| SharedPostWireFailure::InvalidJson)?;
    if !document.as_str().starts_with('{') {
        return Err(SharedPostWireFailure::InvalidJson);
    }
    let entity = match document
        .property("entity")
        .map_err(|_| SharedPostWireFailure::InvalidJson)?
    {
        Some(value) => Some(
            value
                .string_utf8_storage()
                .map_err(|_| SharedPostWireFailure::InvalidJson)?
                .ok_or(SharedPostWireFailure::InvalidJson)?,
        ),
        None => None,
    };
    let id = match document
        .property("id")
        .map_err(|_| SharedPostWireFailure::InvalidJson)?
    {
        Some(value) => Some(
            value
                .string_utf16_units()
                .map_err(|_| SharedPostWireFailure::InvalidJson)?
                .ok_or(SharedPostWireFailure::InvalidJson)?,
        ),
        None => None,
    };
    if entity.as_deref() == Some("request") {
        return Ok(SharedPostWire::Other {
            branch: OtherPostBranch::Request,
            id_utf16: id,
        });
    }
    if entity.as_deref() == Some("agreement") {
        return Ok(SharedPostWire::Other {
            branch: if id.is_some() {
                OtherPostBranch::AgreementChange
            } else {
                OtherPostBranch::AgreementCreate
            },
            id_utf16: id,
        });
    }
    let Some(id) = id else {
        return Ok(SharedPostWire::Other {
            branch: OtherPostBranch::OrderCreate,
            id_utf16: None,
        });
    };
    let action = match document
        .property("action")
        .map_err(|_| SharedPostWireFailure::InvalidJson)?
    {
        Some(value) => Some(
            value
                .string_utf8_storage()
                .map_err(|_| SharedPostWireFailure::InvalidJson)?
                .ok_or(SharedPostWireFailure::InvalidJson)?,
        ),
        None => None,
    };
    if matches!(action.as_deref(), Some("reserve-part" | "issue-part")) {
        let normalized =
            normalize_field_service_parts(bytes).map_err(SharedPostWireFailure::Schema)?;
        Ok(SharedPostWire::Parts {
            target: FieldServiceRawOrderTarget::from_utf16(id),
            normalized,
        })
    } else {
        Ok(SharedPostWire::Other {
            branch: OtherPostBranch::OrderChange,
            id_utf16: Some(id),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn branch(bytes: &[u8]) -> OtherPostBranch {
        match classify_shared_post(bytes).unwrap() {
            SharedPostWire::Other { branch, .. } => branch,
            SharedPostWire::Parts { .. } => panic!("parts"),
        }
    }
    #[test]
    fn non_object_fails_closed() {
        for bytes in [&b"null"[..], b"[]", b"\"x\"", b"42", b"true"] {
            assert!(matches!(
                classify_shared_post(bytes),
                Err(SharedPostWireFailure::InvalidJson)
            ));
        }
    }
    #[test]
    fn malformed_entity_fails_closed() {
        for bytes in [&br#"{"entity":123,"id":"order"}"#[..], br#"{"entity":null}"#] {
            assert!(matches!(
                classify_shared_post(bytes),
                Err(SharedPostWireFailure::InvalidJson)
            ));
        }
    }
    #[test]
    fn malformed_id_fails_closed() {
        for bytes in [
            &br#"{"id":123}"#[..],
            br#"{"id":null}"#,
            br#"{"entity":"agreement","id":123}"#,
            br#"{"entity":"request","id":123}"#,
        ] {
            assert!(matches!(
                classify_shared_post(bytes),
                Err(SharedPostWireFailure::InvalidJson)
            ));
        }
    }
    #[test]
    fn malformed_action_fails_closed() {
        assert!(matches!(
            classify_shared_post(br#"{"id":"order","action":123}"#),
            Err(SharedPostWireFailure::InvalidJson)
        ));
    }
    #[test]
    fn absent_discriminators_keep_create_branches() {
        assert_eq!(branch(br#"{"entity":"request"}"#), OtherPostBranch::Request);
        assert_eq!(
            branch(br#"{"entity":"agreement"}"#),
            OtherPostBranch::AgreementCreate
        );
        assert_eq!(
            branch(br#"{"entity":"agreement","id":"a1"}"#),
            OtherPostBranch::AgreementChange
        );
        assert_eq!(branch(br#"{"ticketId":"t"}"#), OtherPostBranch::OrderCreate);
        assert_eq!(
            branch(br#"{"id":"o1","action":"schedule"}"#),
            OtherPostBranch::OrderChange
        );
    }
    #[test]
    fn parts_and_unknown_entity_fallthrough_preserved() {
        let reserve = br#"{"id":"order","action":"reserve-part","expectedVersion":7,"warehouseId":"warehouse","productId":"product","quantityMilli":1000,"expiresAt":1800000010100,"reason":"reason"}"#;
        assert!(matches!(
            classify_shared_post(reserve),
            Ok(SharedPostWire::Parts { .. })
        ));
        let other = br#"{"id":"order","action":"reserve-part","expectedVersion":7,"warehouseId":"warehouse","productId":"product","quantityMilli":1000,"expiresAt":1800000010100,"reason":"reason","entity":"other"}"#;
        assert!(matches!(
            classify_shared_post(other),
            Ok(SharedPostWire::Parts { .. })
        ));
        let empty = br#"{"id":"","action":"reserve-part","expectedVersion":7,"warehouseId":"warehouse","productId":"product","quantityMilli":1000,"expiresAt":1800000010100,"reason":"reason"}"#;
        assert!(matches!(
            classify_shared_post(empty),
            Ok(SharedPostWire::Parts { .. })
        ));
    }
}
