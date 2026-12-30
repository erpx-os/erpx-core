//! Native Finance sales workspace read for the `GET /finance/sales` root.
//!
//! Owner-local successor of the TS `salesWorkspace` (`sales.ts:82`) that the
//! catch-all route still calls for every tab other than `invoices`. Exact
//! envelope parity: `{query, summary, received, page, permissionRequired}`.
//! Summary and received aggregates keep the registered read-plan semantics
//! (`finance_rd_sales_workspace_summary` / `_received`, `kind='sales'`
//! fulfillment lineage). The invoices and receipts pages mirror the TS
//! branches (`sales.ts:95` / `:93`) and the sibling native list reads; the
//! quotations/orders page is Commerce-owned, so it arrives through
//! [`SalesWorkspaceCommercePort`] (composition supplies the native Commerce
//! sales-documents read on the same unit) and, without `commerce.read`, the
//! workspace returns `page: null` with `permissionRequired: "commerce.read"`
//! exactly as TS does.
use base64::Engine;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};
use std::{future::Future, pin::Pin};

type Error = PgTransactionError<BusinessError>;

const PAGE_SIZE: usize = 30;

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct SalesWorkspaceQuery {
    pub tab: String,
    pub q: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queue: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct SalesWorkspacePage {
    #[cfg_attr(feature = "contracts", ts(type = "Array<Record<string, unknown>>"))]
    #[cfg_attr(feature = "contracts", schema(value_type = Vec<Object>))]
    pub items: Vec<Value>,
    pub next_cursor: Option<String>,
    pub previous_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct SalesWorkspace {
    pub query: SalesWorkspaceQuery,
    #[cfg_attr(feature = "contracts", ts(type = "Array<Record<string, unknown>>"))]
    #[cfg_attr(feature = "contracts", schema(value_type = Vec<Object>))]
    pub summary: Vec<Value>,
    #[cfg_attr(feature = "contracts", ts(type = "Array<Record<string, unknown>>"))]
    #[cfg_attr(feature = "contracts", schema(value_type = Vec<Object>))]
    pub received: Vec<Value>,
    /// `null` only for quotations/orders without `commerce.read` (TS parity).
    pub page: Option<SalesWorkspacePage>,
    pub permission_required: Option<String>,
}

/// Cross-owner port for the Commerce-owned quotations/orders page. Composition
/// implements it with the native Commerce sales-documents read on the caller's
/// serializable unit; `view` is `quote` for quotations and `sales` for orders.
pub type SalesWorkspaceCommerceFuture<'a> =
    Pin<Box<dyn Future<Output = Result<SalesWorkspacePage, Error>> + Send + 'a>>;

pub struct SalesDocumentsPageRequest<'a> {
    pub view: &'a str,
    pub q: &'a str,
    pub status: &'a str,
    pub start_date: Option<&'a str>,
    pub end_date: Option<&'a str>,
    pub cursor: Option<&'a str>,
}

pub trait SalesWorkspaceCommercePort: Send + Sync {
    fn sales_documents_page<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: SalesDocumentsPageRequest<'a>,
    ) -> SalesWorkspaceCommerceFuture<'a>;
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Cursor {
    key: String,
    id: String,
    reverse: bool,
    scope: String,
}

fn invalid_cursor() -> Error {
    BusinessError::invalid(
        "INVALID_CURSOR",
        "Restart the sales workspace list from its first page.",
    )
    .into()
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_SALES_WORKSPACE_UNAVAILABLE",
        "The sales workspace is unavailable.",
    )
    .into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

pub async fn lock_sales_workspace_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_invoices,finance_parties,finance_payments,\
         finance_customer_receipts,finance_journals,finance_allocations,\
         commerce_fulfillments,commerce_orders IN SHARE MODE",
    )
    .execute(c)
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

fn scope_hash(
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    query: &SalesWorkspaceQuery,
) -> Result<String, Error> {
    let scope = json!([
        company,
        branch,
        department,
        query.tab,
        query.q,
        query.status,
        query.start_date,
        query.end_date,
        query.currency,
        query.queue
    ]);
    let value = json!([scope, true, PAGE_SIZE]);
    serde_json::to_string(&value)
        .map(|raw| hash(&raw))
        .map_err(|_| unavailable())
}

fn decode_cursor(raw: &str) -> Result<Cursor, Error> {
    if raw.is_empty() || raw.chars().count() > 4096 {
        return Err(invalid_cursor());
    }
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(raw)
        .map_err(|_| invalid_cursor())?;
    let cursor: Cursor = serde_json::from_slice(&bytes).map_err(|_| invalid_cursor())?;
    if cursor.key.is_empty() || cursor.id.is_empty() || cursor.scope.chars().count() > 200 {
        return Err(invalid_cursor());
    }
    Ok(cursor)
}

fn encode_cursor(key: &str, id: &str, reverse: bool, scope: &str) -> Result<String, Error> {
    let cursor = Cursor {
        key: key.to_owned(),
        id: id.to_owned(),
        reverse,
        scope: scope.to_owned(),
    };
    serde_json::to_vec(&cursor)
        .map(|raw| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw))
        .map_err(|_| unavailable())
}

fn parse(value: String) -> Result<Value, Error> {
    serde_json::from_str(&value).map_err(|_| unavailable())
}

fn valid_date(value: &str) -> bool {
    value.chars().count() == 10
        && value.as_bytes()[4] == b'-'
        && value.as_bytes()[7] == b'-'
        && value
            .bytes()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

/// TS `salesQuerySchema` (`domain/sales.ts:12`): tab enum, bounded `q`/`status`,
/// ISO dates with start <= end, 3-letter currency, known queue, bounded cursor.
fn validate(query: &SalesWorkspaceQuery) -> Result<(), Error> {
    let invalid = |message: &'static str| {
        BusinessError::invalid("FINANCE_SALES_QUERY_INVALID", message).into()
    };
    if !matches!(
        query.tab.as_str(),
        "quotations" | "orders" | "invoices" | "receipts"
    ) {
        return Err(invalid("Use the sales workspace filters."));
    }
    if query.q.chars().count() > 200 || query.status.chars().count() > 40 {
        return Err(invalid("Use the sales workspace filters."));
    }
    if query
        .cursor
        .as_deref()
        .is_some_and(|value| value.is_empty() || value.chars().count() > 2000)
    {
        return Err(invalid("Use the sales workspace filters."));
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
        return Err(invalid("Use ISO dates in the sales workspace."));
    }
    if query
        .start_date
        .as_deref()
        .zip(query.end_date.as_deref())
        .is_some_and(|(start, end)| start > end)
    {
        return Err(invalid("End date must follow start date."));
    }
    if query.currency.as_deref().is_some_and(|value| {
        value.chars().count() != 3 || !value.bytes().all(|byte| byte.is_ascii_uppercase())
    }) {
        return Err(invalid("Use an ISO currency in the sales workspace."));
    }
    if query
        .queue
        .as_deref()
        .is_some_and(|value| !matches!(value, "awaiting" | "overdue" | "received"))
    {
        return Err(invalid("Use a known sales workspace queue."));
    }
    Ok(())
}

/// TS maps quotations to the `quote` view and orders to the `sales` view.
fn commerce_view(tab: &str) -> Option<&'static str> {
    match tab {
        "quotations" => Some("quote"),
        "orders" => Some("sales"),
        _ => None,
    }
}

// Registered plans `finance_rd_sales_workspace_summary` / `_received`
// (`native_finance_read_sql.rs`): positional binds
// `[company, branch, department, q..., start..., end...]` with the
// TS `invoiceScope` over `kind='sales'` fulfillments.
const SUMMARY_SQL: &str = "SELECT jsonb_build_object(\
    'currency',i.currency,\
    'awaiting_minor',COALESCE(SUM(CASE WHEN i.status IN ('posted','partially_paid') THEN i.outstanding_minor ELSE 0 END),0),\
    'overdue_minor',COALESCE(SUM(CASE WHEN i.status IN ('posted','partially_paid') AND i.due_date<(now() AT TIME ZONE 'Asia/Bangkok')::date::text THEN i.outstanding_minor ELSE 0 END),0)\
    )::text \
    FROM finance_invoices i JOIN finance_parties party ON party.id=i.party_id AND party.company_id=i.company_id \
    WHERE i.company_id=$1 AND i.kind='receivable' \
      AND (($2::text IS NULL AND $3::text IS NULL) OR EXISTS(\
        SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id \
        WHERE f.invoice_id=i.id AND o.company_id=i.company_id AND o.kind='sales' \
          AND ($2::text IS NULL OR o.branch_id=$2) \
          AND ($3::text IS NULL OR o.department_id=$3))) \
      AND ($4='' OR strpos(lower(i.invoice_number||' '||party.name),lower($4))>0) \
      AND ($5='' OR i.invoice_date>=$5) AND ($6='' OR i.invoice_date<=$6) \
    GROUP BY i.currency ORDER BY i.currency";

const RECEIVED_SQL: &str = "SELECT jsonb_build_object('currency',p.currency,'received_minor',COALESCE(SUM(p.amount_minor),0))::text \
    FROM finance_payments p \
    LEFT JOIN finance_customer_receipts r ON r.payment_id=p.id AND r.company_id=p.company_id \
    JOIN finance_parties party ON party.id=p.party_id AND party.company_id=p.company_id \
    JOIN finance_journals j ON j.id=p.journal_id AND j.company_id=p.company_id \
    WHERE p.company_id=$1 AND p.kind='receipt' AND p.status='settled' AND j.status='posted' \
      AND NOT EXISTS(SELECT 1 FROM finance_allocations mixed WHERE mixed.payment_id=p.id AND (mixed.company_id<>p.company_id OR (mixed.invoice_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_invoices linked WHERE linked.id=mixed.invoice_id AND linked.company_id=p.company_id)))) \
      AND (($2::text IS NULL AND $3::text IS NULL) OR (EXISTS(SELECT 1 FROM finance_allocations WHERE payment_id=p.id AND company_id=p.company_id) AND NOT EXISTS(\
        SELECT 1 FROM finance_allocations a JOIN finance_invoices i ON i.id=a.invoice_id AND i.company_id=p.company_id \
        WHERE a.payment_id=p.id AND a.company_id=p.company_id AND NOT (($2::text IS NULL AND $3::text IS NULL) OR EXISTS(\
          SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id \
          WHERE f.invoice_id=i.id AND o.company_id=i.company_id AND o.kind='sales' \
            AND ($2::text IS NULL OR o.branch_id=$2) \
            AND ($3::text IS NULL OR o.department_id=$3)))))) \
      AND ($4='' OR strpos(lower(COALESCE(r.document_number,'')||' '||party.name||' '||p.payment_number),lower($4))>0 \
        OR EXISTS(SELECT 1 FROM finance_allocations a JOIN finance_invoices related ON related.id=a.invoice_id AND related.company_id=p.company_id \
          WHERE a.payment_id=p.id AND a.company_id=p.company_id AND strpos(lower(related.invoice_number),lower($4))>0)) \
      AND ($5='' OR p.payment_date>=$5) AND ($6='' OR p.payment_date<=$6) \
    GROUP BY p.currency ORDER BY p.currency";

const PAGE_SQL: &str =
    "SELECT value::text FROM list {cursor} ORDER BY page_key {direction},id {direction} LIMIT 31";

fn invoice_page_inner() -> &'static str {
    "SELECT (to_jsonb(i) || jsonb_build_object(\
        'number',i.invoice_number,\
        'date',i.invoice_date,\
        'party_name',party.name,\
        'page_key',i.created_at::text)) AS value,\
        i.created_at::text AS page_key,i.id AS id \
        FROM finance_invoices i JOIN finance_parties party ON party.id=i.party_id AND party.company_id=i.company_id \
        WHERE i.company_id=$1 AND i.kind='receivable' \
          AND (($2::text IS NULL AND $3::text IS NULL) OR EXISTS(\
            SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id \
            WHERE f.invoice_id=i.id AND o.company_id=i.company_id AND o.kind='sales' \
              AND ($2::text IS NULL OR o.branch_id=$2) \
              AND ($3::text IS NULL OR o.department_id=$3))) \
          AND ($4='' OR strpos(lower(i.invoice_number||' '||party.name),lower($4))>0) \
          AND ($5='' OR i.invoice_date>=$5) AND ($6='' OR i.invoice_date<=$6) \
          AND ($7='' OR i.status=$7) AND ($8='' OR i.currency=$8) \
          AND ($9 NOT IN ('awaiting','overdue') OR i.status IN ('posted','partially_paid') AND i.outstanding_minor>0) \
          AND ($9!='overdue' OR i.due_date<(now() AT TIME ZONE 'Asia/Bangkok')::date::text)"
}

fn receipts_page_inner() -> &'static str {
    "SELECT jsonb_build_object(\
        'id',p.id,\
        'receipt_id',r.id,\
        'number',COALESCE(r.document_number,p.payment_number),\
        'date',p.payment_date,\
        'currency',p.currency,\
        'total_minor',p.amount_minor,\
        'party_name',party.name,\
        'status',CASE WHEN p.status IN ('cancelled','reversed','voided') THEN 'cancelled' WHEN r.id IS NULL THEN 'ready' ELSE 'issued' END,\
        'page_key',p.created_at::text) AS value,\
        p.created_at::text AS page_key,p.id AS id \
        FROM finance_payments p LEFT JOIN finance_customer_receipts r ON r.payment_id=p.id AND r.company_id=p.company_id \
        JOIN finance_parties party ON party.id=p.party_id AND party.company_id=p.company_id \
        JOIN finance_journals j ON j.id=p.journal_id AND j.company_id=p.company_id \
        WHERE p.company_id=$1 AND p.kind='receipt' AND (p.status='settled' AND j.status='posted' OR r.id IS NOT NULL) \
          AND NOT EXISTS(SELECT 1 FROM finance_allocations mixed WHERE mixed.payment_id=p.id AND (mixed.company_id<>p.company_id OR (mixed.invoice_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_invoices linked WHERE linked.id=mixed.invoice_id AND linked.company_id=p.company_id)))) \
          AND (($2::text IS NULL AND $3::text IS NULL) OR (EXISTS(SELECT 1 FROM finance_allocations WHERE payment_id=p.id AND company_id=p.company_id) AND NOT EXISTS(\
            SELECT 1 FROM finance_allocations a JOIN finance_invoices i ON i.id=a.invoice_id AND i.company_id=p.company_id \
            WHERE a.payment_id=p.id AND a.company_id=p.company_id AND NOT (($2::text IS NULL AND $3::text IS NULL) OR EXISTS(\
              SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id \
              WHERE f.invoice_id=i.id AND o.company_id=i.company_id AND o.kind='sales' \
                AND ($2::text IS NULL OR o.branch_id=$2) \
                AND ($3::text IS NULL OR o.department_id=$3)))))) \
          AND ($4='' OR strpos(lower(COALESCE(r.document_number,'')||' '||party.name||' '||p.payment_number),lower($4))>0 \
            OR EXISTS(SELECT 1 FROM finance_allocations a JOIN finance_invoices related ON related.id=a.invoice_id AND related.company_id=p.company_id \
              WHERE a.payment_id=p.id AND a.company_id=p.company_id AND strpos(lower(related.invoice_number),lower($4))>0)) \
          AND ($5='' OR p.payment_date>=$5) AND ($6='' OR p.payment_date<=$6) \
          AND ($7='' OR CASE WHEN p.status IN ('cancelled','reversed','voided') THEN 'cancelled' WHEN r.id IS NULL THEN 'ready' ELSE 'issued' END=$7) \
          AND ($8='' OR p.currency=$8) \
          AND ($9!='received' OR p.status='settled' AND j.status='posted')"
}

async fn finance_page(
    c: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    query: &SalesWorkspaceQuery,
    scope: &str,
    cursor: Option<&Cursor>,
) -> Result<SalesWorkspacePage, Error> {
    let inner = if query.tab == "receipts" {
        receipts_page_inner()
    } else {
        invoice_page_inner()
    };
    let reverse = cursor.is_some_and(|value| value.reverse);
    let descending = !reverse;
    let direction = if descending { "DESC" } else { "ASC" };
    let comparison = if descending { "<" } else { ">" };
    let cursor_clause = if cursor.is_some() {
        format!("WHERE (page_key,id) {comparison} ($10,$11)")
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
        .bind(&query.q)
        .bind(query.start_date.as_deref().unwrap_or(""))
        .bind(query.end_date.as_deref().unwrap_or(""))
        .bind(&query.status)
        .bind(query.currency.as_deref().unwrap_or(""))
        .bind(query.queue.as_deref().unwrap_or(""));
    if let Some(cursor) = cursor {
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
        Some(encode_cursor(
            items[0]
                .get("page_key")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?,
            items[0]
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(unavailable)?,
            true,
            scope,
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
            scope,
        )?)
    } else {
        None
    };
    let has_more = next_cursor.is_some();
    Ok(SalesWorkspacePage {
        items,
        next_cursor,
        previous_cursor,
        has_more,
    })
}

pub async fn read_sales_workspace(
    c: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    query: &SalesWorkspaceQuery,
    has_commerce_read: bool,
    commerce: Option<&dyn SalesWorkspaceCommercePort>,
) -> Result<SalesWorkspace, Error> {
    serializable(c).await?;
    validate(query)?;
    if company.is_empty() || company.chars().count() > 200 {
        return Err(unavailable());
    }
    let scope = scope_hash(company, branch, department, query)?;
    let cursor = query.cursor.as_deref().map(decode_cursor).transpose()?;
    if cursor.as_ref().is_some_and(|cursor| cursor.scope != scope) {
        return Err(invalid_cursor());
    }
    let summary: Vec<Value> = sqlx::query_scalar::<_, String>(SUMMARY_SQL)
        .bind(company)
        .bind(branch)
        .bind(department)
        .bind(&query.q)
        .bind(query.start_date.as_deref().unwrap_or(""))
        .bind(query.end_date.as_deref().unwrap_or(""))
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse)
        .collect::<Result<_, _>>()?;
    let received: Vec<Value> = sqlx::query_scalar::<_, String>(RECEIVED_SQL)
        .bind(company)
        .bind(branch)
        .bind(department)
        .bind(&query.q)
        .bind(query.start_date.as_deref().unwrap_or(""))
        .bind(query.end_date.as_deref().unwrap_or(""))
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse)
        .collect::<Result<_, _>>()?;

    if let Some(view) = commerce_view(&query.tab) {
        if !has_commerce_read {
            return Ok(SalesWorkspace {
                query: query.clone(),
                summary,
                received,
                page: None,
                permission_required: Some("commerce.read".to_owned()),
            });
        }
        let port = commerce.ok_or_else(unavailable)?;
        let page = port
            .sales_documents_page(
                c,
                SalesDocumentsPageRequest {
                    view,
                    q: &query.q,
                    status: &query.status,
                    start_date: query.start_date.as_deref(),
                    end_date: query.end_date.as_deref(),
                    cursor: query.cursor.as_deref(),
                },
            )
            .await?;
        return Ok(SalesWorkspace {
            query: query.clone(),
            summary,
            received,
            page: Some(page),
            permission_required: None,
        });
    }

    let page = finance_page(
        c,
        company,
        branch,
        department,
        query,
        &scope,
        cursor.as_ref(),
    )
    .await?;
    Ok(SalesWorkspace {
        query: query.clone(),
        summary,
        received,
        page: Some(page),
        permission_required: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(tab: &str) -> SalesWorkspaceQuery {
        SalesWorkspaceQuery {
            tab: tab.to_owned(),
            q: String::new(),
            status: String::new(),
            start_date: None,
            end_date: None,
            cursor: None,
            currency: None,
            queue: None,
        }
    }

    fn code(error: &Error) -> &str {
        match error {
            Error::Business(error) => &error.code,
            Error::Persistence(error) => error.code,
        }
    }

    #[test]
    fn validate_accepts_every_workspace_tab() {
        for tab in ["quotations", "orders", "invoices", "receipts"] {
            assert!(validate(&query(tab)).is_ok(), "{tab}");
        }
    }

    #[test]
    fn validate_rejects_unknown_tab_and_schema_violations() {
        assert_eq!(
            code(&validate(&query("payments")).unwrap_err()),
            "FINANCE_SALES_QUERY_INVALID"
        );
        let mut wrong = query("receipts");
        wrong.q = "x".repeat(201);
        assert_eq!(
            code(&validate(&wrong).unwrap_err()),
            "FINANCE_SALES_QUERY_INVALID"
        );
        let mut wrong = query("receipts");
        wrong.status = "x".repeat(41);
        assert_eq!(
            code(&validate(&wrong).unwrap_err()),
            "FINANCE_SALES_QUERY_INVALID"
        );
        let mut wrong = query("receipts");
        wrong.queue = Some("pending".to_owned());
        assert_eq!(
            code(&validate(&wrong).unwrap_err()),
            "FINANCE_SALES_QUERY_INVALID"
        );
        let mut wrong = query("receipts");
        wrong.currency = Some("usd".to_owned());
        assert_eq!(
            code(&validate(&wrong).unwrap_err()),
            "FINANCE_SALES_QUERY_INVALID"
        );
        let mut wrong = query("receipts");
        wrong.currency = Some("US".to_owned());
        assert_eq!(
            code(&validate(&wrong).unwrap_err()),
            "FINANCE_SALES_QUERY_INVALID"
        );
        let mut wrong = query("receipts");
        wrong.cursor = Some("x".repeat(2001));
        assert_eq!(
            code(&validate(&wrong).unwrap_err()),
            "FINANCE_SALES_QUERY_INVALID"
        );
    }

    #[test]
    fn validate_rejects_bad_and_inverted_dates() {
        let mut wrong = query("invoices");
        wrong.start_date = Some("2026-1-01".to_owned());
        assert_eq!(
            code(&validate(&wrong).unwrap_err()),
            "FINANCE_SALES_QUERY_INVALID"
        );
        let mut wrong = query("invoices");
        wrong.start_date = Some("2026-02-01".to_owned());
        wrong.end_date = Some("2026-01-01".to_owned());
        let error = validate(&wrong).unwrap_err();
        assert_eq!(code(&error), "FINANCE_SALES_QUERY_INVALID");
        if let Error::Business(error) = &error {
            assert_eq!(error.message, "End date must follow start date.");
        }
        let mut ok = query("invoices");
        ok.start_date = Some("2026-01-01".to_owned());
        ok.end_date = Some("2026-01-01".to_owned());
        assert!(validate(&ok).is_ok());
    }

    #[test]
    fn commerce_view_maps_quotations_and_orders_only() {
        assert_eq!(commerce_view("quotations"), Some("quote"));
        assert_eq!(commerce_view("orders"), Some("sales"));
        assert_eq!(commerce_view("invoices"), None);
        assert_eq!(commerce_view("receipts"), None);
    }

    #[test]
    fn cursor_roundtrips_and_rejects_garbage() {
        let encoded = encode_cursor("2026-01-01 00:00:00+00", "inv-1", false, "scope-1").unwrap();
        let decoded = decode_cursor(&encoded).unwrap();
        assert_eq!(decoded.key, "2026-01-01 00:00:00+00");
        assert_eq!(decoded.id, "inv-1");
        assert!(!decoded.reverse);
        assert_eq!(decoded.scope, "scope-1");
        assert_eq!(
            code(&decode_cursor("not-base64!!").unwrap_err()),
            "INVALID_CURSOR"
        );
        assert_eq!(code(&decode_cursor("").unwrap_err()), "INVALID_CURSOR");
    }

    #[test]
    fn scope_hash_is_stable_and_tab_bound() {
        let first = scope_hash("company-1", None, None, &query("receipts")).unwrap();
        let second = scope_hash("company-1", None, None, &query("receipts")).unwrap();
        assert_eq!(first, second);
        assert_ne!(
            first,
            scope_hash("company-1", None, None, &query("invoices")).unwrap()
        );
        assert_ne!(
            first,
            scope_hash("company-1", Some("branch-1"), None, &query("receipts")).unwrap()
        );
        let mut changed = query("receipts");
        changed.q = "acme".to_owned();
        assert_ne!(
            first,
            scope_hash("company-1", None, None, &changed).unwrap()
        );
    }

    #[test]
    fn workspace_serializes_ts_envelope_with_null_page() {
        let denied = SalesWorkspace {
            query: query("quotations"),
            summary: vec![json!({"currency":"THB","awaiting_minor":10,"overdue_minor":0})],
            received: vec![json!({"currency":"THB","received_minor":5})],
            page: None,
            permission_required: Some("commerce.read".to_owned()),
        };
        let value = serde_json::to_value(&denied).unwrap();
        assert_eq!(value["query"]["tab"], "quotations");
        assert_eq!(value["summary"][0]["awaiting_minor"], 10);
        assert_eq!(value["received"][0]["received_minor"], 5);
        assert!(value["page"].is_null());
        assert_eq!(value["permissionRequired"], "commerce.read");

        let allowed = SalesWorkspace {
            query: query("orders"),
            summary: vec![],
            received: vec![],
            page: Some(SalesWorkspacePage {
                items: vec![json!({"id":"ord-1"})],
                next_cursor: None,
                previous_cursor: None,
                has_more: false,
            }),
            permission_required: None,
        };
        let value = serde_json::to_value(&allowed).unwrap();
        assert_eq!(value["page"]["items"][0]["id"], "ord-1");
        assert_eq!(value["page"]["nextCursor"], Value::Null);
        assert_eq!(value["page"]["hasMore"], false);
        assert!(value["permissionRequired"].is_null());
    }

    #[test]
    fn workspace_query_serializes_dates_in_camel_case() {
        let mut value = query("invoices");
        value.start_date = Some("2026-01-01".to_owned());
        value.q = "acme".to_owned();
        let serialized = serde_json::to_value(&value).unwrap();
        assert_eq!(serialized["startDate"], "2026-01-01");
        assert_eq!(serialized["q"], "acme");
        assert!(serialized.get("endDate").is_none());
        assert!(serialized.get("cursor").is_none());
    }
}
