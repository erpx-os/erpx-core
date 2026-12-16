//! Pure contract for the bare attachment-sets collection route.
//!
//! Owner-local successor of the retained public handler
//! `GET|POST /api/v1/holdings/[holdingSlug]/attachment-sets` (L04 register
//! entry). The handler resolves a work context, then dispatches by
//! `targetType`: `project`, `finance_journal`, `finance_payment` and
//! `field_service_visit` go to their owning native services, and every other
//! target goes to the generic Files read (`nativeAttachmentSets`) or the
//! retained TS `createAttachmentSet` writer. This module owns only the
//! transport-independent facts of the generic arm: the zod `createSchema`
//! bounds (UTF-16 lengths, component-kind enum, positive safe-integer
//! version), the bounded list query, the exact registered-target shape and
//! the multi-owner classification the route applies before the generic arm.
//! No IO, no authority: the composition backend behind the adapter port
//! resolves the current WorkContext and executes or dispatch-refuses.

use std::collections::BTreeMap;

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

use crate::domain::attachment_command::valid_command_key;
use crate::domain::attachment_read::{
    AttachmentListFilter, MAX_PURPOSE_BYTES, MAX_TARGET_ID_BYTES, MAX_TARGET_TYPE_BYTES,
};

/// Exact bare collection path served by the consolidated router.
pub const PATH: &str = "/api/v1/holdings/{holding_slug}/attachment-sets";

/// Retained route body bound (`boundedJsonBody(request, 2 * 1024 * 1024)`).
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

/// Registered component kinds, identical to the retained
/// `attachmentComponentKinds` enum and the mounted transport handler.
pub const COMPONENT_KINDS: [&str; 6] = [
    "record",
    "action",
    "line",
    "event",
    "message",
    "publication",
];

/// JavaScript safe-integer ceiling for `expectedTargetVersion`
/// (`z.number().int().positive()` over a JS number, as the mounted handler
/// enforces it).
pub const MAX_EXPECTED_VERSION: i64 = 9_007_199_254_740_991;

// ---------------------------------------------------------------------------
// errors: exact retained codes and messages
// ---------------------------------------------------------------------------

pub(crate) fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub(crate) fn malformed() -> BusinessError {
    BusinessError::invalid("ATTACHMENT_REQUEST_INVALID", "Review the file request.")
}

pub(crate) fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FILES_ATTACHMENT_SETS_ROUTE_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub(crate) fn validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid file set.")
}

pub(crate) fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "A valid Idempotency-Key is required.",
    )
}

pub(crate) fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

pub(crate) fn json_body_limit() -> BusinessError {
    BusinessError::invalid("JSON_BODY_LIMIT", "The request body is too large.")
}

fn target_required() -> BusinessError {
    BusinessError::invalid(
        "ATTACHMENT_TARGET_REQUIRED",
        "Choose a record before listing files.",
    )
}

// ---------------------------------------------------------------------------
// pure validators
// ---------------------------------------------------------------------------

/// JavaScript string length in UTF-16 code units, as zod measures it.
pub fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

pub fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}

/// The shared Files command-key policy (8-180 bytes, `[A-Za-z0-9:_.-]`).
pub fn valid_key(key: &str) -> bool {
    valid_command_key(key)
}

/// Mirror of the retained route's zod `createSchema` plus the mounted
/// transport validator: `targetType` 1..=80, `targetId` 1..=180,
/// `componentKind` enum, optional `componentRef` at most 180, `purposeKey`
/// 1..=80 (all UTF-16 code units), `expectedTargetVersion` a positive
/// safe integer. Every failure is the retained `422 VALIDATION_FAILED`.
pub fn validate_create(
    target_type: &str,
    target_id: &str,
    component_kind: &str,
    component_ref: Option<&str>,
    purpose_key: &str,
    expected_target_version: i64,
) -> Result<(), BusinessError> {
    let valid = (1..=80).contains(&js_len(target_type))
        && (1..=180).contains(&js_len(target_id))
        && COMPONENT_KINDS.contains(&component_kind)
        && component_ref.is_none_or(|value| js_len(value) <= 180)
        && (1..=80).contains(&js_len(purpose_key))
        && (1..=MAX_EXPECTED_VERSION).contains(&expected_target_version);
    if valid {
        Ok(())
    } else {
        Err(validation_failed())
    }
}

// ---------------------------------------------------------------------------
// list query (mirror of the mounted transport `query_values` + `list_filter`)
// ---------------------------------------------------------------------------

fn percent_decode(raw: &str) -> Result<String, BusinessError> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = bytes
                    .get(index + 1)
                    .and_then(|value| (*value as char).to_digit(16))
                    .ok_or_else(malformed)?;
                let low = bytes
                    .get(index + 2)
                    .and_then(|value| (*value as char).to_digit(16))
                    .ok_or_else(malformed)?;
                out.push((high * 16 + low) as u8);
                index += 3;
            }
            value => {
                out.push(value);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
}

/// Parse the raw query string into the bounded list key set. Unknown,
/// repeated or undecodable keys fail closed with the retained malformed
/// error, exactly as the mounted list transport does.
pub fn query_values(query: Option<&str>) -> Result<BTreeMap<String, String>, BusinessError> {
    let mut values = BTreeMap::new();
    for pair in query
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
    {
        let (key, value) = pair.split_once('=').ok_or_else(malformed)?;
        let key = percent_decode(key)?;
        let value = percent_decode(value)?;
        let allowed = matches!(
            key.as_str(),
            "targetType"
                | "targetId"
                | "purposeKey"
                | "componentKind"
                | "expectedTargetVersion"
                | "readOnly"
        );
        if !allowed || values.insert(key, value).is_some() {
            return Err(malformed());
        }
    }
    Ok(values)
}

/// Build the bounded list filter from parsed query values. Missing or empty
/// `targetType`/`targetId` keep the retained `ATTACHMENT_TARGET_REQUIRED`
/// error; malformed versions, `readOnly` literals and oversize byte bounds
/// keep `ATTACHMENT_REQUEST_INVALID`; purpose/component/version semantics
/// stay with the domain filter constructor.
pub fn list_filter(
    values: &BTreeMap<String, String>,
) -> Result<(AttachmentListFilter, bool), BusinessError> {
    let target_type = values
        .get("targetType")
        .filter(|value| !value.is_empty())
        .ok_or_else(target_required)?;
    let target_id = values
        .get("targetId")
        .filter(|value| !value.is_empty())
        .ok_or_else(target_required)?;
    let expected = values
        .get("expectedTargetVersion")
        .map(|value| {
            value
                .parse::<i64>()
                .ok()
                .filter(|value| *value > 0)
                .ok_or_else(malformed)
        })
        .transpose()?;
    let read_only = match values.get("readOnly").map(String::as_str) {
        None | Some("false") => false,
        Some("true") => true,
        Some(_) => return Err(malformed()),
    };
    if target_type.len() > MAX_TARGET_TYPE_BYTES
        || target_id.len() > MAX_TARGET_ID_BYTES
        || values
            .get("purposeKey")
            .is_some_and(|value| value.len() > MAX_PURPOSE_BYTES)
    {
        return Err(malformed());
    }
    Ok((
        AttachmentListFilter::new(
            target_type.clone(),
            target_id.clone(),
            values.get("purposeKey").cloned(),
            values.get("componentKind").cloned(),
            expected,
        )?,
        read_only,
    ))
}

// ---------------------------------------------------------------------------
// multi-owner dispatch classification (retained route order)
// ---------------------------------------------------------------------------

/// Owning service the retained handler selects by `targetType` before the
/// generic Files arm. The generic create execution refuses `Project` and
/// `FieldServiceVisit` (`NATIVE_PROJECT_FILES_REQUIRED` /
/// `FIELD_FILES_NATIVE_REQUIRED`); composition dispatch owns the rest.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SetsRoute {
    Generic,
    Project,
    FinanceJournal,
    FinancePayment,
    FieldServiceVisit,
}

pub fn classify(target_type: &str) -> SetsRoute {
    match target_type {
        "project" => SetsRoute::Project,
        "finance_journal" => SetsRoute::FinanceJournal,
        "finance_payment" => SetsRoute::FinancePayment,
        "field_service_visit" => SetsRoute::FieldServiceVisit,
        _ => SetsRoute::Generic,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create() -> (&'static str, &'static str, &'static str, Option<&'static str>, &'static str, i64) {
        ("record_doc", "doc-1", "record", None, "evidence", 1)
    }

    #[test]
    fn create_schema_bounds_match_retained_route() {
        let (tt, ti, ck, cr, pk, ev) = create();
        assert!(validate_create(tt, ti, ck, cr, pk, ev).is_ok());
        // Empty strings fail the zod minima.
        for bad in [
            validate_create("", ti, ck, cr, pk, ev),
            validate_create(tt, "", ck, cr, pk, ev),
            validate_create(tt, ti, ck, cr, "", ev),
        ] {
            let error = bad.expect_err("empty must fail");
            assert_eq!(error.code, "VALIDATION_FAILED");
            assert_eq!(error.message, "Invalid file set.");
        }
        // componentRef is optional and may be empty, at most 180 units.
        assert!(validate_create(tt, ti, ck, Some(""), pk, ev).is_ok());
        assert!(validate_create(tt, ti, ck, Some(&"r".repeat(180)), pk, ev).is_ok());
        assert!(validate_create(tt, ti, ck, Some(&"r".repeat(181)), pk, ev).is_err());
        // Unknown component kind.
        assert!(validate_create(tt, ti, "chapter", cr, pk, ev).is_err());
        // Version: positive safe integer only.
        assert!(validate_create(tt, ti, ck, cr, pk, 0).is_err());
        assert!(validate_create(tt, ti, ck, cr, pk, -1).is_err());
        assert!(validate_create(tt, ti, ck, cr, pk, MAX_EXPECTED_VERSION).is_ok());
        assert!(validate_create(tt, ti, ck, cr, pk, MAX_EXPECTED_VERSION + 1).is_err());
        // UTF-16 units: one astral character counts as two.
        let astral40 = "\u{1F600}".repeat(40);
        let astral41 = "\u{1F600}".repeat(41);
        assert_eq!(js_len(&astral40), 80);
        assert!(validate_create(&astral40, ti, ck, cr, pk, ev).is_ok());
        assert!(validate_create(&astral41, ti, ck, cr, pk, ev).is_err());
        // ASCII ceilings: 80/180 exactly pass, one more fails.
        assert!(validate_create(&"t".repeat(80), ti, ck, cr, pk, ev).is_ok());
        assert!(validate_create(&"t".repeat(81), ti, ck, cr, pk, ev).is_err());
        assert!(validate_create(tt, &"i".repeat(180), ck, cr, pk, ev).is_ok());
        assert!(validate_create(tt, &"i".repeat(181), ck, cr, pk, ev).is_err());
    }

    #[test]
    fn every_retained_component_kind_passes() {
        for kind in COMPONENT_KINDS {
            assert!(validate_create("t", "i", kind, None, "p", 1).is_ok());
        }
    }

    #[test]
    fn list_filter_requires_target_and_reads_bounded_query() {
        let values = query_values(Some("targetType=record_doc&targetId=doc-1")).expect("query");
        let (filter, read_only) = list_filter(&values).expect("filter");
        assert_eq!(filter.target_type(), "record_doc");
        assert_eq!(filter.target_id(), "doc-1");
        assert!(!read_only);

        let values =
            query_values(Some("targetType=record_doc&targetId=doc-1&readOnly=true&expectedTargetVersion=3"))
                .expect("query");
        let (filter, read_only) = list_filter(&values).expect("filter");
        assert!(read_only);
        assert_eq!(filter.expected_target_version(), Some(3));

        for (query, code) in [
            ("targetId=doc-1", "ATTACHMENT_TARGET_REQUIRED"),
            ("targetType=record_doc", "ATTACHMENT_TARGET_REQUIRED"),
            ("targetType=&targetId=doc-1", "ATTACHMENT_TARGET_REQUIRED"),
            (
                "targetType=record_doc&targetId=doc-1&expectedTargetVersion=0",
                "ATTACHMENT_REQUEST_INVALID",
            ),
            (
                "targetType=record_doc&targetId=doc-1&expectedTargetVersion=abc",
                "ATTACHMENT_REQUEST_INVALID",
            ),
            (
                "targetType=record_doc&targetId=doc-1&readOnly=yes",
                "ATTACHMENT_REQUEST_INVALID",
            ),
            (
                "targetType=record_doc&targetId=doc-1&bogus=1",
                "ATTACHMENT_REQUEST_INVALID",
            ),
            (
                "targetType=record_doc&targetType=record_doc&targetId=doc-1",
                "ATTACHMENT_REQUEST_INVALID",
            ),
        ] {
            let values = query_values(Some(query)).expect("query parses");
            let error = list_filter(&values).expect_err("filter must fail");
            assert_eq!(error.code, code, "query: {query}");
        }
    }

    #[test]
    fn classify_matches_retained_dispatch_order() {
        assert_eq!(classify("project"), SetsRoute::Project);
        assert_eq!(classify("finance_journal"), SetsRoute::FinanceJournal);
        assert_eq!(classify("finance_payment"), SetsRoute::FinancePayment);
        assert_eq!(classify("field_service_visit"), SetsRoute::FieldServiceVisit);
        assert_eq!(classify("record_doc"), SetsRoute::Generic);
        assert_eq!(classify(""), SetsRoute::Generic);
    }

    #[test]
    fn slug_origin_and_key_shapes_match_mounted_transport() {
        assert!(valid_slug("acme-1_x"));
        assert!(!valid_slug(""));
        assert!(!valid_slug("Acme"));
        assert!(!valid_slug(&"a".repeat(129)));
        assert!(valid_origin("https://acme.example.test"));
        assert!(!valid_origin("http://acme.example.test"));
        assert!(!valid_origin("https://acme.example.test/path"));
        assert!(!valid_origin("https://"));
        assert!(valid_key("command-key-1"));
        assert!(!valid_key("short"));
        assert!(!valid_key("bad key!"));
        assert_eq!(
            command_key_required().message,
            "A valid Idempotency-Key is required."
        );
        assert_eq!(origin_forbidden().message, "Use the application origin.");
    }
}
