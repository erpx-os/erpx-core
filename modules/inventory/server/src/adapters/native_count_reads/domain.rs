//! Pure contract for the native stock-count GET reads.
//!
//! Owns the public GET paths, the bounded identity allow-lists, the
//! retained list/probe statement-variant selection and the exact
//! error codes/messages of the retained TypeScript chains
//! (`adapters/inventory-counts.ts` + `adapters/count-purchases.ts` +
//! `domain/counts.ts` `canReadCounts`). No SQL, I/O or authority here.

use crate::adapters::native_command_sql::{
    INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT,
    INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE, INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT,
    INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE, INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT,
    INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE, INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT,
    INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE, INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT,
    INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE,
    INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT, INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Public native GET collection route (`{counts, options}` payload).
pub const LIST_PATH: &str = "/api/v1/holdings/{holding_slug}/stock-counts";

/// Public native GET detail route (`{count, lines, lotLines, history,
/// decisions}` payload). The retained path segment is cast `[[...path]]`
/// `p[0]`; composition mounts this exact one-segment detail route.
pub const DETAIL_PATH: &str = "/api/v1/holdings/{holding_slug}/stock-counts/{id}";

/// Public native GET paginated page route (`{items, nextCursor,
/// previousCursor, hasMore}` payload, `q`/`status`/`cursor` query).
/// The static `page` segment wins over the detail `{id}` segment.
pub const PAGE_PATH: &str = "/api/v1/holdings/{holding_slug}/stock-counts/page";

/// Retained `readListPage` default page size (`listPageSize(undefined)`);
/// `countsPage` passes no limit, so the page fetch is always 30 + 1.
pub const PAGE_SIZE: usize = 30;

/// Bounded transport for the page filters. The retained TS chain is
/// unbounded; these generous caps only fail closed on pathological
/// query strings before any statement runs.
pub const MAX_PAGE_QUERY_LEN: usize = 1_000;
pub const MAX_PAGE_STATUS_LEN: usize = 100;

/// The retained `countsPage` query (`{q?, status?, cursor?}`), with
/// absent filters normalized to the retained empty-string binds.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CountPageQuery {
    pub q: String,
    pub status: String,
    pub cursor: Option<String>,
}

impl CountPageQuery {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.q.chars().count() > MAX_PAGE_QUERY_LEN
            || self.status.chars().count() > MAX_PAGE_STATUS_LEN
        {
            return Err(invalid_request("INVENTORY_COUNT_READ_REQUEST_INVALID"));
        }
        Ok(())
    }
}

/// Retained `readListPage` cursor (`{key, id, reverse, scope}`),
/// base64url-encoded JSON. Field order matches the TS encoder.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CountPageCursor {
    pub key: String,
    pub id: String,
    pub reverse: bool,
    pub scope: String,
}

/// Retained `createListPageReader` cursor failure (422).
pub fn invalid_cursor() -> BusinessError {
    BusinessError::invalid("INVALID_CURSOR", "Restart this search to load results.")
}

/// Retained scope hash: `sha256(JSON.stringify([scope, descending, size]))`
/// with the counts scope `[companyId, branchId, 'counts', q, status]`,
/// `descending` always `true` and the default size 30.
pub fn page_scope_hash(company: &str, branch: Option<&str>, q: &str, status: &str) -> String {
    let branch = match branch {
        Some(branch) => Value::String(branch.to_owned()),
        None => Value::Null,
    };
    let raw =
        serde_json::json!([[company, branch, "counts", q, status], true, PAGE_SIZE,]).to_string();
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

const BASE64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 4);
    for chunk in bytes.chunks(3) {
        let first = u32::from(chunk[0]);
        let second = u32::from(*chunk.get(1).unwrap_or(&0));
        let third = u32::from(*chunk.get(2).unwrap_or(&0));
        let triple = (first << 16) | (second << 8) | third;
        out.push(BASE64URL[(triple >> 18) as usize & 63] as char);
        out.push(BASE64URL[(triple >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(BASE64URL[(triple >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(BASE64URL[triple as usize & 63] as char);
        }
    }
    out
}

fn base64url_value(byte: u8) -> Result<u32, BusinessError> {
    match byte {
        b'A'..=b'Z' => Ok(u32::from(byte - b'A')),
        b'a'..=b'z' => Ok(u32::from(byte - b'a' + 26)),
        b'0'..=b'9' => Ok(u32::from(byte - b'0' + 52)),
        b'-' => Ok(62),
        b'_' => Ok(63),
        _ => Err(invalid_cursor()),
    }
}

fn base64url_decode(text: &str) -> Result<Vec<u8>, BusinessError> {
    let bytes = text.as_bytes();
    // Tolerate the trailing padding Node's base64url decoder accepts;
    // the retained encoder emits no padding.
    let mut end = bytes.len();
    let mut padding = 0usize;
    while end > 0 && bytes[end - 1] == b'=' && padding < 2 {
        end -= 1;
        padding += 1;
    }
    let core = &bytes[..end];
    if core.len() % 4 == 1 {
        return Err(invalid_cursor());
    }
    let mut out = Vec::with_capacity(core.len() * 3 / 4 + 3);
    let mut index = 0usize;
    while index + 4 <= core.len() {
        let triple = (base64url_value(core[index])? << 18)
            | (base64url_value(core[index + 1])? << 12)
            | (base64url_value(core[index + 2])? << 6)
            | base64url_value(core[index + 3])?;
        out.push((triple >> 16) as u8);
        out.push((triple >> 8) as u8);
        out.push(triple as u8);
        index += 4;
    }
    match core.len() - index {
        2 => {
            let triple =
                (base64url_value(core[index])? << 18) | (base64url_value(core[index + 1])? << 12);
            out.push((triple >> 16) as u8);
        }
        3 => {
            let triple = (base64url_value(core[index])? << 18)
                | (base64url_value(core[index + 1])? << 12)
                | (base64url_value(core[index + 2])? << 6);
            out.push((triple >> 16) as u8);
            out.push((triple >> 8) as u8);
        }
        _ => {}
    }
    Ok(out)
}

/// Encode one cursor exactly as the retained TS `encode`.
pub fn encode_page_cursor(
    key: &str,
    id: &str,
    reverse: bool,
    scope: &str,
) -> Result<String, BusinessError> {
    let cursor = CountPageCursor {
        key: key.to_owned(),
        id: id.to_owned(),
        reverse,
        scope: scope.to_owned(),
    };
    let raw = serde_json::to_vec(&cursor).map_err(|_| invalid_cursor())?;
    Ok(base64url_encode(&raw))
}

/// Decode one retained cursor. Absent or empty means no cursor, exactly
/// like the TS `if (options.cursor)` guard; anything malformed, over
/// 4096 chars or scoped to another search is `INVALID_CURSOR`.
pub fn decode_page_cursor(
    raw: Option<&str>,
    scope: &str,
) -> Result<Option<CountPageCursor>, BusinessError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.is_empty() {
        return Ok(None);
    }
    if raw.chars().count() > 4096 {
        return Err(invalid_cursor());
    }
    let bytes = base64url_decode(raw)?;
    let cursor: CountPageCursor = serde_json::from_slice(&bytes).map_err(|_| invalid_cursor())?;
    if cursor.scope != scope {
        return Err(invalid_cursor());
    }
    Ok(Some(cursor))
}

/// Retained purchase capability of `requireCountPurchasedRead` /
/// `requireCountListHistory` (quality-disposal capabilities join inside
/// the flow guard exactly like the retained TS).
pub const COUNT_CAPABILITIES: [&str; 1] = ["supply.counts"];

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Retained `readable(actor)` failure: `canReadCounts` is
/// `!departmentId && hasPermission(actor, "inventory.read")`.
pub fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "INVENTORY_SCOPE_REQUIRED",
        "Use a branch or holding inventory or finance assignment.",
    )
}

/// Retained `requireCountPurchasedRead` history failure.
pub fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "Stock counts require the Supply purchase or retained history.",
    )
}

/// Retained `getCount` scoped-row miss.
pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "COUNT_NOT_FOUND",
        "Stock count not found in your workspace.",
    )
}

pub fn invalid_request(code: &'static str) -> BusinessError {
    BusinessError::invalid(code, "Use one bounded native Inventory stock-count read.")
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_COUNT_READ_UNAVAILABLE",
        "The native Inventory stock-count reader is unavailable.",
    )
}

/// Retained `countListScope` variant selection: `authority_current` is
/// the queued-authority outcome (`requireQueuedCommandAuthority`
/// 401/403 means stale, any other error propagates composition-side)
/// and `enforced` is `commercePackageEnforcementMode() === 'enforced'`
/// (shadow selects the plain variants, exactly like the TS).
pub fn list_kind(authority_current: bool, enforced: bool) -> &'static str {
    match (authority_current, enforced) {
        (true, true) => INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_CURRENT,
        (true, false) => INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_CURRENT,
        (false, true) => INVENTORY_RD_COUNT_HISTORY_LIST_ENFORCED_STALE,
        (false, false) => INVENTORY_RD_COUNT_HISTORY_LIST_PLAIN_STALE,
    }
}

/// Retained `countsPage` page variant (same selection; binds
/// `[company, branch, branch, status, status, q, q]`).
pub fn page_kind(authority_current: bool, enforced: bool) -> &'static str {
    match (authority_current, enforced) {
        (true, true) => INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_CURRENT,
        (true, false) => INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_CURRENT,
        (false, true) => INVENTORY_RD_COUNT_HISTORY_PAGE_ENFORCED_STALE,
        (false, false) => INVENTORY_RD_COUNT_HISTORY_PAGE_PLAIN_STALE,
    }
}

/// Retained `requireCountListHistory` probe variant (same selection).
pub fn probe_kind(authority_current: bool, enforced: bool) -> &'static str {
    match (authority_current, enforced) {
        (true, true) => INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_CURRENT,
        (true, false) => INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_CURRENT,
        (false, true) => INVENTORY_RD_COUNT_HISTORY_PROBE_ENFORCED_STALE,
        (false, false) => INVENTORY_RD_COUNT_HISTORY_PROBE_PLAIN_STALE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_slug_allow_lists_are_bounded() {
        for id in ["company-1", "count-1", "warehouse.a:1", "x_y"] {
            assert!(valid_id(id));
        }
        let long = "x".repeat(201);
        for id in ["", long.as_str(), "a b", "a'b", "a;drop"] {
            assert!(!valid_id(id));
        }
        assert!(valid_slug("acme"));
        assert!(!valid_slug("Acme"));
        assert!(!valid_slug("a/b"));
    }

    #[test]
    fn retained_error_codes_and_messages_are_exact() {
        assert_eq!(scope_required().code, "INVENTORY_SCOPE_REQUIRED");
        assert_eq!(
            scope_required().message,
            "Use a branch or holding inventory or finance assignment."
        );
        assert_eq!(package_required().code, "PACKAGE_REQUIRED");
        assert_eq!(
            package_required().message,
            "Stock counts require the Supply purchase or retained history."
        );
        assert_eq!(not_found().code, "COUNT_NOT_FOUND");
        assert_eq!(
            not_found().message,
            "Stock count not found in your workspace."
        );
        assert_eq!(COUNT_CAPABILITIES, ["supply.counts"]);
    }

    #[test]
    fn list_and_probe_variants_follow_retained_selection() {
        assert_eq!(
            list_kind(true, true),
            "inventory_rd_count_history_list_enforced_current"
        );
        assert_eq!(
            list_kind(true, false),
            "inventory_rd_count_history_list_plain_current"
        );
        assert_eq!(
            list_kind(false, true),
            "inventory_rd_count_history_list_enforced_stale"
        );
        assert_eq!(
            list_kind(false, false),
            "inventory_rd_count_history_list_plain_stale"
        );
        assert_eq!(
            probe_kind(true, true),
            "inventory_rd_count_history_probe_enforced_current"
        );
        assert_eq!(
            probe_kind(false, false),
            "inventory_rd_count_history_probe_plain_stale"
        );
    }

    #[test]
    fn page_variants_and_path_follow_retained_selection() {
        assert_eq!(
            PAGE_PATH,
            "/api/v1/holdings/{holding_slug}/stock-counts/page"
        );
        assert_eq!(
            page_kind(true, true),
            "inventory_rd_count_history_page_enforced_current"
        );
        assert_eq!(
            page_kind(true, false),
            "inventory_rd_count_history_page_plain_current"
        );
        assert_eq!(
            page_kind(false, true),
            "inventory_rd_count_history_page_enforced_stale"
        );
        assert_eq!(
            page_kind(false, false),
            "inventory_rd_count_history_page_plain_stale"
        );
    }

    #[test]
    fn page_query_bounds_are_generous_but_fail_closed() {
        let ok = CountPageQuery {
            q: "x".repeat(MAX_PAGE_QUERY_LEN),
            status: "s".repeat(MAX_PAGE_STATUS_LEN),
            cursor: Some("x".repeat(4097)),
        };
        // Cursor length is the INVALID_CURSOR path, not request validation.
        assert!(ok.validate().is_ok());
        let mut bad_q = ok.clone();
        bad_q.q = "x".repeat(MAX_PAGE_QUERY_LEN + 1);
        assert_eq!(
            bad_q.validate().expect_err("denied").code,
            "INVENTORY_COUNT_READ_REQUEST_INVALID"
        );
        let mut bad_status = ok;
        bad_status.status = "s".repeat(MAX_PAGE_STATUS_LEN + 1);
        assert!(bad_status.validate().is_err());
    }

    #[test]
    fn page_query_bounds_count_unicode_scalars() {
        let at_limit = CountPageQuery {
            q: "ก".repeat(MAX_PAGE_QUERY_LEN),
            status: "ก".repeat(MAX_PAGE_STATUS_LEN),
            cursor: None,
        };
        assert!(at_limit.validate().is_ok());
        let mut long_q = at_limit.clone();
        long_q.q = "😀".repeat(MAX_PAGE_QUERY_LEN + 1);
        assert_eq!(
            long_q.validate().expect_err("denied").code,
            "INVENTORY_COUNT_READ_REQUEST_INVALID"
        );
        let mut long_status = at_limit;
        long_status.status = "😀".repeat(MAX_PAGE_STATUS_LEN + 1);
        assert!(long_status.validate().is_err());
    }

    #[test]
    fn page_scope_hash_matches_retained_ts_hash() {
        // Oracle: node sha256(JSON.stringify([[company,branch,"counts",q,status],true,30])).
        assert_eq!(
            page_scope_hash("company-1", None, "", ""),
            "38c8706529fb408e7824a3f911078d58a92397288ee0d63e9d6d54c7f81dcbe4"
        );
        assert_eq!(
            page_scope_hash("company-1", Some("branch-1"), "Main", "draft"),
            "3186b5f930b28be71cf2f816c7086718b6ae91bc1f5f2054d9b479c48b958b95"
        );
    }

    #[test]
    fn page_cursor_round_trip_matches_retained_ts_encoding() {
        let scope = page_scope_hash("company-1", None, "", "");
        // Oracle: Buffer.from(JSON.stringify({key,id,reverse,scope})).toString("base64url").
        let expected = "eyJrZXkiOiIyMDI2LTAxLTAyIDAzOjA0OjA1KzAwIiwiaWQiOiJjb3VudC0xIiwicmV2ZXJzZSI6ZmFsc2UsInNjb3BlIjoiMzhjODcwNjUyOWZiNDA4ZTc4MjRhM2Y5MTEwNzhkNThhOTIzOTcyODhlZTBkNjNlOWQ2ZDU0YzdmODFkY2JlNCJ9";
        assert_eq!(
            encode_page_cursor("2026-01-02 03:04:05+00", "count-1", false, &scope).unwrap(),
            expected
        );
        let decoded = decode_page_cursor(Some(expected), &scope).unwrap().unwrap();
        assert_eq!(
            decoded,
            CountPageCursor {
                key: "2026-01-02 03:04:05+00".into(),
                id: "count-1".into(),
                reverse: false,
                scope: scope.clone(),
            }
        );
        assert!(decode_page_cursor(None, &scope).unwrap().is_none());
        assert!(decode_page_cursor(Some(""), &scope).unwrap().is_none());
    }

    #[test]
    fn page_cursor_decode_rejects_malformed_and_foreign_cursors() {
        let scope = page_scope_hash("company-1", None, "", "");
        let other = page_scope_hash("company-1", Some("branch-1"), "Main", "draft");
        let foreign = encode_page_cursor("k", "count-1", true, &other).unwrap();
        let too_long = "x".repeat(4097);
        for raw in [foreign.as_str(), "not!base64url", "a", too_long.as_str()] {
            let error = decode_page_cursor(Some(raw), &scope).expect_err("denied");
            assert_eq!(error.code, "INVALID_CURSOR");
            assert_eq!(error.message, "Restart this search to load results.");
        }
        // Valid base64url carrying non-JSON and JSON of the wrong shape.
        for raw in [base64url_encode(b"nope"), base64url_encode(b"{\"key\":1}")] {
            assert_eq!(
                decode_page_cursor(Some(&raw), &scope)
                    .expect_err("denied")
                    .code,
                "INVALID_CURSOR"
            );
        }
        assert_eq!(invalid_cursor().code, "INVALID_CURSOR");
    }
}
