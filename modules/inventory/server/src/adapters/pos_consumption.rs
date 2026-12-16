//! Inventory-owned stock consumption for the native POS sale completion.
//!
//! POS supplies the already-authorized fulfilment ingredients and the value it
//! captured from the availability projection. Inventory re-reads the locked
//! stock rows, applies the exact weighted value, and fails closed if the
//! expected value no longer matches.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosConsumptionPart {
    pub fulfillment_id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub expected_value_minor: i64,
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn scaled(amount: i64, numerator: i64, denominator: i64) -> Option<i64> {
    if amount < 0 || numerator <= 0 || denominator <= 0 {
        return None;
    }
    let value = (i128::from(amount) * i128::from(numerator) + i128::from(denominator / 2))
        / i128::from(denominator);
    i64::try_from(value).ok()
}

/// Write the POS sale consumption on the caller's open serializable
/// transaction. Returns the exact cost written; never commits.
pub async fn consume_pos_parts(
    c: &mut PgConnection,
    parts: &[PosConsumptionPart],
) -> Result<i64, Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("POS_INVENTORY_TRANSACTION_REQUIRED").into());
    }
    let mut total = 0i64;
    for part in parts {
        if part.quantity_milli <= 0
            || part.expected_value_minor < 0
            || part.fulfillment_id.is_empty()
            || part.warehouse_id.is_empty()
            || part.product_id.is_empty()
        {
            return Err(conflict(
                "POS_STOCK_INVALID",
                "Review the stock consumption.",
            ));
        }
        let stock: Option<(i64, i64)> = sqlx::query_as(
            "SELECT quantity_milli,value_minor FROM commerce_stock WHERE warehouse_id=$1 AND product_id=$2 FOR UPDATE",
        )
        .bind(&part.warehouse_id)
        .bind(&part.product_id)
        .fetch_optional(&mut *c)
        .await?;
        let Some((quantity, value)) = stock else {
            return Err(conflict(
                "POS_STOCK_UNAVAILABLE",
                "Insufficient product or ingredients for this item.",
            ));
        };
        if quantity < part.quantity_milli || value < 0 {
            return Err(conflict(
                "POS_STOCK_UNAVAILABLE",
                "Insufficient product or ingredients for this item.",
            ));
        }
        let consumed = if quantity == part.quantity_milli {
            value
        } else {
            scaled(value, part.quantity_milli, quantity).ok_or_else(|| {
                conflict(
                    "POS_STOCK_CHANGED",
                    "Stock changed. Review it before closing the bill.",
                )
            })?
        };
        if consumed != part.expected_value_minor || consumed > value {
            return Err(conflict(
                "POS_STOCK_CHANGED",
                "Stock changed. Review it before closing the bill.",
            ));
        }
        sqlx::query(
            "UPDATE commerce_stock SET quantity_milli=quantity_milli-$1,value_minor=value_minor-$2,version=version+1 WHERE warehouse_id=$3 AND product_id=$4",
        )
        .bind(part.quantity_milli)
        .bind(consumed)
        .bind(&part.warehouse_id)
        .bind(&part.product_id)
        .execute(&mut *c)
        .await?;
        total = total
            .checked_add(consumed)
            .ok_or_else(|| conflict("POS_STOCK_CHANGED", "Review the stock value."))?;
    }
    Ok(total)
}

/// Return restocked POS items to Inventory on the caller's open serializable
/// transaction. The caller already captured the restored value from the sale.
pub async fn return_pos_parts(
    c: &mut PgConnection,
    parts: &[PosConsumptionPart],
) -> Result<(), Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("POS_INVENTORY_TRANSACTION_REQUIRED").into());
    }
    for part in parts {
        if part.quantity_milli <= 0
            || part.expected_value_minor < 0
            || part.warehouse_id.is_empty()
            || part.product_id.is_empty()
        {
            return Err(conflict("POS_STOCK_INVALID", "Review the stock return."));
        }
        let rows = sqlx::query(
            "UPDATE commerce_stock SET quantity_milli=quantity_milli+$1,value_minor=value_minor+$2,version=version+1 WHERE warehouse_id=$3 AND product_id=$4",
        )
        .bind(part.quantity_milli)
        .bind(part.expected_value_minor)
        .bind(&part.warehouse_id)
        .bind(&part.product_id)
        .execute(&mut *c)
        .await?;
        if rows.rows_affected() != 1 {
            return Err(conflict(
                "POS_STOCK_UNAVAILABLE",
                "The returned stock row is unavailable.",
            ));
        }
    }
    Ok(())
}

/// Verify the actual Inventory ledger before consuming a frozen POS recipe.
/// The caller holds the same serializable unit used for POS and Finance effects.
pub async fn require_pos_consumption_date(
    c: &mut PgConnection,
    company: &str,
    parts: &[PosConsumptionPart],
    date: &str,
) -> Result<(), Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("POS_INVENTORY_TRANSACTION_REQUIRED").into());
    }
    for part in parts {
        let current:Option<bool>=sqlx::query_scalar("SELECT NOT EXISTS(SELECT 1 FROM inventory_ledger m WHERE m.warehouse_id=s.warehouse_id AND m.product_id=s.product_id AND m.movement_date>($3::text::date)::text) FROM commerce_stock s JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE s.warehouse_id=$1 AND s.product_id=$2 AND w.company_id=$4 FOR UPDATE OF s")
            .bind(&part.warehouse_id).bind(&part.product_id).bind(date).bind(company).fetch_optional(&mut *c).await?;
        match current {
            Some(true) => {}
            Some(false) => {
                return Err(conflict(
                    "POS_BACKDATED_STOCK",
                    "A stock movement exists after this food item's business date.",
                ));
            }
            None => {
                return Err(conflict(
                    "POS_STOCK_UNAVAILABLE",
                    "The Company ingredient stock is unavailable.",
                ));
            }
        }
    }
    Ok(())
}
