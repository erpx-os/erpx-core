//! Native Commerce returns (owner-local successor of TS
//! `requestCommerceReturn` / `decideCommerceReturn` /
//! `completeCommerceReturn` in `application/commerce.ts`).
//!
//! Commerce-owned state only: `commerce_returns` + `commerce_return_lines`
//! writes (same shapes as owner-write `return.create` / `return.line` /
//! `return.reject` / `return.approve` / `return.post`), the fulfillment
//! version bump, remaining-quantity guards and the command receipts.
//! Finance credit/stock journals, lot/serial stock moves, quality holds,
//! refund obligations, attachment bindings, permission and
//! purchased-capability gates stay with the composition backend, which
//! supplies the journal ids bound on approve (see the HTTP transport).
use crate::domain::commerce_returns::{
    APPROVE_OPERATION, COMPLETE_OPERATION, REJECT_OPERATION, REQUEST_OPERATION,
    ReturnCompleteInput, ReturnDecisionInput, ReturnRequestInput, conflict, parse_return_complete,
    parse_return_decision, parse_return_request, quantity_milli, return_completion_values,
    scaled_amount,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;
type LotRow = (String, String, String, i64, i64, i64, i64, i64);
type PreparedRow = (String, String, i64, i64, i64, i64, i64, i64, Vec<LotRow>);

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_RETURN_UNAVAILABLE",
        "The Commerce return service is unavailable.",
    )
    .into()
}
fn changed() -> Error {
    conflict(
        "RETURN_SOURCE_CHANGED",
        "The original return source changed before completion.",
    )
    .into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCE_RETURN_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("COMMERCE_RETURN_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn hash(value: &str) -> String {
    let mut h = Sha256::new();
    h.update(value.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

async fn receipt(
    c: &mut PgConnection,
    key: &str,
    operation: &str,
    record_id: &str,
    actor_id: &str,
    company_id: &str,
    request_hash: &str,
) -> Result<Option<Value>, Error> {
    let text: Option<String> = sqlx::query_scalar(
        "SELECT to_jsonb(r)::text FROM command_receipts r WHERE command_id=$1 AND operation=$2 \
         AND record_id=$3 AND actor_id=$4 AND authority_json::jsonb->>'companyId'=$5",
    )
    .bind(key)
    .bind(operation)
    .bind(record_id)
    .bind(actor_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    match text {
        Some(t) => {
            let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
            if v.get("request_hash").and_then(Value::as_str) != Some(request_hash) {
                return Err(changed());
            }
            let result: Value = v
                .get("result_json")
                .and_then(Value::as_str)
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(Value::Null);
            Ok(Some(result))
        }
        None => Ok(None),
    }
}

struct ReceiptWrite<'a> {
    key: &'a str,
    operation: &'a str,
    actor_id: &'a str,
    company_id: &'a str,
    record_id: &'a str,
    request_hash: &'a str,
    result: &'a Value,
    now: i64,
}

async fn write_receipt(c: &mut PgConnection, w: ReceiptWrite<'_>) -> Result<(), Error> {
    let ReceiptWrite {
        key,
        operation,
        actor_id,
        company_id,
        record_id,
        request_hash,
        result,
        now,
    } = w;
    let authority = json!({"companyId": company_id});
    let rows = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(actor_id)
    .bind(request_hash)
    .bind(record_id)
    .bind(result.to_string())
    .bind(authority.to_string())
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if rows != 1 {
        return Err(changed());
    }
    Ok(())
}

/// Request a return against an invoiced fulfillment
/// (`POST fulfillments/{id}/returns`). Purchase financials follow the
/// posted supplier-bill match; lot allocations and sales Quality
/// evidence mirror the TS application guards. Attachment binding
/// stays with the composition backend.
pub async fn request_return(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    fulfillment_id: &str,
    raw: &Value,
    key: &str,
    now: i64,
) -> Result<Value, Error> {
    let input: ReturnRequestInput = parse_return_request(raw).map_err(Error::from)?;
    serializable(c).await?;
    let return_id = format!("return-{key}");
    let request_hash = hash(&json!({"fulfillmentId":fulfillment_id,"input":raw}).to_string());
    if let Some(prev) = receipt(
        c,
        key,
        REQUEST_OPERATION,
        &return_id,
        actor_id,
        company_id,
        &request_hash,
    )
    .await?
    {
        return Ok(prev);
    }
    let fulfillment = sqlx::query(
        "SELECT f.id,f.order_id,f.invoice_id,o.kind,f.fulfillment_date,o.warehouse_id,o.branch_id, \
         f.version, i.status invoice_status, i.party_id \
         FROM commerce_fulfillments f \
         JOIN commerce_orders o ON o.id=f.order_id \
         LEFT JOIN finance_invoices i ON i.id=f.invoice_id \
         WHERE f.id=$1 AND o.company_id=$2",
    )
    .bind(fulfillment_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    let f = match fulfillment {
        Some(row) => row,
        None => {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "INVOICED_FULFILLMENT_NOT_FOUND",
                "An invoiced receipt or delivery was not found.",
            )
            .into());
        }
    };
    let invoice_status: String = f.try_get("invoice_status").unwrap_or_default();
    if !["posted", "partially_paid", "paid"].contains(&invoice_status.as_str()) {
        return Err(conflict(
            "POSTED_INVOICE_REQUIRED",
            "Post the related invoice before requesting a return.",
        )
        .into());
    }
    let fulfillment_date: String = f.try_get("fulfillment_date").unwrap_or_default();
    if input.date < fulfillment_date {
        return Err(BusinessError::invalid(
            "INVALID_RETURN_DATE",
            "Return date cannot precede the original stock movement.",
        )
        .into());
    }
    let version: i64 = f.try_get("version").unwrap_or(0);
    if version != input.expected_version {
        return Err(conflict(
            "VERSION_CONFLICT",
            "The fulfillment changed. Refresh the order.",
        )
        .into());
    }
    let kind: String = f.try_get("kind").unwrap_or_default();
    let return_kind = if kind == "purchase" {
        "supplier_return"
    } else {
        "customer_return"
    };
    let err = crate::domain::commerce_returns::request_invalid();
    let invoice_id: Option<String> = f.try_get("invoice_id").ok();
    let warehouse_id: Option<String> = f.try_get("warehouse_id").ok();
    let mut subtotal: i64 = 0;
    let mut tax: i64 = 0;
    let mut prepared: Vec<PreparedRow> = Vec::new();
    for (index, line) in input.lines.iter().enumerate() {
        let row = sqlx::query(
            "SELECT fl.id,ol.product_id,ol.item_type,p.tracking_mode,fl.quantity_milli,fl.value_minor,fl.subtotal_minor,fl.tax_minor, \
             COALESCE(prior.q,0) prior_q,COALESCE(prior.v,0) prior_v, \
             COALESCE(prior.s,0) prior_s,COALESCE(prior.t,0) prior_t,COALESCE(prior.e,0) prior_e \
             FROM commerce_fulfillment_lines fl \
             JOIN commerce_order_lines ol ON ol.id=fl.order_line_id \
             JOIN commerce_products p ON p.id=ol.product_id \
             LEFT JOIN (SELECT rl.fulfillment_line_id id,SUM(rl.quantity_milli) q,SUM(rl.value_minor) v, \
               SUM(rl.subtotal_minor) s,SUM(rl.tax_minor) t,SUM(rl.expected_subtotal_minor) e FROM commerce_return_lines rl \
               JOIN commerce_returns r ON r.id=rl.return_id WHERE r.status<>'rejected' \
               GROUP BY rl.fulfillment_line_id) prior ON prior.id=fl.id \
             WHERE fl.id=$1 AND fl.fulfillment_id=$2",
        )
        .bind(&line.line_id)
        .bind(fulfillment_id)
        .fetch_optional(&mut *c)
        .await?;
        let row = match row {
            Some(r) => r,
            None => {
                return Err(BusinessError::invalid(
                    "RETURN_LINE_INVALID",
                    "Fulfillment line not found.",
                )
                .into());
            }
        };
        let item_type: String = row.try_get("item_type").unwrap_or_default();
        if kind == "sales" && item_type != "service" {
            if line.quality_due_date.is_empty() || line.quality_due_date < input.date {
                return Err(BusinessError::invalid(
                    "RETURN_QUALITY_DUE_DATE_REQUIRED",
                    "Choose a Quality review date on or after the customer return date.",
                )
                .into());
            }
            if line.condition_note.chars().count() < 3 {
                return Err(BusinessError::invalid(
                    "RETURN_CONDITION_EVIDENCE_REQUIRED",
                    "Describe the returned item condition for Quality review.",
                )
                .into());
            }
        }
        let (financial_subtotal, financial_tax) = if kind == "purchase" {
            match sqlx::query(
                "SELECT l.subtotal_minor,l.tax_minor FROM procurement_bill_match_lines l \
                 JOIN procurement_bill_matches m ON m.id=l.match_id \
                 WHERE m.invoice_id=$1 AND m.status='posted' AND l.fulfillment_line_id=$2",
            )
            .bind(invoice_id.as_deref())
            .bind(&line.line_id)
            .fetch_optional(&mut *c)
            .await?
            {
                Some(matched) => (
                    matched.try_get::<i64, _>("subtotal_minor").unwrap_or(0),
                    matched.try_get::<i64, _>("tax_minor").unwrap_or(0),
                ),
                None => (
                    row.try_get("subtotal_minor").unwrap_or(0),
                    row.try_get("tax_minor").unwrap_or(0),
                ),
            }
        } else {
            (
                row.try_get("subtotal_minor").unwrap_or(0),
                row.try_get("tax_minor").unwrap_or(0),
            )
        };
        let qty = quantity_milli(&line.quantity, &err).map_err(Error::from)?;
        let qty_total: i64 = row.try_get("quantity_milli").unwrap_or(0);
        let remaining = qty_total - row.try_get::<i64, _>("prior_q").unwrap_or(0);
        if qty > remaining {
            return Err(BusinessError::invalid(
                "OVER_RETURN",
                "Return quantity exceeds the unreturned fulfillment quantity.",
            )
            .into());
        }
        let exact = qty == remaining;
        let tracking_mode: String = row.try_get("tracking_mode").unwrap_or_default();
        let mut lots: Vec<LotRow> = Vec::new();
        let value = if tracking_mode == "none" {
            if !line.allocations.is_empty() {
                return Err(BusinessError::invalid(
                    "RETURN_LOT_NOT_ALLOWED",
                    "Lot allocations are only valid for tracked products.",
                )
                .into());
            }
            if exact {
                row.try_get::<i64, _>("value_minor").unwrap_or(0)
                    - row.try_get::<i64, _>("prior_v").unwrap_or(0)
            } else {
                scaled_amount(row.try_get("value_minor").unwrap_or(0), qty, qty_total)
                    .ok_or_else(unavailable)?
            }
        } else {
            if line.allocations.is_empty() {
                return Err(BusinessError::invalid(
                    "RETURN_LOT_REQUIRED",
                    "Select the fulfilled lot or serial being returned.",
                )
                .into());
            }
            let mut selected: i64 = 0;
            let mut lot_value_total: i64 = 0;
            for (lot_index, selection) in line.allocations.iter().enumerate() {
                let allocation = sqlx::query(
                    "SELECT a.id,a.quantity_milli,a.value_minor,l.tracking_mode \
                     FROM inventory_fulfillment_lot_allocations a \
                     JOIN inventory_lots l ON l.id=a.lot_id \
                     WHERE a.fulfillment_line_id=$1 AND a.lot_id=$2",
                )
                .bind(&line.line_id)
                .bind(&selection.lot_id)
                .fetch_optional(&mut *c)
                .await?;
                let allocation = match allocation {
                    Some(a) => a,
                    None => {
                        return Err(BusinessError::invalid(
                            "RETURN_LOT_INVALID",
                            "Choose a lot or serial from the original fulfillment.",
                        )
                        .into());
                    }
                };
                let allocation_id: String = allocation.try_get("id").unwrap_or_default();
                let prior_lot = sqlx::query(
                    "SELECT COALESCE(SUM(a.quantity_milli),0) q,COALESCE(SUM(a.value_minor),0) v \
                     FROM commerce_return_lot_allocations a \
                     JOIN commerce_return_lines rl ON rl.id=a.return_line_id \
                     JOIN commerce_returns r ON r.id=rl.return_id \
                     WHERE a.fulfillment_allocation_id=$1 AND r.status<>'rejected'",
                )
                .bind(&allocation_id)
                .fetch_one(&mut *c)
                .await?;
                let lot_qty = quantity_milli(&selection.quantity, &err).map_err(Error::from)?;
                let alloc_total: i64 = allocation.try_get("quantity_milli").unwrap_or(0);
                let lot_remaining = alloc_total - prior_lot.try_get::<i64, _>("q").unwrap_or(0);
                if lot_qty > lot_remaining {
                    return Err(BusinessError::invalid(
                        "OVER_RETURN_LOT",
                        "Returned lot or serial quantity exceeds the unreturned fulfillment allocation.",
                    )
                    .into());
                }
                let lot_tracking: String = allocation.try_get("tracking_mode").unwrap_or_default();
                if lot_tracking == "serial" && lot_qty != 1000 {
                    return Err(BusinessError::invalid(
                        "SERIAL_QUANTITY_INVALID",
                        "Return a serial number as one whole unit.",
                    )
                    .into());
                }
                let alloc_value: i64 = allocation.try_get("value_minor").unwrap_or(0);
                let lot_value = if lot_qty == lot_remaining {
                    alloc_value - prior_lot.try_get::<i64, _>("v").unwrap_or(0)
                } else {
                    scaled_amount(alloc_value, lot_qty, alloc_total).ok_or_else(unavailable)?
                };
                let balance = sqlx::query(
                    "SELECT quantity_milli,value_minor,version FROM inventory_lot_balances \
                     WHERE lot_id=$1 AND warehouse_id=$2",
                )
                .bind(&selection.lot_id)
                .bind(warehouse_id.as_deref())
                .fetch_optional(&mut *c)
                .await?;
                if kind == "purchase"
                    && balance.as_ref().is_none_or(|b| {
                        b.try_get::<i64, _>("quantity_milli").unwrap_or(0) < lot_qty
                    })
                {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "RETURN_LOT_STOCK_UNAVAILABLE",
                        "The selected supplier-return lot is no longer available in this warehouse.",
                    )
                    .into());
                }
                let (snapshot_q, snapshot_v, snapshot_version) = match &balance {
                    Some(b) => (
                        b.try_get("quantity_milli").unwrap_or(0),
                        b.try_get("value_minor").unwrap_or(0),
                        b.try_get("version").unwrap_or(0),
                    ),
                    None => (0, 0, 0),
                };
                lots.push((
                    format!("{return_id}-{index}-lot-{lot_index}"),
                    allocation_id,
                    selection.lot_id.clone(),
                    lot_qty,
                    lot_value,
                    snapshot_q,
                    snapshot_v,
                    snapshot_version,
                ));
                selected += lot_qty;
                lot_value_total += lot_value;
            }
            if selected != qty {
                return Err(BusinessError::invalid(
                    "RETURN_LOT_TOTAL_MISMATCH",
                    "Returned lot or serial quantities must equal the fulfillment line return quantity.",
                )
                .into());
            }
            lot_value_total
        };
        let line_subtotal = if exact {
            financial_subtotal - row.try_get::<i64, _>("prior_s").unwrap_or(0)
        } else {
            scaled_amount(financial_subtotal, qty, qty_total).ok_or_else(unavailable)?
        };
        let line_tax = if exact {
            financial_tax - row.try_get::<i64, _>("prior_t").unwrap_or(0)
        } else {
            scaled_amount(financial_tax, qty, qty_total).ok_or_else(unavailable)?
        };
        let line_subtotal_total: i64 = row.try_get("subtotal_minor").unwrap_or(0);
        let expected_subtotal = if exact {
            line_subtotal_total - row.try_get::<i64, _>("prior_e").unwrap_or(0)
        } else {
            scaled_amount(line_subtotal_total, qty, qty_total).ok_or_else(unavailable)?
        };
        subtotal += line_subtotal;
        tax += line_tax;
        prepared.push((
            format!("{return_id}-{index}"),
            row.try_get::<String, _>("product_id").unwrap_or_default(),
            qty,
            value,
            line_subtotal,
            line_tax,
            index as i64,
            expected_subtotal,
            lots,
        ));
    }
    let total = subtotal + tax;
    let number = format!(
        "{}-{}",
        if return_kind == "supplier_return" {
            "SR"
        } else {
            "CR"
        },
        hash(key)[..24].to_uppercase()
    );
    let order_id: String = f.try_get("order_id").unwrap_or_default();
    let branch_id: Option<String> = f.try_get("branch_id").ok();
    let inserted = sqlx::query(
        "INSERT INTO commerce_returns(id,company_id,branch_id,order_id,fulfillment_id,invoice_id,kind,number,return_date,reason,subtotal_minor,tax_minor,total_minor,requested_by,created_at,updated_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16) ON CONFLICT(id) DO NOTHING",
    )
    .bind(&return_id)
    .bind(company_id)
    .bind(&branch_id)
    .bind(&order_id)
    .bind(fulfillment_id)
    .bind(&invoice_id)
    .bind(return_kind)
    .bind(&number)
    .bind(&input.date)
    .bind(&input.reason)
    .bind(subtotal)
    .bind(tax)
    .bind(total)
    .bind(actor_id)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if inserted != 1 {
        return Err(changed());
    }
    for (index, line) in input.lines.iter().enumerate() {
        let p = &prepared[index];
        sqlx::query(
            "INSERT INTO commerce_return_lines(id,return_id,fulfillment_line_id,product_id,quantity_milli,value_minor,subtotal_minor,tax_minor,ordinal,condition_code,condition_note,quality_due_date,expected_subtotal_minor) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
        )
        .bind(&p.0)
        .bind(&return_id)
        .bind(&line.line_id)
        .bind(&p.1)
        .bind(p.2)
        .bind(p.3)
        .bind(p.4)
        .bind(p.5)
        .bind(p.6)
        .bind(&line.condition)
        .bind(if line.condition_note.is_empty() { None } else { Some(&line.condition_note) })
        .bind(if line.quality_due_date.is_empty() { None } else { Some(&line.quality_due_date) })
        .bind(p.7)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?;
        for lot in &p.8 {
            sqlx::query(
                "INSERT INTO commerce_return_lot_allocations(id,return_line_id,fulfillment_allocation_id,lot_id,quantity_milli,value_minor,snapshot_quantity_milli,snapshot_value_minor,snapshot_version) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
            )
            .bind(&lot.0)
            .bind(&p.0)
            .bind(&lot.1)
            .bind(&lot.2)
            .bind(lot.3)
            .bind(lot.4)
            .bind(lot.5)
            .bind(lot.6)
            .bind(lot.7)
            .execute(&mut *c)
            .await
            .map_err(|_| unavailable())?;
        }
    }
    let bumped = sqlx::query(
        "UPDATE commerce_fulfillments SET version=version+1 WHERE id=$1 AND version=$2",
    )
    .bind(fulfillment_id)
    .bind(input.expected_version)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if bumped != 1 {
        return Err(conflict(
            "VERSION_CONFLICT",
            "The fulfillment changed. Refresh the order.",
        )
        .into());
    }
    let result = json!({"id": return_id, "orderId": order_id, "status": "requested", "version": 1});
    write_receipt(
        c,
        ReceiptWrite {
            key,
            operation: REQUEST_OPERATION,
            actor_id,
            company_id,
            record_id: &return_id,
            request_hash: &request_hash,
            result: &result,
            now,
        },
    )
    .await?;
    Ok(result)
}

async fn return_row(
    c: &mut PgConnection,
    company_id: &str,
    return_id: &str,
) -> Result<Option<sqlx::postgres::PgRow>, Error> {
    Ok(sqlx::query(
        "SELECT r.id,r.order_id,r.invoice_id,r.kind,r.status,r.version,r.requested_by,r.total_minor,r.subtotal_minor,r.tax_minor,r.return_date \
         FROM commerce_returns r WHERE r.id=$1 AND r.company_id=$2",
    )
    .bind(return_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?)
}

/// Decide a return (`POST returns/{id}/approve|reject`).
/// Approve binds backend-supplied journal ids plus the proportional
/// base credit and goods-FX journal id (TS `prepareCommerceReturns4`);
/// stock/journal effects stay with the composition backend inside the
/// same unit.
pub struct DecideReturn<'a> {
    pub company_id: &'a str,
    pub actor_id: &'a str,
    pub return_id: &'a str,
    pub approve: bool,
    pub raw: &'a Value,
    pub key: &'a str,
    pub now: i64,
    pub stock_journal_id: Option<&'a str>,
    pub credit_journal_id: Option<&'a str>,
    pub base_credit_minor: Option<i64>,
    pub goods_fx_journal_id: Option<&'a str>,
}

pub async fn decide_return(
    c: &mut PgConnection,
    args: DecideReturn<'_>,
) -> Result<Value, Error> {
    let DecideReturn {
        company_id,
        actor_id,
        return_id,
        approve,
        raw,
        key,
        now,
        stock_journal_id,
        credit_journal_id,
        base_credit_minor,
        goods_fx_journal_id,
    } = args;
    let input: ReturnDecisionInput = parse_return_decision(raw).map_err(Error::from)?;
    serializable(c).await?;
    let operation = if approve {
        APPROVE_OPERATION
    } else {
        REJECT_OPERATION
    };
    let request_hash = hash(&raw.to_string());
    let result_version = input.expected_version + 1;
    let result = if approve {
        // TS parity: stockJournalId is present only when a stock journal exists.
        let mut object = json!({"id": return_id, "status": "approved", "version": result_version,
               "creditJournalId": credit_journal_id});
        if let Some(stock) = stock_journal_id {
            object
                .as_object_mut()
                .unwrap()
                .insert("stockJournalId".into(), json!(stock));
        }
        if let Some(goods_fx) = goods_fx_journal_id {
            object
                .as_object_mut()
                .unwrap()
                .insert("goodsFxJournalId".into(), json!(goods_fx));
        }
        object
    } else {
        json!({"id": return_id, "status": "rejected", "version": result_version})
    };
    if let Some(prev) = receipt(
        c,
        key,
        operation,
        return_id,
        actor_id,
        company_id,
        &request_hash,
    )
    .await?
    {
        return Ok(prev);
    }
    let row = match return_row(c, company_id, return_id).await? {
        Some(r) => r,
        None => {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "RETURN_NOT_FOUND",
                "Return request not found.",
            )
            .into());
        }
    };
    if approve && credit_journal_id.is_none() {
        return Err(unavailable());
    }
    let order_id: String = row.try_get("order_id").unwrap_or_default();
    let result = {
        let mut v = result;
        v.as_object_mut()
            .unwrap()
            .insert("orderId".into(), json!(order_id));
        v
    };
    let rows = if approve {
        sqlx::query(
            "UPDATE commerce_returns SET status='approved',approved_by=$1,stock_journal_id=$2,credit_journal_id=$3,base_credit_minor=$4,goods_fx_journal_id=$5,version=version+1,updated_at=$6 \
             WHERE id=$7 AND company_id=$8 AND version=$9 AND status='requested'",
        )
        .bind(actor_id)
        .bind(stock_journal_id)
        .bind(credit_journal_id)
        .bind(base_credit_minor)
        .bind(goods_fx_journal_id)
        .bind(now)
        .bind(return_id)
        .bind(company_id)
        .bind(input.expected_version)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .rows_affected()
    } else {
        sqlx::query(
            "UPDATE commerce_returns SET status='rejected',approved_by=$1,reason=reason||'\nRejected: '||$2,version=version+1,updated_at=$3 \
             WHERE id=$4 AND company_id=$5 AND version=$6 AND status='requested'",
        )
        .bind(actor_id)
        .bind(&input.reason)
        .bind(now)
        .bind(return_id)
        .bind(company_id)
        .bind(input.expected_version)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .rows_affected()
    };
    if rows != 1 {
        return Err(conflict(
            "VERSION_CONFLICT",
            "The return changed. Refresh and try again.",
        )
        .into());
    }
    write_receipt(
        c,
        ReceiptWrite {
            key,
            operation,
            actor_id,
            company_id,
            record_id: return_id,
            request_hash: &request_hash,
            result: &result,
            now,
        },
    )
    .await?;
    Ok(result)
}

/// Complete a return (`POST returns/{id}/complete`): applies the pure
/// credit/refund split, posts the Commerce return state and receipt.
/// Invoice credit application and refund obligations stay with the
/// composition backend in the same unit.
pub struct CompleteReturn<'a> {
    pub company_id: &'a str,
    pub actor_id: &'a str,
    pub return_id: &'a str,
    pub raw: &'a Value,
    pub key: &'a str,
    pub now: i64,
    pub carried_base_credit_minor: i64,
    pub invoice_outstanding_minor: i64,
    pub invoice_base_outstanding_minor: i64,
}

pub async fn complete_return(
    c: &mut PgConnection,
    args: CompleteReturn<'_>,
) -> Result<Value, Error> {
    let CompleteReturn {
        company_id,
        actor_id,
        return_id,
        raw,
        key,
        now,
        carried_base_credit_minor,
        invoice_outstanding_minor,
        invoice_base_outstanding_minor,
    } = args;
    let input: ReturnCompleteInput = parse_return_complete(raw).map_err(Error::from)?;
    serializable(c).await?;
    let request_hash = hash(&raw.to_string());
    if let Some(prev) = receipt(
        c,
        key,
        COMPLETE_OPERATION,
        return_id,
        actor_id,
        company_id,
        &request_hash,
    )
    .await?
    {
        return Ok(prev);
    }
    let row = match return_row(c, company_id, return_id).await? {
        Some(r) => r,
        None => {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "RETURN_NOT_FOUND",
                "Return request not found.",
            )
            .into());
        }
    };
    let total: i64 = row.try_get("total_minor").unwrap_or(0);
    let order_id: String = row.try_get("order_id").unwrap_or_default();
    let (credited, refund, base_credited, base_refund, _fx) = return_completion_values(
        total,
        carried_base_credit_minor,
        invoice_outstanding_minor,
        invoice_base_outstanding_minor,
    );
    let refund_id = if refund != 0 {
        Some(format!("refund-{return_id}"))
    } else {
        None
    };
    let rows = sqlx::query(
        "UPDATE commerce_returns SET status='posted',credited_minor=$1,refund_minor=$2,base_credit_minor=$3,base_credited_minor=$4,base_refund_minor=$5,version=version+1,updated_at=$6 \
         WHERE id=$7 AND company_id=$8 AND version=$9 AND status='approved'",
    )
    .bind(credited)
    .bind(refund)
    .bind(carried_base_credit_minor)
    .bind(base_credited)
    .bind(base_refund)
    .bind(now)
    .bind(return_id)
    .bind(company_id)
    .bind(input.expected_version)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if rows != 1 {
        return Err(conflict(
            "VERSION_CONFLICT",
            "The return changed. Refresh and try again.",
        )
        .into());
    }
    let result = json!({
        "id": return_id, "orderId": order_id, "status": "posted",
        "version": input.expected_version + 1,
        "creditedMinor": credited, "refundMinor": refund, "refundId": refund_id
    });
    write_receipt(
        c,
        ReceiptWrite {
            key,
            operation: COMPLETE_OPERATION,
            actor_id,
            company_id,
            record_id: return_id,
            request_hash: &request_hash,
            result: &result,
            now,
        },
    )
    .await?;
    Ok(result)
}
