//! PostgreSQL adapter for the native Ecommerce wave2 owner-write registry.
//!
//! The caller owns one serializable Holding transaction. Only Ecommerce-owned
//! rows plus the shared command ledger are written here; no product, customer,
//! warehouse, Sales, Inventory or Finance row is touched. All SQL lives here,
//! inside the owner crate. Each closed kind maps to fixed owner SQL with bound
//! positional values (data only), never to caller-supplied SQL text.
use crate::checkout::application::wave2::{
    LedgerEntry, MoneySnapshotWriter, OwnerWriteFuture, OwnerWriteRepository, StoredReceipt,
    checkout_identity, checkout_owner_result, checkout_replay, checkout_result, persist_write,
};
use crate::shared::domain::actor::EcommerceActor;
use crate::cart::domain::cart::{
    CreateCheckout, ValidatedCheckout, added_subtotal_units, checkout_create_values, empty_cart,
};
use crate::checkout::domain::wave2::{OwnerWrite, WAVE2_OPERATION, parse_owner_write, unavailable};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
fn invalid() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_WAVE2_VALUE_INVALID",
        "Review the E-commerce write values.",
    )
}

fn s(values: &[Value], index: usize) -> Result<String, Error> {
    values
        .get(index)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| invalid().into())
}
fn n(values: &[Value], index: usize) -> Result<i64, Error> {
    values
        .get(index)
        .and_then(Value::as_i64)
        .ok_or_else(|| invalid().into())
}
fn ns(values: &[Value], index: usize) -> Result<Option<String>, Error> {
    match values.get(index) {
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(Value::Null) | None => Ok(None),
        _ => Err(invalid().into()),
    }
}

fn tenant(values: &[Value], index: usize, company: &str) -> Result<String, Error> {
    let supplied = s(values, index)?;
    if company.is_empty() || supplied != company {
        return Err(invalid().into());
    }
    Ok(supplied)
}

const RECEIPT_SQL: &str = "SELECT request_hash,result_json::jsonb AS result_json,operation,authority_json \
     FROM command_receipts WHERE command_id=$1";

fn snapshot_matches(
    snapshot: &[Value],
    company: &str,
    source_type: &str,
    source_id: Option<&str>,
    amount_kind: &str,
    currency: &str,
    amount: i64,
) -> bool {
    snapshot.len() == 12
        && snapshot.first().and_then(Value::as_str) == Some(company)
        && snapshot[1].as_str() == Some(source_type)
        && match source_id {
            Some(id) => snapshot[2].as_str() == Some(id),
            None => snapshot[2].as_str().is_some_and(|value| !value.is_empty()),
        }
        && snapshot[3].as_str() == Some(amount_kind)
        && snapshot[5].as_str() == Some(currency)
        && snapshot[7].as_i64().or_else(|| {
            snapshot[7]
                .as_str()
                .and_then(|value| value.parse::<i64>().ok())
        }) == Some(amount)
}

fn receipt_scope_matches(operation: Option<&str>, authority_json: Option<&str>, company: &str) -> bool {
    !company.is_empty()
        && operation == Some(WAVE2_OPERATION)
        && authority_json
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .is_some_and(|authority| {
                authority.get("companyId").and_then(Value::as_str) == Some(company)
            })
}

const CHANNEL_CREATE_SQL: &str = "INSERT INTO ecommerce_channels\
     (id,company_id,name,channel_type,configuration_json,status,created_by,\
     reviewed_by,version,created_at,updated_at) \
     VALUES($1,$2,$3,$4,$5,'draft',$6,NULL,1,$7,$8) ON CONFLICT(id) DO NOTHING";
const CART_ADD_LINE_SQL: &str = "INSERT INTO ecommerce_cart_lines\
     (id,cart_id,listing_id,listing_version,product_id,quantity_milli,price_minor,ordinal) \
     SELECT $1,$2,$3,$4,$5,$6,$7,\
            COALESCE((SELECT MAX(ordinal)+1 FROM ecommerce_cart_lines WHERE cart_id=$2),0) \
     WHERE EXISTS(SELECT 1 FROM ecommerce_carts c \
                  WHERE c.id=$2 AND c.company_id=$9 AND c.version=$8 AND c.status='open') \
       AND EXISTS(SELECT 1 FROM ecommerce_listings l \
                  JOIN ecommerce_channels ch ON ch.id=l.channel_id \
                  WHERE l.id=$3 AND l.version=$4 AND l.status='published' \
                    AND l.product_id=$5 AND l.price_minor=$7 \
                    AND ch.status='active' AND ch.company_id=$9 \
                    AND l.currency=(SELECT currency FROM ecommerce_carts WHERE id=$2)) \
     ON CONFLICT(cart_id,listing_id) DO UPDATE SET \
     quantity_milli=ecommerce_cart_lines.quantity_milli+excluded.quantity_milli";
const CART_ADD_LINE_BUMP_SQL: &str =
    "UPDATE ecommerce_carts SET version=version+1,updated_at=$1 \
     WHERE id=$2 AND company_id=$4 AND version=$3 AND status='open'";
const CART_VERSION_BUMP_SQL: &str =
    "UPDATE ecommerce_carts SET version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3";
const CART_ABANDON_SQL: &str = "UPDATE ecommerce_carts SET status='abandoned',version=version+1,updated_at=$1 \
     WHERE id=$2 AND company_id=$4 AND status='open' AND version=$3 \
     AND NOT EXISTS(SELECT 1 FROM ecommerce_checkouts WHERE cart_id=$2)";
const CHECKOUT_CART_SQL: &str =
    "UPDATE ecommerce_carts SET status='checked_out',version=version+1,updated_at=$1 \
     WHERE id=$2 AND company_id=$4 AND version=$3 AND status='open'";
const CHECKOUT_ORDER_SQL: &str =
    "INSERT INTO ecommerce_checkouts \
     (id,cart_id,cart_version,sales_order_id,sales_order_version,status,created_by,version,created_at,updated_at) \
     SELECT $3,$4,$5,o.id,o.version,'submitted',$6,1,$7,$8 FROM commerce_orders o \
     WHERE o.id=$1 AND o.company_id=$2 AND o.kind='sales' AND o.state='submitted' AND o.version=$9 \
     ON CONFLICT DO NOTHING RETURNING sales_order_version";
const CHECKOUT_VERSION_SQL: &str =
    "SELECT co.version,co.sales_order_id FROM ecommerce_checkouts co \
     JOIN ecommerce_carts c ON c.id=co.cart_id WHERE co.id=$1 AND c.company_id=$2";
const CHECKOUT_CONFIRM_SQL: &str = "UPDATE ecommerce_checkouts co \
     SET status='confirmed',sales_order_version=$1,version=co.version+1,updated_at=$2 \
     FROM ecommerce_carts c WHERE c.id=co.cart_id AND c.company_id=$5 \
       AND co.id=$3 AND co.version=$4 AND co.status='submitted'";
const FULFILLMENT_EXISTS_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM commerce_fulfillments WHERE id=$1 AND order_id=$2)";
const CHECKOUT_FULFILLMENT_SQL: &str = "UPDATE ecommerce_checkouts co \
     SET status=$1,sales_order_version=$2,version=co.version+1,updated_at=$3 \
     FROM ecommerce_carts c WHERE c.id=co.cart_id AND c.company_id=$6 \
       AND co.id=$4 AND co.version=$5";
const RETURN_EXISTS_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM commerce_returns WHERE id=$1 AND company_id=$2 AND order_id=$3 \
     AND fulfillment_id=$4)";
const RETURN_FULFILLMENT_SQL: &str =
    "SELECT EXISTS(SELECT 1 FROM commerce_fulfillments WHERE id=$1 AND order_id=$2 AND version=$3)";
const CHECKOUT_RETURN_SQL: &str = "UPDATE ecommerce_checkouts co \
     SET version=co.version+1,updated_at=$1 \
     FROM ecommerce_carts c WHERE c.id=co.cart_id AND c.company_id=$4 \
       AND co.id=$2 AND co.version=$3";
const CHANNEL_REVIEW_SQL: &str =
    "UPDATE ecommerce_channels SET status=$1,reviewed_by=$2,version=version+1,updated_at=$3 \
     WHERE id=$4 AND company_id=$8 AND version=$5 AND status=$6 AND ($7='retire' OR created_by<>$2)";
const LISTING_REVIEW_SQL: &str =
    "UPDATE ecommerce_listings l SET status=$1,reviewed_by=$2,version=l.version+1,updated_at=$3 \
     FROM ecommerce_channels c WHERE l.channel_id=c.id AND c.company_id=$8 \
       AND l.id=$4 AND l.version=$5 AND l.status=$6 AND ($7='retire' OR l.created_by<>$2)";

pub struct PgOwnerWrite<'c> {
    connection: &'c mut PgConnection,
    company: String,
    money: Option<Arc<dyn MoneySnapshotWriter>>,
}

impl<'c> PgOwnerWrite<'c> {
    pub fn new(connection: &'c mut PgConnection, scope: &str) -> Self {
        Self {
            connection,
            company: scope.to_owned(),
            money: None,
        }
    }

    /// Composition binds the Finance owner for cart-line quote evidence.
    pub fn with_money(mut self, money: Arc<dyn MoneySnapshotWriter>) -> Self {
        self.money = Some(money);
        self
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("ECOMMERCE_WAVE2_TRANSACTION_REQUIRED").into());
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(PersistenceError::new("ECOMMERCE_WAVE2_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    pub async fn replay_checkout_create(
        &mut self,
        actor: &EcommerceActor,
        command: &CreateCheckout,
        now: TimestampMillis,
    ) -> Result<Option<Value>, Error> {
        actor.require_read(now)?;
        actor.require_write(now)?;
        if actor.company_id.as_str() != self.company {
            return Err(invalid().into());
        }
        let input = command.validate()?;
        self.lock_command(command.key.as_str()).await?;
        let Some(receipt) = self.receipt(command.key.as_str()).await? else {
            return Ok(None);
        };
        let hash = self.request_hash(&checkout_identity(actor, &input)).await?;
        Ok(Some(checkout_replay(&input, &hash, receipt)?))
    }

    pub async fn persist_checkout_create(
        &mut self,
        actor: &EcommerceActor,
        command: &CreateCheckout,
        sales_order_id: String,
        sales_order_version: i64,
        now: TimestampMillis,
    ) -> Result<Value, Error> {
        actor.require_read(now)?;
        actor.require_write(now)?;
        if actor.company_id.as_str() != self.company {
            return Err(invalid().into());
        }
        let input = command.validate()?;
        let hash = self.request_hash(&checkout_identity(actor, &input)).await?;
        let result = checkout_result(&input);
        let owner_result = checkout_owner_result(&input);
        let checkout = ValidatedCheckout {
            id: input.id,
            cart_id: input.cart_id,
            expected_version: input.expected_version,
            sales_order_id,
        };
        let user = actor.user_id.as_str();
        let write = parse_owner_write(&serde_json::json!({
            "kind": "checkout.create",
            "recordId": checkout.id,
            "values": checkout_create_values(&checkout, user, now.get()),
        }))?;
        if n(&write.values, 6)? != sales_order_version {
            return Err(conflict(
                "ECOMMERCE_CHECKOUT_SOURCE_CHANGED",
                "The submitted order version changed.",
            )
            .into());
        }
        persist_write(self, user, &command.key, &write, &hash, &owner_result, now).await?;
        Ok(result)
    }

    async fn insert_ledger(&mut self, entry: &LedgerEntry<'_>) -> Result<(), Error> {
        let authority = serde_json::json!({"companyId": &self.company}).to_string();
        let changed = sqlx::query(
            "INSERT INTO command_receipts\
             (command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
        )
        .bind(format!("wave2:{}", entry.key))
        .bind(entry.operation)
        .bind(entry.actor_id)
        .bind(entry.request_hash)
        .bind(entry.record_id)
        .bind(entry.result.to_string())
        .bind(entry.now)
        .bind(&authority)
        .execute(&mut *self.connection)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(conflict("IDEMPOTENCY_CONFLICT", "This command was already used.").into());
        }
        sqlx::query(
            "INSERT INTO audit_events\
             (id,command_id,actor_id,assignment_id,action,record_type,record_id,\
             record_version,purpose,created_at,authority_json) \
             VALUES(gen_random_uuid()::text,$1,$2,$2,$3,$4,$5,1,$3,$6,$7)",
        )
        .bind(entry.key)
        .bind(entry.actor_id)
        .bind(entry.operation)
        .bind(entry.record_type)
        .bind(entry.record_id)
        .bind(entry.now)
        .bind(&authority)
        .execute(&mut *self.connection)
        .await?;
        let payload = serde_json::json!({
            "companyId": &self.company,
            "recordId": entry.record_id,
            "result": entry.result,
        });
        sqlx::query(
            "INSERT INTO outbox_events\
             (id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,\
             payload_json,created_at) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,1,$5,$6)",
        )
        .bind(entry.key)
        .bind(entry.operation)
        .bind(entry.record_type)
        .bind(entry.record_id)
        .bind(payload.to_string())
        .bind(entry.now)
        .execute(&mut *self.connection)
        .await?;
        Ok(())
    }

    async fn apply_owner(&mut self, write: &OwnerWrite) -> Result<(), Error> {
        let v = &write.values;
        match write.kind {
            "channel_create" => {
                let changed = sqlx::query(CHANNEL_CREATE_SQL)
                    .bind(s(v, 0)?)
                    .bind(tenant(v, 1, &self.company)?)
                    .bind(s(v, 2)?)
                    .bind(s(v, 3)?)
                    .bind(s(v, 4)?)
                    .bind(s(v, 5)?)
                    .bind(n(v, 6)?)
                    .bind(n(v, 7)?)
                    .execute(&mut *self.connection)
                    .await?
                    .rows_affected();
                if changed != 1 {
                    return Err(conflict(
                        "ECOMMERCE_CHANNEL_SOURCE_CHANGED",
                        "Channel identity already exists.",
                    )
                    .into());
                }
            }
            "listing_create" => {
                // values: [id, channelId, productId, title, currency, priceMinor,
                //          createdBy, createdAt, updatedAt, moneyJson]
                let company = self.company.clone();
                let changed = sqlx::query(
                    "INSERT INTO ecommerce_listings\
                     (id,channel_id,product_id,title,currency,price_minor,status,created_by,\
                     reviewed_by,version,created_at,updated_at) \
                     SELECT $1,$2,$3,$4,$5,$6,'draft',$7,NULL,1,$8,$9 \
                     WHERE EXISTS(SELECT 1 FROM ecommerce_channels \
                                  WHERE id=$2 AND company_id=$10 AND status='active') \
                       AND EXISTS(SELECT 1 FROM commerce_products \
                                  WHERE id=$3 AND company_id=$10 AND status='active') \
                     ON CONFLICT(id) DO NOTHING",
                )
                .bind(s(v, 0)?)
                .bind(s(v, 1)?)
                .bind(s(v, 2)?)
                .bind(s(v, 3)?)
                .bind(s(v, 4)?)
                .bind(n(v, 5)?)
                .bind(s(v, 6)?)
                .bind(n(v, 7)?)
                .bind(n(v, 8)?)
                .bind(&company)
                .execute(&mut *self.connection)
                .await?
                .rows_affected();
                if changed != 1 {
                    return Err(conflict(
                        "ECOMMERCE_LISTING_SOURCE_CHANGED",
                        "Listing requires an active channel and product.",
                    )
                    .into());
                }
                let money = self.money.clone().ok_or_else(unavailable)?;
                let snapshot: Vec<Value> = serde_json::from_str(v[9].as_str().ok_or_else(invalid)?)
                    .map_err(|_| invalid())?;
                if !snapshot_matches(
                    &snapshot,
                    &company,
                    "ecommerce_listing",
                    Some(&s(v, 0)?),
                    "unit_price",
                    &s(v, 4)?,
                    n(v, 5)?,
                ) {
                    return Err(invalid().into());
                }
                money.insert(&mut *self.connection, &snapshot).await?;
            }
            "cart_create" => {
                // An open cart requires the active channel and customer party
                // that the retired TS assertions checked.
                let changed = sqlx::query(
                    "INSERT INTO ecommerce_carts\
                     (id,company_id,branch_id,department_id,channel_id,party_id,warehouse_id,\
                     currency,status,created_by,version,created_at,updated_at) \
                     SELECT $1,$2,$3,$4,$5,$6,$7,$8,'open',$9,1,$10,$11 \
                     WHERE EXISTS(SELECT 1 FROM ecommerce_channels \
                                  WHERE id=$5 AND company_id=$2 AND status='active') \
                       AND EXISTS(SELECT 1 FROM finance_parties \
                                  WHERE id=$6 AND company_id=$2 AND kind='customer' AND status='active') \
                     ON CONFLICT(id) DO NOTHING",
                )
                .bind(s(v, 0)?)
                .bind(tenant(v, 1, &self.company)?)
                .bind(ns(v, 2)?)
                .bind(ns(v, 3)?)
                .bind(s(v, 4)?)
                .bind(s(v, 5)?)
                .bind(s(v, 6)?)
                .bind(s(v, 7)?)
                .bind(s(v, 8)?)
                .bind(n(v, 9)?)
                .bind(n(v, 10)?)
                .execute(&mut *self.connection)
                .await?
                .rows_affected();
                if changed != 1 {
                    return Err(conflict(
                        "ECOMMERCE_CART_SOURCE_CHANGED",
                        "Cart requires an active channel and customer.",
                    )
                    .into());
                }
            }
            "cart_add_line" => {
                // values: [lineId, cartId, listingId, listingVersion, productId,
                //          quantityMilli, priceMinor, createdAt, expectedVersion, moneyJson]
                let company = self.company.clone();
                let changed = sqlx::query(CART_ADD_LINE_SQL)
                    .bind(s(v, 0)?)
                    .bind(s(v, 1)?)
                    .bind(s(v, 2)?)
                    .bind(n(v, 3)?)
                    .bind(s(v, 4)?)
                    .bind(n(v, 5)?)
                    .bind(n(v, 6)?)
                    .bind(n(v, 8)?)
                    .bind(&company)
                    .execute(&mut *self.connection)
                    .await?
                    .rows_affected();
                if changed != 1 {
                    return Err(conflict(
                        "ECOMMERCE_CART_SOURCE_CHANGED",
                        "Cart or listing changed before the line was added.",
                    )
                    .into());
                }
                let bumped = sqlx::query(CART_ADD_LINE_BUMP_SQL)
                    .bind(n(v, 7)?)
                    .bind(s(v, 1)?)
                    .bind(n(v, 8)?)
                    .bind(&company)
                    .execute(&mut *self.connection)
                    .await?
                    .rows_affected();
                if bumped != 1 {
                    return Err(conflict(
                        "ECOMMERCE_CART_SOURCE_CHANGED",
                        "Cart changed before the line was added.",
                    )
                    .into());
                }
                let money = self.money.clone().ok_or_else(unavailable)?;
                let snapshot: Vec<Value> = serde_json::from_str(v[9].as_str().ok_or_else(invalid)?)
                    .map_err(|_| invalid())?;
                let amount =
                    added_subtotal_units(n(v, 5)?, n(v, 6)?).ok_or_else(invalid)?;
                let currency: String = sqlx::query_scalar(
                    "SELECT currency FROM ecommerce_carts WHERE id=$1 AND company_id=$2",
                )
                .bind(s(v, 1)?)
                .bind(&company)
                .fetch_one(&mut *self.connection)
                .await?;
                if !snapshot_matches(
                    &snapshot,
                    &company,
                    "ecommerce_cart_command",
                    None,
                    "added_subtotal",
                    &currency,
                    amount,
                ) {
                    return Err(invalid().into());
                }
                money.insert(&mut *self.connection, &snapshot).await?;
            }
            "cart_version_bump" => {
                let company = self.company.clone();
                let changed = sqlx::query(CART_VERSION_BUMP_SQL)
                    .bind(n(v, 0)?)
                    .bind(s(v, 1)?)
                    .bind(&company)
                    .execute(&mut *self.connection)
                    .await?
                    .rows_affected();
                if changed != 1 {
                    return Err(conflict(
                        "ECOMMERCE_CART_SOURCE_CHANGED",
                        "Cart changed before it was updated.",
                    )
                    .into());
                }
            }
            "cart_abandon" => {
                let company = self.company.clone();
                let changed = sqlx::query(CART_ABANDON_SQL)
                    .bind(n(v, 0)?)
                    .bind(s(v, 1)?)
                    .bind(n(v, 2)?)
                    .bind(&company)
                .execute(&mut *self.connection)
                .await?
                .rows_affected();
                if changed != 1 {
                    return Err(conflict(
                        "ECOMMERCE_CART_SOURCE_CHANGED",
                        "Cart cannot be abandoned.",
                    )
                    .into());
                }
            }
            "checkout_create" => {
                // values: [now, cartId, checkoutId, cartId, expectedVersion, orderId, 2, userId, now, now]
                if s(v, 1)? != s(v, 3)? {
                    return Err(invalid().into());
                }
                let company = self.company.clone();
                let changed = sqlx::query(CHECKOUT_CART_SQL)
                    .bind(n(v, 0)?)
                    .bind(s(v, 1)?)
                    .bind(n(v, 4)?)
                    .bind(&company)
                .execute(&mut *self.connection)
                .await?
                .rows_affected();
                if changed != 1 {
                    return Err(conflict(
                        "ECOMMERCE_CART_SOURCE_CHANGED",
                        "Cart changed or was checked out.",
                    )
                    .into());
                }
                // Retained TS order: CAS first, then the empty-cart refusal,
                // before the checkout row exists. The caller transaction
                // rolls the cart update back with this error.
                let has_lines: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM ecommerce_cart_lines WHERE cart_id=$1)",
                )
                .bind(s(v, 1)?)
                .fetch_one(&mut *self.connection)
                .await?;
                if !has_lines {
                    return Err(empty_cart().into());
                }
                let submitted_version = n(v, 6)?;
                let inserted_version: Option<i64> = sqlx::query_scalar(CHECKOUT_ORDER_SQL)
                    .bind(s(v, 5)?)
                    .bind(&company)
                    .bind(s(v, 2)?)
                    .bind(s(v, 3)?)
                    .bind(n(v, 4)?)
                    .bind(s(v, 7)?)
                    .bind(n(v, 8)?)
                    .bind(n(v, 9)?)
                    .bind(submitted_version)
                    .fetch_optional(&mut *self.connection)
                    .await?;
                if inserted_version != Some(submitted_version) {
                    return Err(conflict(
                        "ECOMMERCE_CHECKOUT_SOURCE_CHANGED",
                        "Checkout requires the current submitted sales order version.",
                    )
                    .into());
                }
            }
            "checkout_confirm" => {
                let company = self.company.clone();
                let changed = sqlx::query(CHECKOUT_CONFIRM_SQL)
                    .bind(n(v, 0)?)
                    .bind(n(v, 1)?)
                    .bind(s(v, 2)?)
                    .bind(n(v, 3)?)
                    .bind(&company)
                .execute(&mut *self.connection)
                .await?
                .rows_affected();
                if changed != 1 {
                    return Err(conflict(
                        "ECOMMERCE_CHECKOUT_SOURCE_CHANGED",
                        "Checkout cannot be confirmed.",
                    )
                    .into());
                }
            }
            "checkout_fulfillment" => {
                // values: [status, salesOrderVersion, now, checkoutId, linksJson, expectedVersion]
                let company = self.company.clone();
                let checkout_id = s(v, 3)?;
                let found = sqlx::query(CHECKOUT_VERSION_SQL)
                    .bind(&checkout_id)
                    .bind(&company)
                    .fetch_optional(&mut *self.connection)
                    .await?;
                let Some(found) = found else {
                    return Err(conflict(
                        "ECOMMERCE_CHECKOUT_SOURCE_CHANGED",
                        "Checkout changed before fulfillment.",
                    )
                    .into());
                };
                let current: i64 = found.try_get("version")?;
                let sales_order_id: String = found.try_get("sales_order_id")?;
                if current != n(v, 5)? {
                    return Err(conflict(
                        "ECOMMERCE_CHECKOUT_SOURCE_CHANGED",
                        "Checkout changed before fulfillment.",
                    )
                    .into());
                }
                let links: Vec<Vec<Value>> =
                    serde_json::from_str(v[4].as_str().ok_or_else(invalid)?)
                        .map_err(|_| invalid())?;
                for link in links {
                    if link.len() != 6 || link[1].as_str() != Some(checkout_id.as_str()) {
                        return Err(invalid().into());
                    }
                    let fulfillment_current: bool = sqlx::query_scalar(FULFILLMENT_EXISTS_SQL)
                        .bind(link[2].as_str().ok_or_else(invalid)?)
                        .bind(&sales_order_id)
                        .fetch_one(&mut *self.connection)
                        .await?;
                    if !fulfillment_current {
                        return Err(conflict(
                            "ECOMMERCE_CHECKOUT_SOURCE_CHANGED",
                            "Fulfillment does not belong to this checkout.",
                        )
                        .into());
                    }
                    sqlx::query(
                        "INSERT INTO ecommerce_fulfillment_links\
                         (id,checkout_id,fulfillment_id,source_order_version,status,created_at) \
                         VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(fulfillment_id) DO NOTHING",
                    )
                    .bind(link[0].as_str().ok_or_else(invalid)?)
                    .bind(link[1].as_str().ok_or_else(invalid)?)
                    .bind(link[2].as_str().ok_or_else(invalid)?)
                    .bind(link[3].as_i64().ok_or_else(invalid)?)
                    .bind(link[4].as_str().ok_or_else(invalid)?)
                    .bind(link[5].as_i64().ok_or_else(invalid)?)
                    .execute(&mut *self.connection)
                    .await?;
                }
                let changed = sqlx::query(CHECKOUT_FULFILLMENT_SQL)
                    .bind(s(v, 0)?)
                    .bind(n(v, 1)?)
                    .bind(n(v, 2)?)
                    .bind(&checkout_id)
                    .bind(n(v, 5)?)
                    .bind(&company)
                .execute(&mut *self.connection)
                .await?
                .rows_affected();
                if changed != 1 {
                    return Err(conflict(
                        "ECOMMERCE_CHECKOUT_SOURCE_CHANGED",
                        "Checkout changed before fulfillment.",
                    )
                    .into());
                }
            }
            "checkout_return" => {
                // values: [linkId, checkoutId, fulfillmentId, commerceReturnId,
                //          fulfillmentVersion, returnStatus, now, now, checkoutId, expectedVersion]
                let company = self.company.clone();
                let checkout_id = s(v, 8)?;
                if s(v, 1)? != checkout_id {
                    return Err(invalid().into());
                }
                let found = sqlx::query(CHECKOUT_VERSION_SQL)
                    .bind(&checkout_id)
                    .bind(&company)
                    .fetch_optional(&mut *self.connection)
                    .await?;
                let Some(found) = found else {
                    return Err(conflict(
                        "ECOMMERCE_CHECKOUT_SOURCE_CHANGED",
                        "Checkout changed before return.",
                    )
                    .into());
                };
                let current: i64 = found.try_get("version")?;
                let sales_order_id: String = found.try_get("sales_order_id")?;
                if current != n(v, 9)? {
                    return Err(conflict(
                        "ECOMMERCE_CHECKOUT_SOURCE_CHANGED",
                        "Checkout changed before return.",
                    )
                    .into());
                }
                let return_current: bool = sqlx::query_scalar(RETURN_EXISTS_SQL)
                    .bind(s(v, 3)?)
                    .bind(&company)
                    .bind(&sales_order_id)
                    .bind(s(v, 2)?)
                    .fetch_one(&mut *self.connection)
                    .await?;
                if !return_current {
                    return Err(conflict(
                        "ECOMMERCE_CHECKOUT_SOURCE_CHANGED",
                        "Return does not belong to this checkout.",
                    )
                    .into());
                }
                let fulfillment_current: bool = sqlx::query_scalar(RETURN_FULFILLMENT_SQL)
                    .bind(s(v, 2)?)
                    .bind(&sales_order_id)
                    .bind(n(v, 4)?)
                    .fetch_one(&mut *self.connection)
                    .await?;
                if !fulfillment_current {
                    return Err(conflict(
                        "ECOMMERCE_CHECKOUT_SOURCE_CHANGED",
                        "Fulfillment does not belong to this checkout.",
                    )
                    .into());
                }
                sqlx::query(
                    "INSERT INTO ecommerce_return_links\
                     (id,checkout_id,fulfillment_id,commerce_return_id,source_fulfillment_version,\
                     status,created_at) VALUES($1,$2,$3,$4,$5,$6,$7) \
                     ON CONFLICT(id) DO NOTHING",
                )
                .bind(s(v, 0)?)
                .bind(s(v, 1)?)
                .bind(s(v, 2)?)
                .bind(s(v, 3)?)
                .bind(n(v, 4)?)
                .bind(s(v, 5)?)
                .bind(n(v, 6)?)
                .execute(&mut *self.connection)
                .await?;
                let changed = sqlx::query(CHECKOUT_RETURN_SQL)
                    .bind(n(v, 7)?)
                    .bind(&checkout_id)
                    .bind(n(v, 9)?)
                    .bind(&company)
                .execute(&mut *self.connection)
                .await?
                .rows_affected();
                if changed != 1 {
                    return Err(conflict(
                        "ECOMMERCE_CHECKOUT_SOURCE_CHANGED",
                        "Checkout changed before return.",
                    )
                    .into());
                }
            }
            "channel_review" | "listing_review" => {
                let sql = if write.kind == "channel_review" {
                    CHANNEL_REVIEW_SQL
                } else {
                    LISTING_REVIEW_SQL
                };
                let company = self.company.clone();
                // values: [status, userId, now, id, expectedVersion, expectedStatus, action]
                let changed = sqlx::query(sql)
                    .bind(s(v, 0)?)
                    .bind(s(v, 1)?)
                    .bind(n(v, 2)?)
                    .bind(s(v, 3)?)
                    .bind(n(v, 4)?)
                    .bind(s(v, 5)?)
                    .bind(s(v, 6)?)
                    .bind(&company)
                    .execute(&mut *self.connection)
                    .await?
                    .rows_affected();
                if changed != 1 {
                    return Err(conflict(
                        "ECOMMERCE_REVIEW_SOURCE_CHANGED",
                        "The record changed or requires an independent reviewer.",
                    )
                    .into());
                }
            }
            _ => return Err(invalid().into()),
        }
        Ok(())
    }
}

impl OwnerWriteRepository for PgOwnerWrite<'_> {
    type Error = Error;

    fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }

    fn lock_command<'a>(&'a mut self, key: &'a str) -> OwnerWriteFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("ecommerce-wave2:{key}"))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn request_hash<'a>(
        &'a mut self,
        identity: &'a str,
    ) -> OwnerWriteFuture<'a, String, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            Ok(
                sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
                    .bind(identity)
                    .fetch_one(&mut *self.connection)
                    .await?,
            )
        })
    }

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> OwnerWriteFuture<'a, Option<StoredReceipt>, Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(RECEIPT_SQL)
                .bind(format!("wave2:{key}"))
                .fetch_optional(&mut *self.connection)
                .await?;
            let Some(row) = row else { return Ok(None) };
            let operation: Option<String> = row.try_get("operation")?;
            let authority_json: Option<String> = row.try_get("authority_json")?;
            if !receipt_scope_matches(operation.as_deref(), authority_json.as_deref(), &self.company)
            {
                return Err(conflict("IDEMPOTENCY_CONFLICT", "This command was already used.").into());
            }
            Ok(Some(StoredReceipt {
                request_hash: row.try_get("request_hash")?,
                result: row.try_get::<Option<Value>, _>("result_json")?,
            }))
        })
    }

    fn ledger<'a>(
        &'a mut self,
        entry: &'a LedgerEntry<'a>,
    ) -> OwnerWriteFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            self.insert_ledger(entry).await
        })
    }

    fn apply<'a>(&'a mut self, write: &'a OwnerWrite) -> OwnerWriteFuture<'a, (), Self::Error> {
        Box::pin(async move {
            self.ready().await?;
            self.apply_owner(write).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Value {
        Value::String(value.to_owned())
    }

    fn snap(source_type: &str, source_id: &str, kind: &str, currency: &str, amount: Value) -> Vec<Value> {
        vec![
            text("company-1"),
            text(source_type),
            text(source_id),
            text(kind),
            text("2026-01-01"),
            text(currency),
            Value::from(2),
            amount,
            text("70"),
            Value::Null,
            Value::from(false),
            Value::from(1),
        ]
    }

    #[test]
    fn snapshot_must_match_source_amount_and_currency() {
        let listing = snap("ecommerce_listing", "listing-1", "unit_price", "THB", text("2500"));
        assert!(snapshot_matches(
            &listing,
            "company-1",
            "ecommerce_listing",
            Some("listing-1"),
            "unit_price",
            "THB",
            2500,
        ));
        let numeric = snap("ecommerce_listing", "listing-1", "unit_price", "THB", Value::from(2500));
        assert!(snapshot_matches(
            &numeric,
            "company-1",
            "ecommerce_listing",
            Some("listing-1"),
            "unit_price",
            "THB",
            2500,
        ));
        for forged in [
            snap("ecommerce_listing", "listing-1", "unit_price", "THB", text("2499")),
            snap("ecommerce_listing", "other", "unit_price", "THB", text("2500")),
            snap("ecommerce_listing", "listing-1", "unit_price", "USD", text("2500")),
            snap("ecommerce_cart_command", "listing-1", "unit_price", "THB", text("2500")),
            snap("ecommerce_listing", "listing-1", "added_subtotal", "THB", text("2500")),
            snap("ecommerce_listing", "listing-1", "unit_price", "THB", text("x")),
        ] {
            assert!(!snapshot_matches(
                &forged,
                "company-1",
                "ecommerce_listing",
                Some("listing-1"),
                "unit_price",
                "THB",
                2500,
            ));
        }
        assert!(!snapshot_matches(
            &listing, "company-2", "ecommerce_listing", Some("listing-1"), "unit_price", "THB", 2500,
        ));
        assert!(!snapshot_matches(
            &listing[..11],
            "company-1",
            "ecommerce_listing",
            Some("listing-1"),
            "unit_price",
            "THB",
            2500,
        ));
        let amount = added_subtotal_units(1000, 12500).unwrap();
        let line = snap("ecommerce_cart_command", "wave2-line-ok", "added_subtotal", "THB", text("12500"));
        assert!(snapshot_matches(
            &line,
            "company-1",
            "ecommerce_cart_command",
            None,
            "added_subtotal",
            "THB",
            amount,
        ));
        let raw_qty_price = snap(
            "ecommerce_cart_command",
            "wave2-line-ok",
            "added_subtotal",
            "THB",
            text("12500000"),
        );
        assert!(!snapshot_matches(
            &raw_qty_price,
            "company-1",
            "ecommerce_cart_command",
            None,
            "added_subtotal",
            "THB",
            amount,
        ));
        let blank = snap("ecommerce_cart_command", "", "added_subtotal", "THB", text("12500"));
        assert!(!snapshot_matches(
            &blank,
            "company-1",
            "ecommerce_cart_command",
            None,
            "added_subtotal",
            "THB",
            amount,
        ));
    }

    #[test]
    fn supplied_company_must_match_the_authorized_company() {
        let values = vec![text("company-1"), text("company-2")];
        assert_eq!(tenant(&values, 0, "company-1").unwrap(), "company-1");
        match tenant(&values, 1, "company-1") {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "ECOMMERCE_WAVE2_VALUE_INVALID");
            }
            Err(PgTransactionError::Persistence(_)) => panic!("persistence error"),
            Ok(value) => panic!("foreign company accepted: {value}"),
        }
        assert!(tenant(&values, 0, "").is_err());
        assert!(tenant(&[Value::Null], 0, "company-1").is_err());
        assert!(tenant(&[text("")], 0, "").is_err());
        assert!(tenant(&[text("")], 0, "company-1").is_err());
    }

    #[test]
    fn cart_add_line_amount_overflow_is_invalid() {
        let overflow = (|| -> Result<i64, Error> {
            Ok(added_subtotal_units(i64::MAX, 2).ok_or_else(invalid)?)
        })();
        match overflow {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "ECOMMERCE_WAVE2_VALUE_INVALID");
            }
            Err(PgTransactionError::Persistence(_)) => panic!("persistence error"),
            Ok(amount) => panic!("overflow accepted: {amount}"),
        }
    }

    #[test]
    fn every_mutating_statement_is_company_scoped() {
        for sql in [
            CART_ADD_LINE_SQL,
            CART_ADD_LINE_BUMP_SQL,
            CART_VERSION_BUMP_SQL,
            CART_ABANDON_SQL,
            CHECKOUT_CART_SQL,
            CHECKOUT_VERSION_SQL,
            CHECKOUT_CONFIRM_SQL,
            CHECKOUT_FULFILLMENT_SQL,
            CHECKOUT_RETURN_SQL,
            CHANNEL_REVIEW_SQL,
            LISTING_REVIEW_SQL,
        ] {
            assert!(sql.contains("company_id=$"), "{sql}");
        }
        assert!(CHANNEL_CREATE_SQL.contains("VALUES($1,$2,"));
        assert!(CHECKOUT_ORDER_SQL.contains("company_id=$2"));
        assert!(RETURN_EXISTS_SQL.contains("company_id=$2"));
        assert!(FULFILLMENT_EXISTS_SQL.contains("order_id=$2"));
        assert!(CHECKOUT_VERSION_SQL.contains("c.company_id=$2"));
        assert!(CART_ADD_LINE_SQL.contains("c.company_id=$9"));
        assert!(CART_ADD_LINE_SQL.contains("ch.company_id=$9"));
        assert!(CART_ADD_LINE_SQL.contains("l.product_id=$5"));
        assert!(CART_ADD_LINE_SQL.contains("l.price_minor=$7"));
        assert!(CHANNEL_REVIEW_SQL.contains("company_id=$8"));
        assert!(LISTING_REVIEW_SQL.contains("c.company_id=$8"));
    }

    #[test]
    fn cross_owner_sources_are_bound_to_the_checkout_order() {
        assert!(CHECKOUT_ORDER_SQL.contains("FROM commerce_orders"));
        assert!(CHECKOUT_ORDER_SQL.contains("sales_order_id,sales_order_version"));
        assert!(CHECKOUT_ORDER_SQL.contains("o.id,o.version"));
        assert!(CHECKOUT_ORDER_SQL.contains("o.kind='sales' AND o.state='submitted' AND o.version=$9"));
        assert!(CHECKOUT_ORDER_SQL.contains("RETURNING sales_order_version"));
        assert!(FULFILLMENT_EXISTS_SQL.contains("FROM commerce_fulfillments"));
        assert!(RETURN_EXISTS_SQL.contains("FROM commerce_returns"));
        assert!(RETURN_EXISTS_SQL.contains("order_id=$3"));
        assert!(RETURN_EXISTS_SQL.contains("fulfillment_id=$4"));
        assert!(RETURN_FULFILLMENT_SQL.contains("order_id=$2"));
        assert!(RETURN_FULFILLMENT_SQL.contains("version=$3"));
    }

    #[test]
    fn receipt_replay_requires_the_persisted_company_and_operation() {
        assert!(RECEIPT_SQL.contains("operation"));
        assert!(RECEIPT_SQL.contains("authority_json"));
        let authority = r#"{"companyId":"company-1"}"#;
        assert!(receipt_scope_matches(Some(WAVE2_OPERATION), Some(authority), "company-1"));
        assert!(!receipt_scope_matches(Some(WAVE2_OPERATION), Some(authority), "company-2"));
        assert!(!receipt_scope_matches(
            Some("ecommerce.channel.create"),
            Some(authority),
            "company-1"
        ));
        assert!(!receipt_scope_matches(Some(WAVE2_OPERATION), None, "company-1"));
        assert!(!receipt_scope_matches(Some(WAVE2_OPERATION), Some("not-json"), "company-1"));
        assert!(!receipt_scope_matches(None, Some(authority), "company-1"));
        assert!(!receipt_scope_matches(Some(WAVE2_OPERATION), Some(authority), ""));
        assert!(!receipt_scope_matches(
            Some(WAVE2_OPERATION),
            Some(r#"{"companyId":""}"#),
            ""
        ));
        assert!(!receipt_scope_matches(
            Some(WAVE2_OPERATION),
            Some(r#"{"companyId":""}"#),
            "company-1"
        ));
        assert!(!receipt_scope_matches(Some(WAVE2_OPERATION), Some("{}"), "company-1"));
        assert!(!receipt_scope_matches(
            Some(WAVE2_OPERATION),
            Some(r#"{"companyId":1}"#),
            "company-1"
        ));
        assert!(!receipt_scope_matches(Some(WAVE2_OPERATION), Some("[]"), "company-1"));
    }
}
