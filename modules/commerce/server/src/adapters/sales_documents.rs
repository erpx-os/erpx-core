//! Native Commerce quotation/sales-order documents page read.
//!
//! Owner-local successor of TS `commerceSalesDocuments` (which returns the
//! `commercePages` orders page): same company/branch/department scope, kind
//! (`quote` quotation or `sales` sales order), search over number, party
//! name and state, state/date filters, descending cursor page (size 30) and
//! `{items,nextCursor,previousCursor,hasMore}` envelope. Permission and
//! purchased-history admission stay with the composition backend (see the
//! HTTP transport); this adapter only runs the owner read on the caller's
//! serializable Holding unit.
use crate::domain::order::valid_date;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

const PAGE_SIZE: usize = 30;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SalesDocumentsQuery {
    /// `quote` for quotations, `sales` for sales orders.
    pub view: String,
    pub q: String,
    pub status: String,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub cursor: Option<String>,
}

#[derive(Debug)]
struct Cursor {
    key: String,
    id: String,
    reverse: bool,
    scope: String,
}

fn invalid_cursor() -> Error {
    BusinessError::invalid(
        "INVALID_CURSOR",
        "Restart this search to load results.",
    )
    .into()
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_SALES_DOCUMENTS_UNAVAILABLE",
        "The sales documents page is unavailable.",
    )
    .into()
}

fn invalid(code: &'static str) -> Error {
    BusinessError::invalid(code, "Use the sales documents filters.").into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCE_SALES_DOCUMENTS_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("COMMERCE_SALES_DOCUMENTS_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

pub async fn lock_sales_documents_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE commerce_orders,finance_parties IN SHARE MODE")
        .execute(&mut *c)
        .await?;
    Ok(())
}

fn hash(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// TS page scope: `[companyId, branchId, "orders", view, q,
/// ...(status ? [status] : []), startDate ?? "", endDate ?? ""]`, hashed by
/// the list-page policy as `[scope, descending=true, size]`.
fn scope_hash(
    company: &str,
    branch: Option<&str>,
    query: &SalesDocumentsQuery,
) -> Result<String, Error> {
    let mut scope = vec![
        json!(company),
        json!(branch),
        json!("orders"),
        json!(query.view),
        json!(query.q),
    ];
    if !query.status.is_empty() {
        scope.push(json!(query.status));
    }
    scope.push(json!(query.start_date.as_deref().unwrap_or("")));
    scope.push(json!(query.end_date.as_deref().unwrap_or("")));
    let value = json!([scope, true, PAGE_SIZE]);
    serde_json::to_string(&value)
        .map(|raw| hash(&raw))
        .map_err(|_| unavailable())
}

const BASE64URL: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let combined = (b0 << 16) | (b1 << 8) | b2;
        out.push(BASE64URL[(combined >> 18) as usize & 63] as char);
        out.push(BASE64URL[(combined >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(BASE64URL[(combined >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(BASE64URL[combined as usize & 63] as char);
        }
    }
    out
}

fn base64url_decode(value: &str) -> Option<Vec<u8>> {
    let trimmed = value.trim_end_matches('=');
    if value.chars().count() - trimmed.chars().count() > 2 || trimmed.chars().count() % 4 == 1 {
        return None;
    }
    let value_of = |byte: u8| -> Option<u32> {
        match byte {
            b'A'..=b'Z' => Some((byte - b'A') as u32),
            b'a'..=b'z' => Some((byte - b'a' + 26) as u32),
            b'0'..=b'9' => Some((byte - b'0' + 52) as u32),
            b'-' => Some(62),
            b'_' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(trimmed.len() / 4 * 3 + 3);
    let mut chunks = trimmed.as_bytes().chunks(4);
    for chunk in &mut chunks {
        let mut combined: u32 = 0;
        for (index, byte) in chunk.iter().enumerate() {
            combined |= value_of(*byte)? << (18 - 6 * index);
        }
        out.push((combined >> 16) as u8);
        if chunk.len() > 2 {
            out.push((combined >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(combined as u8);
        }
    }
    Some(out)
}

fn decode_cursor(raw: &str) -> Result<Cursor, Error> {
    if raw.is_empty() || raw.chars().count() > 4096 {
        return Err(invalid_cursor());
    }
    let bytes = base64url_decode(raw).ok_or_else(invalid_cursor)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| invalid_cursor())?;
    let object = value.as_object().ok_or_else(invalid_cursor)?;
    let text = |key: &str| -> Result<String, Error> {
        object
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(invalid_cursor)
    };
    let reverse = object
        .get("reverse")
        .and_then(Value::as_bool)
        .ok_or_else(invalid_cursor)?;
    let scope = text("scope")?;
    if scope.chars().count() > 200 {
        return Err(invalid_cursor());
    }
    Ok(Cursor {
        key: text("key")?,
        id: text("id")?,
        reverse,
        scope,
    })
}

fn encode_cursor(key: &str, id: &str, reverse: bool, scope: &str) -> Result<String, Error> {
    let value = json!({"key": key, "id": id, "reverse": reverse, "scope": scope});
    serde_json::to_vec(&value)
        .map(|bytes| base64url_encode(&bytes))
        .map_err(|_| unavailable())
}

fn parse(value: String) -> Result<Value, Error> {
    serde_json::from_str(&value).map_err(|_| unavailable())
}

fn validate(query: &SalesDocumentsQuery) -> Result<(), Error> {
    if !matches!(query.view.as_str(), "quote" | "sales") {
        return Err(invalid("COMMERCE_SALES_DOCUMENTS_VIEW_INVALID"));
    }
    if query.q.chars().count() > 200 || query.status.chars().count() > 40 {
        return Err(invalid("COMMERCE_SALES_DOCUMENTS_INVALID"));
    }
    if query
        .start_date
        .as_deref()
        .is_some_and(|value| !valid_date(value))
        || query
            .end_date
            .as_deref()
            .is_some_and(|value| !valid_date(value))
    {
        return Err(invalid("COMMERCE_SALES_DOCUMENTS_INVALID"));
    }
    if query
        .start_date
        .as_deref()
        .zip(query.end_date.as_deref())
        .is_some_and(|(start, end)| start > end)
    {
        return Err(invalid("COMMERCE_SALES_DOCUMENTS_INVALID"));
    }
    Ok(())
}

const PAGE_SQL: &str =
    "SELECT value::text FROM list {cursor} ORDER BY page_key {direction},id {direction} LIMIT 31";

/// Read one descending sales-documents page as the TS `ListPage` value
/// `{items, nextCursor, previousCursor, hasMore}`.
pub async fn read_sales_documents(
    c: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    query: &SalesDocumentsQuery,
) -> Result<Value, Error> {
    serializable(c).await?;
    validate(query)?;
    if company.is_empty() || company.chars().count() > 200 {
        return Err(unavailable());
    }
    let scope = scope_hash(company, branch, query)?;
    let cursor = query.cursor.as_deref().map(decode_cursor).transpose()?;
    if cursor.as_ref().is_some_and(|cursor| cursor.scope != scope) {
        return Err(invalid_cursor());
    }
    let inner = "SELECT (to_jsonb(o) || jsonb_build_object(\
        'party_name',p.name,\
        'page_key',o.created_at::text)) AS value,\
        o.created_at::text AS page_key,o.id AS id \
        FROM commerce_orders o JOIN finance_parties p ON p.id=o.party_id \
        WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$2) \
          AND ($3::text IS NULL OR o.department_id=$3) AND o.kind=$4 \
          AND ($5='' OR strpos(lower(o.number||' '||p.name||' '||o.state),lower($5))>0) \
          AND ($6='' OR o.state=$6) \
          AND ($7='' OR o.order_date>=$7) AND ($8='' OR o.order_date<=$8)";
    let reverse = cursor.as_ref().is_some_and(|value| value.reverse);
    let descending = !reverse;
    let direction = if descending { "DESC" } else { "ASC" };
    let comparison = if descending { "<" } else { ">" };
    let cursor_clause = if cursor.is_some() {
        format!("WHERE (page_key,id) {comparison} ($9,$10)")
    } else {
        String::new()
    };
    let sql = format!(
        "WITH list AS ({inner}) {}",
        PAGE_SQL
            .replace("{cursor}", &cursor_clause)
            .replace("{direction}", direction)
    );
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(branch)
        .bind(department)
        .bind(&query.view)
        .bind(&query.q)
        .bind(&query.status)
        .bind(query.start_date.as_deref().unwrap_or(""))
        .bind(query.end_date.as_deref().unwrap_or(""));
    if let Some(cursor) = &cursor {
        statement = statement.bind(&cursor.key).bind(&cursor.id);
    }
    let mut rows = statement.fetch_all(&mut *c).await?;
    let overflow = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    if reverse {
        rows.reverse();
    }
    let items = rows.into_iter().map(parse).collect::<Result<Vec<_>, _>>()?;
    let previous_cursor = if !items.is_empty() && (reverse || cursor.is_some()) {
        let first = &items[0];
        Some(encode_cursor(
            first
                .get("page_key")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?,
            first
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?,
            true,
            &scope,
        )?)
    } else {
        None
    };
    let next_cursor = if !items.is_empty() && (reverse || overflow) {
        let last = &items[items.len() - 1];
        Some(encode_cursor(
            last.get("page_key")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?,
            last.get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?,
            false,
            &scope,
        )?)
    } else {
        None
    };
    let has_more = next_cursor.is_some();
    Ok(json!({
        "items": items,
        "nextCursor": next_cursor,
        "previousCursor": previous_cursor,
        "hasMore": has_more,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query() -> SalesDocumentsQuery {
        SalesDocumentsQuery {
            view: "sales".to_owned(),
            q: String::new(),
            status: String::new(),
            start_date: None,
            end_date: None,
            cursor: None,
        }
    }

    fn code(error: &Error) -> &str {
        match error {
            Error::Business(error) => &error.code,
            Error::Persistence(error) => error.code,
        }
    }

    #[test]
    fn base64url_known_vectors_and_rejects() {
        assert_eq!(base64url_encode(b"hello"), "aGVsbG8");
        assert_eq!(base64url_encode(b""), "");
        assert_eq!(base64url_decode("aGVsbG8").unwrap(), b"hello");
        assert_eq!(base64url_decode("aGVsbG8=").unwrap(), b"hello");
        assert!(base64url_decode("a").is_none());
        assert!(base64url_decode("aGVsbG8!").is_none());
        let json = br#"{"key":"k","id":"i","reverse":true,"scope":"s"}"#;
        assert_eq!(base64url_decode(&base64url_encode(json)).unwrap(), json);
    }

    #[test]
    fn validate_views_filters_and_dates() {
        assert!(validate(&query()).is_ok());
        let mut quote = query();
        quote.view = "quote".to_owned();
        assert!(validate(&quote).is_ok());
        let mut wrong = query();
        wrong.view = "purchase".to_owned();
        assert_eq!(code(&validate(&wrong).unwrap_err()), "COMMERCE_SALES_DOCUMENTS_VIEW_INVALID");
        let mut wrong = query();
        wrong.start_date = Some("2026-02-01".to_owned());
        wrong.end_date = Some("2026-01-01".to_owned());
        assert_eq!(code(&validate(&wrong).unwrap_err()), "COMMERCE_SALES_DOCUMENTS_INVALID");
        let mut wrong = query();
        wrong.start_date = Some("2026-13-01".to_owned());
        assert_eq!(code(&validate(&wrong).unwrap_err()), "COMMERCE_SALES_DOCUMENTS_INVALID");
    }

    #[test]
    fn cursor_roundtrips_ts_shape() {
        let encoded = encode_cursor("2026-01-01 00:00:00+00", "ord-1", true, "scope-1").unwrap();
        let decoded = decode_cursor(&encoded).unwrap();
        assert_eq!(decoded.key, "2026-01-01 00:00:00+00");
        assert_eq!(decoded.id, "ord-1");
        assert!(decoded.reverse);
        assert_eq!(decoded.scope, "scope-1");
        assert_eq!(code(&decode_cursor("%%").unwrap_err()), "INVALID_CURSOR");
    }

    #[test]
    fn scope_hash_omits_empty_status_like_ts() {
        let expected_scope = json!(["company-1", Value::Null, "orders", "sales", "", "", ""]);
        let expected = hash(&serde_json::to_string(&json!([expected_scope, true, PAGE_SIZE])).unwrap());
        assert_eq!(scope_hash("company-1", None, &query()).unwrap(), expected);
        let mut with_status = query();
        with_status.status = "confirmed".to_owned();
        assert_ne!(scope_hash("company-1", None, &with_status).unwrap(), expected);
        let mut quote = query();
        quote.view = "quote".to_owned();
        assert_ne!(scope_hash("company-1", None, &quote).unwrap(), expected);
    }
}
