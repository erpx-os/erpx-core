//! Native Commerce posting setup (owner-local successor of TS
//! `posting-setup.ts` / `sales-goods-posting-setup.ts` initialize flows).
//!
//! Same owner reads as r32 (`commerce_rd_posting_mapping_state` over
//! `commerce_settings`, `commerce_rd_posting_receipt`,
//! `commerce_rd_posting_history_state`, `commerce_rd_guard_posting_absent`)
//! expressed as direct SQL, and the same `settings.initialize` insert plus
//! command receipt the TS path reaches via `nativePostingCommit`. Finance
//! authority/reference validation, purchased-capability leases and the
//! charts/accounts enumeration stay with the composition backend (see the
//! HTTP transport); this adapter runs only on the caller's serializable
//! unit and takes the backend-computed `context_key` as a bind.
use crate::application::pos_posting_setup::{
    PosPostingActor, PosPostingFinanceAuthorityPort, PosPostingLeasesPort, PosPostingPurchasesPort,
    PosPostingSourcesPort,
};
use crate::domain::posting_setup::{
    MANUFACTURING_OPERATION, MAPPING_FIELDS, POSTING_OPERATION, PostingSetupInput,
    SALES_GOODS_OPERATION, SalesGoodsPostingSetupInput, configured_result, conflict,
    parse_posting_setup, parse_sales_goods_posting_setup,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pos_server::public::startup_http::PostingSetupView;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_POSTING_SETUP_UNAVAILABLE",
        "The Commerce posting setup is unavailable.",
    )
    .into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCE_POSTING_SETUP_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("COMMERCE_POSTING_SETUP_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn hash(value: &str) -> String {
    let mut h = Sha256::new();
    h.update(value.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn canonical(input: &PostingSetupInput) -> Value {
    let mut map = serde_json::Map::new();
    map.insert("expectedVersion".into(), json!(0));
    map.insert("contextKey".into(), json!(input.context_key));
    for (k, v) in &input.values {
        map.insert(k.clone(), json!(v));
    }
    map.insert("reason".into(), json!(input.reason));
    Value::Object(map)
}

/// Current `commerce_settings` mapping for one Company, or `None`.
pub async fn current_mapping(
    c: &mut PgConnection,
    company_id: &str,
) -> Result<Option<Value>, Error> {
    serializable(c).await?;
    let row = sqlx::query(
        "SELECT chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id, \
         inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id, \
         output_tax_account_id,cash_account_id FROM commerce_settings WHERE company_id=$1",
    )
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    Ok(row.map(|r| {
        json!({
            "chartId": r.try_get::<String, _>("chart_id").unwrap_or_default(),
            "currency": r.try_get::<String, _>("currency").unwrap_or_default(),
            "receivableAccountId": r.try_get::<String, _>("receivable_account_id").unwrap_or_default(),
            "payableAccountId": r.try_get::<String, _>("payable_account_id").unwrap_or_default(),
            "revenueAccountId": r.try_get::<String, _>("revenue_account_id").unwrap_or_default(),
            "inventoryAccountId": r.try_get::<String, _>("inventory_account_id").unwrap_or_default(),
            "clearingAccountId": r.try_get::<String, _>("clearing_account_id").unwrap_or_default(),
            "cogsAccountId": r.try_get::<String, _>("cogs_account_id").unwrap_or_default(),
            "inputTaxAccountId": r.try_get::<String, _>("input_tax_account_id").unwrap_or_default(),
            "outputTaxAccountId": r.try_get::<String, _>("output_tax_account_id").unwrap_or_default(),
            "cashAccountId": r.try_get::<String, _>("cash_account_id").unwrap_or_default(),
        })
    }))
}

/// Owner-local view core: configured flag + mapping. Charts/accounts and
/// contextKey are Finance-owned facts supplied by the composition backend.
pub async fn posting_setup_view(c: &mut PgConnection, company_id: &str) -> Result<Value, Error> {
    let configuration = current_mapping(c, company_id).await?;
    let configured = configuration.is_some();
    Ok(json!({
        "companyId": company_id,
        "configured": configured,
        "version": if configured { 1 } else { 0 },
        "configuration": configuration,
    }))
}

async fn receipt(
    c: &mut PgConnection,
    key: &str,
    operation: &str,
    actor_id: &str,
    company_id: &str,
) -> Result<Option<Value>, Error> {
    let text: Option<String> = sqlx::query_scalar(
        "SELECT to_jsonb(r)::text FROM command_receipts r WHERE command_id=$1 AND operation=$2 \
         AND record_id=$4 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4",
    )
    .bind(key)
    .bind(operation)
    .bind(actor_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    match text {
        Some(t) => Ok(serde_json::from_str(&t).ok()),
        None => Ok(None),
    }
}

fn receipt_matches(r: &Value, request_hash: &str, company_id: &str) -> bool {
    r.get("request_hash").and_then(Value::as_str) == Some(request_hash)
        && r.get("result_json")
            .and_then(Value::as_str)
            .is_some_and(|s| {
                serde_json::from_str::<Value>(s)
                    .ok()
                    .is_some_and(|j| j.get("id").and_then(Value::as_str) == Some(company_id))
            })
}

/// TS `assertNoHistory` / `commerce_rd_posting_history_state`: any Commerce
/// source history blocks the original posting-setup initialize.
const HISTORY_SQL: &str = "SELECT EXISTS(SELECT 1 FROM commerce_orders WHERE company_id=$1) \
     OR EXISTS(SELECT 1 FROM commerce_stock_moves m JOIN commerce_warehouses w ON w.id=m.warehouse_id WHERE w.company_id=$1) \
     OR EXISTS(SELECT 1 FROM commerce_stock s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=$1 AND (s.quantity_milli<>0 OR s.value_minor<>0)) \
     OR EXISTS(SELECT 1 FROM commerce_goods_valuations WHERE company_id=$1)";

/// D2 (OC39 §5.1): Sales-goods initialize blocks only on goods economics
/// (`commerce_rd_sales_goods_posting_document_state` `goods`), not on order
/// history alone — an unfulfilled order does not invent prior goods
/// valuation, so the service-before-goods flow stays legal.
const GOODS_HISTORY_SQL: &str = "SELECT EXISTS(SELECT 1 FROM commerce_fulfillment_lines fl JOIN commerce_fulfillments f ON f.id=fl.fulfillment_id JOIN commerce_order_lines l ON l.id=fl.order_line_id JOIN commerce_orders o ON o.id=l.order_id WHERE o.company_id=$1 AND l.item_type='stock') \
     OR EXISTS(SELECT 1 FROM commerce_goods_valuations WHERE company_id=$1) \
     OR EXISTS(SELECT 1 FROM commerce_stock_moves m JOIN commerce_warehouses w ON w.id=m.warehouse_id WHERE w.company_id=$1) \
     OR EXISTS(SELECT 1 FROM commerce_stock s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=$1 AND (s.quantity_milli<>0 OR s.value_minor<>0)) \
     OR EXISTS(SELECT 1 FROM inventory_ledger l JOIN commerce_warehouses w ON w.id=l.warehouse_id WHERE w.company_id=$1) \
     OR EXISTS(SELECT 1 FROM inventory_lot_balances b JOIN commerce_warehouses w ON w.id=b.warehouse_id WHERE w.company_id=$1 AND (b.quantity_milli<>0 OR b.value_minor<>0))";

async fn has_history(
    c: &mut PgConnection,
    company_id: &str,
    goods_only: bool,
) -> Result<bool, Error> {
    let sql = if goods_only {
        GOODS_HISTORY_SQL
    } else {
        HISTORY_SQL
    };
    let history: bool = sqlx::query_scalar(sql)
        .bind(company_id)
        .fetch_one(&mut *c)
        .await?;
    Ok(history)
}

struct Initialize<'a> {
    company_id: &'a str,
    actor_id: &'a str,
    input: &'a PostingSetupInput,
    key: &'a str,
    now: i64,
    operation: &'a str,
    context_code: &'a str,
    already_code: &'static str,
    history_code: &'static str,
    history_message: &'static str,
    goods_only: bool,
}

async fn initialize(c: &mut PgConnection, init: Initialize<'_>) -> Result<Value, Error> {
    let Initialize {
        company_id,
        actor_id,
        input,
        key,
        now,
        operation,
        context_code,
        already_code,
        history_code,
        history_message,
        goods_only,
    } = init;
    serializable(c).await?;
    let request_hash = hash(&canonical(input).to_string());
    let result = configured_result(company_id);
    if let Some(r) = receipt(c, key, operation, actor_id, company_id).await? {
        if !receipt_matches(&r, &request_hash, company_id) {
            return Err(conflict(
                "COMMERCE_POSTING_SOURCE_CHANGED",
                "The original Company posting mapping changed before completion.",
            )
            .into());
        }
        return Ok(result);
    }
    if current_mapping(c, company_id).await?.is_some() {
        return Err(conflict(
            already_code,
            "The existing Company posting mapping is retained. Initial setup cannot replace it.",
        )
        .into());
    }
    // Backend-computed context key arrives in `context_code`; empty means
    // the composition layer already validated it inside its unit.
    if !context_code.is_empty() && context_code != input.context_key {
        return Err(conflict(
            "COMMERCE_POSTING_CONTEXT_CHANGED",
            "The selected work context or accounting references changed. Keep your draft and review the current setup.",
        )
        .into());
    }
    if has_history(c, company_id, goods_only).await? {
        return Err(conflict(history_code, history_message).into());
    }
    let inserted = sqlx::query(
        "INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id, \
         payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id, \
         cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT(company_id) DO NOTHING",
    )
    .bind(company_id)
    .bind(input.get("chartId").unwrap_or_default())
    .bind(input.get("currency").unwrap_or_default())
    .bind(input.get("receivableAccountId").unwrap_or_default())
    .bind(input.get("payableAccountId").unwrap_or_default())
    .bind(input.get("revenueAccountId").unwrap_or_default())
    .bind(input.get("inventoryAccountId").unwrap_or_default())
    .bind(input.get("clearingAccountId").unwrap_or_default())
    .bind(input.get("cogsAccountId").unwrap_or_default())
    .bind(input.get("inputTaxAccountId").unwrap_or_default())
    .bind(input.get("outputTaxAccountId").unwrap_or_default())
    .bind(input.get("cashAccountId").unwrap_or_default())
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if inserted != 1 {
        return Err(conflict(
            already_code,
            "The existing Company posting mapping is retained.",
        )
        .into());
    }
    let authority = json!({"companyId": company_id});
    let receipt_rows = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(actor_id)
    .bind(&request_hash)
    .bind(company_id)
    .bind(result.to_string())
    .bind(authority.to_string())
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if receipt_rows != 1 {
        return Err(conflict(
            "COMMERCE_POSTING_SOURCE_CHANGED",
            "The original Company posting mapping changed before completion.",
        )
        .into());
    }
    let _ = MAPPING_FIELDS;
    Ok(result)
}

/// Initialize (or replay) the Commerce posting mapping. `expected_context`
/// is the backend-computed context key; pass `""` when the composition
/// layer already validated it inside its unit.
pub async fn initialize_posting_setup(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    raw: &Value,
    key: &str,
    now: i64,
    expected_context: &str,
) -> Result<Value, Error> {
    let input: PostingSetupInput = parse_posting_setup(raw).map_err(Error::from)?;
    initialize(
        c,
        Initialize {
            company_id,
            actor_id,
            input: &input,
            key,
            now,
            operation: POSTING_OPERATION,
            context_code: expected_context,
            already_code: "COMMERCE_POSTING_ALREADY_CONFIGURED",
            history_code: "COMMERCE_POSTING_HISTORY_REQUIRES_REVIEW",
            history_message: "Existing Commerce source history needs its original owner reconciliation; initial setup cannot rebind it.",
            goods_only: false,
        },
    )
    .await
}

/// Initialize (or replay) the Sales goods posting mapping.
pub async fn initialize_sales_goods_posting_setup(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    raw: &Value,
    key: &str,
    now: i64,
    expected_context: &str,
) -> Result<Value, Error> {
    let parsed: SalesGoodsPostingSetupInput =
        parse_sales_goods_posting_setup(raw).map_err(Error::from)?;
    initialize(
        c,
        Initialize {
            company_id,
            actor_id,
            input: &parsed.base,
            key,
            now,
            operation: SALES_GOODS_OPERATION,
            context_code: expected_context,
            already_code: "COMMERCE_POSTING_ALREADY_CONFIGURED",
            history_code: "SALES_GOODS_POSTING_HISTORY_REQUIRES_REVIEW",
            history_message: "Goods economics without their original mapping require owner reconciliation. Initial Sales setup cannot repair them.",
            goods_only: true,
        },
    )
    .await
}

/// Initialize (or replay) the Manufacturing posting mapping. The input
/// schema is the Sales-goods schema (`expectedSalesDefaults` required),
/// exactly as the deleted TS owner aliased it. Composition enforces the
/// full TS manufacturing refusal (document goods + production/stock
/// economics + finance history-invalid + defaults clauses) before calling
/// this writer inside the same serializable unit; the owner probe here
/// therefore stays goods-only (`GOODS_HISTORY_SQL`, the document-goods
/// predicate again) as defense in depth. The commerce any-history probe
/// (`goods_only=false`) would reject TS-legal order-only companies whose
/// history clause is satisfied by approved defaults — flip only with a
/// recorded decision.
pub async fn initialize_manufacturing_posting_setup(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    raw: &Value,
    key: &str,
    now: i64,
    expected_context: &str,
) -> Result<Value, Error> {
    let parsed: SalesGoodsPostingSetupInput =
        parse_sales_goods_posting_setup(raw).map_err(Error::from)?;
    initialize(
        c,
        Initialize {
            company_id,
            actor_id,
            input: &parsed.base,
            key,
            now,
            operation: MANUFACTURING_OPERATION,
            context_code: expected_context,
            already_code: "COMMERCE_POSTING_ALREADY_CONFIGURED",
            history_code: "MANUFACTURING_POSTING_HISTORY_REQUIRES_REVIEW",
            history_message: "Original Stock/production economics or invalid financial lineage require their original owner reconciliation. Initial setup cannot rebind them.",
            goods_only: true,
        },
    )
    .await
}

/// Pg wrapper for the POS posting-setup read assembler: the
/// `current` future is backed by the existing `current_mapping` row
/// read and polled only at the TS `current()` step, so gate 1 and the
/// purchase gate never touch SQL. The caller owns the serializable
/// Holding write unit; persistence failures (e.g. missing
/// transaction) collapse to the assembler's unavailable error.
pub async fn pos_posting_setup_read<L, A, P, S>(
    c: &mut PgConnection,
    actor: &PosPostingActor,
    leases: &L,
    finance_authority: &A,
    purchases: &P,
    sources: &S,
) -> Result<PostingSetupView, Error>
where
    L: PosPostingLeasesPort,
    A: PosPostingFinanceAuthorityPort,
    P: PosPostingPurchasesPort,
    S: PosPostingSourcesPort,
{
    let company_id = actor.company_id.clone();
    let connection = &mut *c;
    let current = async move {
        match current_mapping(connection, &company_id).await {
            Ok(value) => Ok(value),
            Err(PgTransactionError::Business(error)) => Err(error),
            Err(PgTransactionError::Persistence(_)) => Err(BusinessError::new(
                FailureKind::Unavailable,
                "COMMERCE_POS_POSTING_SETUP_UNAVAILABLE",
                "The POS posting setup is unavailable.",
            )),
        }
    };
    crate::application::pos_posting_setup::assemble(
        actor,
        leases,
        finance_authority,
        purchases,
        sources,
        current,
    )
    .await
    .map_err(Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_predicates_split_posting_any_vs_sales_goods_only() {
        // Posting-setup keeps the TS any-history probe.
        assert!(HISTORY_SQL.starts_with("SELECT EXISTS(SELECT 1 FROM commerce_orders"));
        // D2: sales-goods uses the goods-only predicate — no standalone
        // orders probe, but stock-movement/ledger/lot economics block.
        assert!(!GOODS_HISTORY_SQL.starts_with("SELECT EXISTS(SELECT 1 FROM commerce_orders"));
        assert!(GOODS_HISTORY_SQL.contains("commerce_goods_valuations"));
        assert!(GOODS_HISTORY_SQL.contains("inventory_ledger"));
        assert!(GOODS_HISTORY_SQL.contains("inventory_lot_balances"));
        assert!(GOODS_HISTORY_SQL.contains("l.item_type='stock'"));
    }
}
