//! PostgreSQL backend for the typed Ecommerce cart/checkout HTTP ingress.
//!
use crate::checkout::adapters::wave2_postgres::PgOwnerWrite;
use crate::checkout::application::wave2::{OwnerWriteRepository, persist_write};
use crate::shared::domain::actor::EcommerceActor;
use crate::cart::domain::cart::{
    AbandonCart, AddCartLine, CART_DETAIL_MAX_LINES, CartDetail, CartDetailLine, CartLineRecord,
    CartRecord, CreateCart, added_subtotal_units, cart_abandon_values, cart_add_line_values,
    cart_create_values, valid_cart_identifier,
};
use crate::shared::domain::command::valid_currency;
use crate::checkout::domain::wave2::parse_owner_write;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, RecordId, TimestampMillis,
};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::{future::Future, pin::Pin};

/// Finance quote facts for one added-subtotal Money snapshot, mirroring the
/// retained TS `quoteMoney` result. Composition binds the Finance owner.
#[derive(Clone, Debug)]
pub struct CartQuoteFacts {
    pub currency_scale: i64,
    pub usd_units: String,
    pub rate_id: Option<String>,
    pub used_latest_fallback: bool,
    pub captured_at: i64,
}

pub type CartQuoteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<CartQuoteFacts, BusinessError>> + Send + 'a>>;

/// Finance-owned quote port. `amount_units` is the exact added-subtotal
/// minor amount computed by the backend from the current listing price.
pub trait CartQuotePort: Send + Sync {
    fn quote<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        now: i64,
        company_id: &'a str,
        currency: &'a str,
        amount_units: &'a str,
    ) -> CartQuoteFuture<'a>;
}

pub const CART_DETAIL_SQL: &str = "SELECT c.id,c.company_id,c.branch_id,c.department_id,c.channel_id,c.party_id,c.warehouse_id,c.currency,c.status,c.created_by,c.version,c.created_at,c.updated_at \
     FROM ecommerce_carts c \
     WHERE c.id=$1 AND c.company_id=$2 AND ($3::text IS NULL OR c.branch_id=$3) AND ($4::text IS NULL OR c.department_id=$4)";

pub const CART_LINES_SQL: &str = "SELECT id,cart_id,listing_id,listing_version,product_id,quantity_milli,price_minor,ordinal FROM ecommerce_cart_lines WHERE cart_id=$1 ORDER BY ordinal LIMIT 10001";

const MAX_MILLI: i64 = 9_007_199_254_740_991;

fn valid_cart_detail(cart: &CartRecord, lines: &[CartLineRecord]) -> bool {
    if !valid_cart_identifier(&cart.id)
        || !valid_cart_identifier(&cart.company_id)
        || !valid_cart_identifier(&cart.branch_id)
        || cart
            .department_id
            .as_deref()
            .is_some_and(|value| !valid_cart_identifier(value))
        || !valid_cart_identifier(&cart.channel_id)
        || !valid_cart_identifier(&cart.party_id)
        || !valid_cart_identifier(&cart.warehouse_id)
        || !valid_currency(&cart.currency)
        || !matches!(cart.status.as_str(), "open" | "checked_out" | "abandoned")
        || !(1..=MAX_MILLI).contains(&cart.version)
        || !valid_cart_identifier(&cart.created_by)
        || cart.created_at < 0
        || cart.updated_at < cart.created_at
        || lines.len() > CART_DETAIL_MAX_LINES
    {
        return false;
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut listings = std::collections::BTreeSet::new();
    let mut ordinals = std::collections::BTreeSet::new();
    for line in lines {
        if line.cart_id != cart.id
            || !valid_cart_identifier(&line.id)
            || !valid_cart_identifier(&line.listing_id)
            || !valid_cart_identifier(&line.product_id)
            || !(1..=MAX_MILLI).contains(&line.listing_version)
            || !(1..=MAX_MILLI).contains(&line.quantity_milli)
            || !(0..=MAX_MILLI).contains(&line.price_minor)
            || !(0..=MAX_MILLI).contains(&line.ordinal)
            || !ids.insert(line.id.as_str())
            || !listings.insert(line.listing_id.as_str())
            || !ordinals.insert(line.ordinal)
        {
            return false;
        }
    }
    true
}

fn cart_detail_value(cart: CartRecord, mut lines: Vec<CartLineRecord>) -> Result<Value, BusinessError> {
    if !valid_cart_detail(&cart, &lines) {
        return Err(unavailable());
    }
    lines.sort_by_key(|line| line.ordinal);
    Ok(CartDetail {
        id: cart.id,
        company_id: cart.company_id,
        branch_id: cart.branch_id,
        department_id: cart.department_id,
        channel_id: cart.channel_id,
        party_id: cart.party_id,
        warehouse_id: cart.warehouse_id,
        currency: cart.currency,
        status: cart.status,
        version: cart.version,
        lines: lines
            .into_iter()
            .map(|line| CartDetailLine {
                id: line.id,
                listing_id: line.listing_id,
                listing_version: line.listing_version,
                product_id: line.product_id,
                quantity_milli: line.quantity_milli,
                price_minor: line.price_minor,
                ordinal: line.ordinal,
            })
            .collect(),
    }
    .to_wire())
}

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ECOMMERCE_WAVE2_UNAVAILABLE",
        "The native E-commerce service is unavailable.",
    )
}

const LOCK_CART: &str = "SELECT channel_id,currency,status,version FROM ecommerce_carts
    WHERE id=$1 AND company_id=$2 AND ($3::text IS NULL OR branch_id=$3)
    AND ($4::text IS NULL OR department_id=$4) FOR UPDATE";

const ACTIVE_WAREHOUSE: &str = "SELECT branch_id FROM commerce_warehouses
    WHERE id=$1 AND company_id=$2 AND status='active'
    AND ($3::text IS NULL OR branch_id=$3) FOR SHARE";

const ACTIVE_LISTING: &str = "SELECT l.product_id,l.price_minor FROM ecommerce_listings l
    JOIN ecommerce_channels ch ON ch.id=l.channel_id
    JOIN commerce_products p ON p.id=l.product_id AND p.company_id=ch.company_id
    WHERE l.id=$1 AND ch.company_id=$2 AND l.channel_id=$3 AND l.currency=$4
    AND l.version=$5 AND l.status='published' AND ch.status='active' AND p.status='active'
    FOR SHARE OF l,ch,p";

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ECOMMERCE_SOURCE_CHANGED",
        "Cart or listing changed.",
    )
}

fn require_cart_write(actor: &EcommerceActor, now: TimestampMillis) -> Result<(), BusinessError> {
    actor.require_read(now)?;
    actor.require_write(now)?;
    if !valid_cart_identifier(actor.user_id.as_str())
        || !valid_cart_identifier(actor.company_id.as_str())
        || actor
            .branch_id
            .iter()
            .chain(actor.department_id.iter())
            .any(|id| !valid_cart_identifier(id.as_str()))
        || (actor.department_id.is_some() && actor.branch_id.is_none())
    {
        return Err(unavailable());
    }
    Ok(())
}

async fn lock_cart(
    repository: &mut PgOwnerWrite<'_>,
    actor: &EcommerceActor,
    id: &str,
) -> Result<sqlx::postgres::PgRow, Error> {
    Ok(sqlx::query(LOCK_CART)
        .bind(id)
        .bind(actor.company_id.as_str())
        .bind(actor.branch_id.as_ref().map(|id| id.as_str()))
        .bind(actor.department_id.as_ref().map(|id| id.as_str()))
        .fetch_optional(repository.connection().ok_or_else(unavailable)?)
        .await?
        .ok_or_else(|| {
            BusinessError::new(FailureKind::NotFound, "CART_NOT_FOUND", "Cart not found.")
        })?)
}

fn require_open(cart: &sqlx::postgres::PgRow, version: i64) -> Result<(), Error> {
    if cart.try_get::<String, _>("status")? != "open"
        || cart.try_get::<i64, _>("version")? != version
    {
        return Err(changed().into());
    }
    Ok(())
}

struct CartWrite<'a> {
    actor: &'a EcommerceActor,
    key: &'a CommandKey,
    kind: &'static str,
    id: &'a str,
    now: TimestampMillis,
}

impl CartWrite<'_> {
    fn identity(&self, input: Value) -> String {
        json!({
            "operation":self.kind,
            "actor":self.actor.user_id.as_str(),
            "holding":self.actor.holding_id.as_str(),
            "company":self.actor.company_id.as_str(),
            "assignment":self.actor.assignment_id.as_str(),
            "branch":self.actor.branch_id.as_ref().map(|id| id.as_str()),
            "department":self.actor.department_id.as_ref().map(|id| id.as_str()),
            "record":self.id,
            "input":input,
        })
        .to_string()
    }

    fn owner_result(&self) -> Value {
        json!({"id":self.id,"kind":crate::checkout::domain::wave2::kind_spec(self.kind).map(|spec| spec.0)})
    }

    async fn pending_hash(
        &self,
        repository: &mut PgOwnerWrite<'_>,
        input: Value,
    ) -> Result<Option<String>, Error> {
        repository.lock_command(self.key.as_str()).await?;
        let hash = repository.request_hash(&self.identity(input)).await?;
        if let Some(receipt) = repository.receipt(self.key.as_str()).await? {
            if receipt.request_hash != hash || receipt.result != Some(self.owner_result()) {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "IDEMPOTENCY_CONFLICT",
                    "This command was already used.",
                )
                .into());
            }
            return Ok(None);
        }
        Ok(Some(hash))
    }

    async fn persist(
        &self,
        repository: &mut PgOwnerWrite<'_>,
        hash: &str,
        values: Vec<Value>,
    ) -> Result<(), Error> {
        let write =
            parse_owner_write(&json!({"kind":self.kind,"recordId":self.id,"values":values}))?;
        persist_write(
            repository,
            self.actor.user_id.as_str(),
            self.key,
            &write,
            hash,
            &self.owner_result(),
            self.now,
        )
        .await
    }
}

/// UTC `YYYY-MM-DD` for a millisecond timestamp (TS `toISOString().slice(0,10)`).
fn utc_date(millis: i64) -> String {
    let days = millis.div_euclid(86_400_000);
    // Civil-from-days algorithm (Howard Hinnant), epoch 1970-01-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

pub struct EcommerceCartPostgresBackend;

impl EcommerceCartPostgresBackend {
    pub async fn read_authorized(
        connection: &mut sqlx::PgConnection,
        actor: &crate::shared::domain::actor::EcommerceActor,
        cart_id: &str,
        now: erpx_platform_shared_server::public::TimestampMillis,
    ) -> Result<Value, BusinessError> {
        actor.require_read(now)?;
        if !valid_cart_identifier(cart_id) {
            return Err(BusinessError::invalid(
                "ECOMMERCE_REQUEST_INVALID",
                "Use one bounded Ecommerce request.",
            ));
        }
        let cart_id = RecordId::new(cart_id)?;
        let row = sqlx::query(CART_DETAIL_SQL)
            .bind(cart_id.as_str())
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_ref().map(|id| id.as_str()))
            .bind(actor.department_id.as_ref().map(|id| id.as_str()))
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        let row = row.ok_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "CART_NOT_FOUND",
                "Cart not found.",
            )
        })?;
        let cart = CartRecord {
            id: row.try_get("id").map_err(|_| unavailable())?,
            company_id: row.try_get("company_id").map_err(|_| unavailable())?,
            branch_id: row.try_get("branch_id").map_err(|_| unavailable())?,
            department_id: row
                .try_get("department_id")
                .map_err(|_| unavailable())?,
            channel_id: row.try_get("channel_id").map_err(|_| unavailable())?,
            party_id: row.try_get("party_id").map_err(|_| unavailable())?,
            warehouse_id: row
                .try_get("warehouse_id")
                .map_err(|_| unavailable())?,
            currency: row.try_get("currency").map_err(|_| unavailable())?,
            status: row.try_get("status").map_err(|_| unavailable())?,
            created_by: row.try_get("created_by").map_err(|_| unavailable())?,
            version: row.try_get("version").map_err(|_| unavailable())?,
            created_at: row.try_get("created_at").map_err(|_| unavailable())?,
            updated_at: row.try_get("updated_at").map_err(|_| unavailable())?,
        };
        let rows = sqlx::query(CART_LINES_SQL)
            .bind(cart_id.as_str())
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        let mut lines = Vec::with_capacity(rows.len());
        for row in &rows {
            lines.push(CartLineRecord {
                id: row.try_get("id").map_err(|_| unavailable())?,
                cart_id: row.try_get("cart_id").map_err(|_| unavailable())?,
                listing_id: row.try_get("listing_id").map_err(|_| unavailable())?,
                listing_version: row
                    .try_get("listing_version")
                    .map_err(|_| unavailable())?,
                product_id: row.try_get("product_id").map_err(|_| unavailable())?,
                quantity_milli: row
                    .try_get("quantity_milli")
                    .map_err(|_| unavailable())?,
                price_minor: row.try_get("price_minor").map_err(|_| unavailable())?,
                ordinal: row.try_get("ordinal").map_err(|_| unavailable())?,
            });
        }
        cart_detail_value(cart, lines)
    }

    pub async fn create_cart(
        repository: &mut PgOwnerWrite<'_>,
        actor: &EcommerceActor,
        command: &CreateCart,
        now: TimestampMillis,
    ) -> Result<Value, Error> {
        require_cart_write(actor, now)?;
        let cart = command.validate()?;
        let branch: String = sqlx::query_scalar(ACTIVE_WAREHOUSE)
            .bind(&cart.warehouse_id)
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_ref().map(|id| id.as_str()))
            .fetch_optional(repository.connection().ok_or_else(unavailable)?)
            .await?
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::NotFound,
                    "WAREHOUSE_NOT_FOUND",
                    "Warehouse not found.",
                )
            })?;
        if !valid_cart_identifier(&branch) {
            return Err(unavailable().into());
        }
        let write = CartWrite {
            actor,
            key: &command.key,
            kind: "cart.create",
            id: &cart.id,
            now,
        };
        let input = json!([
            cart.channel_id,
            cart.party_id,
            cart.warehouse_id,
            cart.currency,
            branch
        ]);
        if let Some(hash) = write.pending_hash(repository, input).await? {
            let values = cart_create_values(
                &cart,
                actor.company_id.as_str(),
                Some(&branch),
                actor.department_id.as_ref().map(|id| id.as_str()),
                actor.user_id.as_str(),
                now.get(),
            );
            write.persist(repository, &hash, values).await?;
        }
        Ok(json!({"id":cart.id,"status":"open","version":1}))
    }

    pub async fn add_cart_line(
        repository: &mut PgOwnerWrite<'_>,
        actor: &EcommerceActor,
        command: &AddCartLine,
        quote: &dyn CartQuotePort,
        now: TimestampMillis,
    ) -> Result<Value, Error> {
        require_cart_write(actor, now)?;
        let line = command.validate()?;
        let cart = lock_cart(repository, actor, &line.cart_id).await?;
        let write = CartWrite {
            actor,
            key: &command.key,
            kind: "cart.add-line",
            id: &line.cart_id,
            now,
        };
        let input = json!([
            line.expected_version,
            line.listing_id,
            line.listing_version,
            line.quantity_milli
        ]);
        if let Some(hash) = write.pending_hash(repository, input).await? {
            require_open(&cart, line.expected_version)?;
            let company = actor.company_id.as_str();
            let currency: String = cart.try_get("currency")?;
            let connection = repository.connection().ok_or_else(unavailable)?;
            let listing = sqlx::query(ACTIVE_LISTING)
                .bind(&line.listing_id)
                .bind(company)
                .bind(cart.try_get::<String, _>("channel_id")?)
                .bind(&currency)
                .bind(line.listing_version)
                .fetch_optional(&mut *connection)
                .await?
                .ok_or_else(changed)?;
            let product_id: String = listing.try_get("product_id")?;
            let price_minor: i64 = listing.try_get("price_minor")?;
            let amount = added_subtotal_units(line.quantity_milli, price_minor)
                .ok_or_else(changed)?
                .to_string();
            let facts = quote
                .quote(connection, now.get(), company, &currency, &amount)
                .await?;
            let snapshot = json!([
                company,
                "ecommerce_cart_command",
                command.key.as_str(),
                "added_subtotal",
                utc_date(now.get()),
                currency,
                facts.currency_scale,
                amount,
                facts.usd_units,
                facts.rate_id,
                facts.used_latest_fallback,
                facts.captured_at,
            ])
            .to_string();
            let values =
                cart_add_line_values(&line, &product_id, price_minor, now.get(), &snapshot);
            write.persist(repository, &hash, values).await?;
        }
        Ok(json!({"id":line.cart_id,"status":"open","version":line.expected_version+1}))
    }

    pub async fn abandon_cart(
        repository: &mut PgOwnerWrite<'_>,
        actor: &EcommerceActor,
        command: &AbandonCart,
        now: TimestampMillis,
    ) -> Result<Value, Error> {
        require_cart_write(actor, now)?;
        let input = command.validate()?;
        let cart = lock_cart(repository, actor, &input.cart_id).await?;
        let write = CartWrite {
            actor,
            key: &command.key,
            kind: "cart.abandon",
            id: &input.cart_id,
            now,
        };
        if let Some(hash) = write
            .pending_hash(repository, json!([input.expected_version, input.reason]))
            .await?
        {
            require_open(&cart, input.expected_version)?;
            write
                .persist(repository, &hash, cart_abandon_values(&input, now.get()))
                .await?;
        }
        Ok(json!({"id":input.cart_id,"status":"abandoned","version":input.expected_version+1}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkout_writes_fail_closed_without_composition_derivation() {
        let error = unavailable();
        assert_eq!(error.code, "ECOMMERCE_WAVE2_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn utc_date_matches_iso_slice() {
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(86_400_000), "1970-01-02");
        assert_eq!(utc_date(1_735_689_600_000), "2025-01-01");
        assert_eq!(utc_date(1_735_775_999_999), "2025-01-01");
        assert_eq!(utc_date(1_735_776_000_000), "2025-01-02");
    }

    #[test]
    fn cart_detail_sql_is_the_scoped_read_only_statement() {
        let normalized = CART_DETAIL_SQL.replace("\\\n     ", " ");
        assert_eq!(
            normalized,
            "SELECT c.id,c.company_id,c.branch_id,c.department_id,c.channel_id,c.party_id,c.warehouse_id,c.currency,c.status,c.created_by,c.version,c.created_at,c.updated_at FROM ecommerce_carts c WHERE c.id=$1 AND c.company_id=$2 AND ($3::text IS NULL OR c.branch_id=$3) AND ($4::text IS NULL OR c.department_id=$4)"
        );
        let upper = normalized.to_uppercase();
        assert!(!normalized.contains(';'));
        assert!(
            !upper.contains("INSERT")
                && !upper.contains("UPDATE ")
                && !upper.contains("DELETE")
                && !upper.contains("FOR UPDATE")
                && !upper.contains("FOR SHARE")
                && !upper.contains("LOCK TABLE")
        );
        assert_eq!(
            CART_LINES_SQL,
            "SELECT id,cart_id,listing_id,listing_version,product_id,quantity_milli,price_minor,ordinal FROM ecommerce_cart_lines WHERE cart_id=$1 ORDER BY ordinal LIMIT 10001"
        );
    }

    fn sample_record() -> CartRecord {
        CartRecord {
            id: "cart-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            department_id: Some("dept-1".to_owned()),
            channel_id: "channel-1".to_owned(),
            party_id: "party-1".to_owned(),
            warehouse_id: "warehouse-1".to_owned(),
            currency: "THB".to_owned(),
            status: "open".to_owned(),
            created_by: "user-9".to_owned(),
            version: 3,
            created_at: 1,
            updated_at: 2,
        }
    }

    fn sample_line(ordinal: i64) -> CartLineRecord {
        CartLineRecord {
            id: format!("line-{ordinal}"),
            cart_id: "cart-1".to_owned(),
            listing_id: format!("listing-{ordinal}"),
            listing_version: 2,
            product_id: "product-1".to_owned(),
            quantity_milli: 2500,
            price_minor: 1000,
            ordinal,
        }
    }

    #[test]
    fn cart_detail_validation_refuses_drift() {
        let cart = sample_record();
        let lines = vec![sample_line(0)];
        assert!(valid_cart_detail(&cart, &lines));
        let mut bad = cart.clone();
        bad.status = "unknown".to_owned();
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.version = 0;
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.version = MAX_MILLI + 1;
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.branch_id = String::new();
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.channel_id = "bad id".to_owned();
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.id = "bad id".to_owned();
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.company_id = "bad id".to_owned();
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.party_id = "bad id".to_owned();
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.warehouse_id = "bad id".to_owned();
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.department_id = Some(String::new());
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.currency = "thb".to_owned();
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.currency = "TH".to_owned();
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.created_by = String::new();
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.created_at = -1;
        assert!(!valid_cart_detail(&bad, &lines));
        bad = cart.clone();
        bad.updated_at = 0;
        assert!(!valid_cart_detail(&bad, &lines));
        let mut bad_line = sample_line(0);
        bad_line.cart_id = "cart-2".to_owned();
        assert!(!valid_cart_detail(&cart, &[bad_line]));
        let mut bad_line = sample_line(0);
        bad_line.quantity_milli = 0;
        assert!(!valid_cart_detail(&cart, &[bad_line]));
        let mut bad_line = sample_line(0);
        bad_line.price_minor = -1;
        assert!(!valid_cart_detail(&cart, &[bad_line]));
        let mut bad_line = sample_line(0);
        bad_line.listing_version = 0;
        assert!(!valid_cart_detail(&cart, &[bad_line]));
        let mut bad_line = sample_line(0);
        bad_line.id = "bad id".to_owned();
        assert!(!valid_cart_detail(&cart, &[bad_line]));
        let mut bad_line = sample_line(0);
        bad_line.listing_id = "bad id".to_owned();
        assert!(!valid_cart_detail(&cart, &[bad_line]));
        let mut bad_line = sample_line(0);
        bad_line.product_id = "bad id".to_owned();
        assert!(!valid_cart_detail(&cart, &[bad_line]));
        let dup = vec![sample_line(0), sample_line(0)];
        assert!(!valid_cart_detail(&cart, &dup));
        let mut same_listing = sample_line(1);
        same_listing.listing_id = "listing-0".to_owned();
        assert!(!valid_cart_detail(&cart, &[sample_line(0), same_listing]));
        let mut same_id = sample_line(1);
        same_id.id = "line-0".to_owned();
        assert!(!valid_cart_detail(&cart, &[sample_line(0), same_id]));
    }

    #[test]
    fn cart_detail_wire_has_eleven_camel_case_keys_and_sorted_lines() {
        let wire = cart_detail_value(sample_record(), vec![sample_line(1), sample_line(0)])
            .unwrap();
        let object = wire.as_object().unwrap();
        assert_eq!(object.len(), 11);
        let mut keys = object.keys().map(String::as_str).collect::<Vec<&str>>();
        keys.sort();
        assert_eq!(
            keys,
            vec![
                "branchId",
                "channelId",
                "companyId",
                "currency",
                "departmentId",
                "id",
                "lines",
                "partyId",
                "status",
                "version",
                "warehouseId"
            ]
        );
        assert_eq!(wire["companyId"].as_str(), Some("company-1"));
        let lines = wire["lines"].as_array().unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["ordinal"].as_i64(), Some(0));
        assert_eq!(lines[1]["ordinal"].as_i64(), Some(1));
        assert_eq!(lines[0].as_object().unwrap().len(), 7);
        let text = wire.to_string();
        for protected in ["createdBy", "createdAt", "updatedAt", "user-9", "cartId"] {
            assert!(!text.contains(protected), "must not leak {protected}");
        }
        let bad = { let mut c = sample_record(); c.currency = "thb".to_owned(); c };
        assert_eq!(
            cart_detail_value(bad, vec![sample_line(0)]).unwrap_err().code,
            "ECOMMERCE_WAVE2_UNAVAILABLE"
        );
    }

    #[test]
    fn cart_detail_validation_preserves_unicode_and_refuses_traversal_scope_ids() {
        let cart = sample_record();
        let lines = vec![sample_line(0)];
        let mut unicode = cart.clone();
        unicode.id = "かご-ü-1".to_owned();
        unicode.branch_id = "支店-東京-1".to_owned();
        unicode.department_id = Some("café-dépt-1".to_owned());
        unicode.company_id = "公司-ü-1".to_owned();
        unicode.created_by = "用户-9".to_owned();
        let mut unicode_line = sample_line(0);
        unicode_line.cart_id = unicode.id.clone();
        unicode_line.product_id = "商品-ü-1".to_owned();
        unicode_line.listing_id = "目録-0".to_owned();
        assert!(valid_cart_detail(&unicode, &[unicode_line]));
        for value in [
            "bad id",
            "bad\tid",
            " branch-1",
            "branch-1 ",
            "..",
            "../branch-1",
            "a/b",
            "a\\b",
        ] {
            let mut bad = cart.clone();
            bad.branch_id = value.to_owned();
            assert!(!valid_cart_detail(&bad, &lines), "branch {value:?}");
            bad = cart.clone();
            bad.department_id = Some(value.to_owned());
            assert!(!valid_cart_detail(&bad, &lines), "department {value:?}");
            bad = cart.clone();
            bad.created_by = value.to_owned();
            assert!(!valid_cart_detail(&bad, &lines), "created_by {value:?}");
            bad = cart.clone();
            bad.company_id = value.to_owned();
            assert!(!valid_cart_detail(&bad, &lines), "company {value:?}");
        }
        let mut bad_line = sample_line(0);
        bad_line.product_id = "../product-1".to_owned();
        assert!(!valid_cart_detail(&cart, &[bad_line]));
    }

    fn cart_actor() -> EcommerceActor {
        use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};
        EcommerceActor {
            user_id: UserId::new("user-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: Some(RecordId::new("branch-1").unwrap()),
            department_id: Some(RecordId::new("department-1").unwrap()),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            role: None,
            authority_revision: None,
            assignment_version: None,
            permissions: vec!["commerce.read".into(), "commerce.sales".into()],
            modules: vec!["ecommerce".into()],
            expires_at: 100,
        }
    }

    #[test]
    fn cart_write_requires_live_read_sales_module_and_consistent_scope() {
        let now = TimestampMillis::new(99);
        let actor = cart_actor();
        assert!(require_cart_write(&actor, now).is_ok());
        assert_eq!(
            require_cart_write(&actor, TimestampMillis::new(100))
                .unwrap_err()
                .code,
            "WORK_CONTEXT_CHANGED"
        );
        for permission in ["commerce.read", "commerce.sales"] {
            let mut revoked = actor.clone();
            revoked.permissions.retain(|item| item != permission);
            assert_eq!(
                require_cart_write(&revoked, now).unwrap_err().code,
                "ECOMMERCE_PERMISSION_REQUIRED"
            );
        }
        let mut disabled = actor.clone();
        disabled.modules.clear();
        assert_eq!(
            require_cart_write(&disabled, now).unwrap_err().code,
            "ECOMMERCE_MODULE_FORBIDDEN"
        );
        let mut unscoped = actor.clone();
        unscoped.branch_id = None;
        assert!(require_cart_write(&unscoped, now).is_err());
        unscoped.department_id = None;
        assert!(require_cart_write(&unscoped, now).is_ok());
        let mut unicode = actor;
        unicode.branch_id = Some(RecordId::new("支店-東京-1").unwrap());
        unicode.department_id = Some(RecordId::new("café-dépt-1").unwrap());
        assert!(require_cart_write(&unicode, now).is_ok());
    }

    #[test]
    fn cart_replay_binds_input_actor_and_scope_without_server_time() {
        use erpx_platform_shared_server::public::{CompanyId, UserId};
        let actor = cart_actor();
        let key = CommandKey::new("cart-add-1").unwrap();
        let identity = |actor: &EcommerceActor, time, quantity| {
            CartWrite {
                actor,
                key: &key,
                kind: "cart.add-line",
                id: "cart-1",
                now: TimestampMillis::new(time),
            }
            .identity(json!([1, "listing-1", 1, quantity]))
        };
        let first = identity(&actor, 1, 1000);
        assert_eq!(first, identity(&actor, 2, 1000));
        assert_ne!(first, identity(&actor, 1, 2000));
        let mut other = actor.clone();
        other.user_id = UserId::new("other-user").unwrap();
        assert_ne!(first, identity(&other, 1, 1000));
        let mut other = actor.clone();
        other.company_id = CompanyId::new("other-company").unwrap();
        assert_ne!(first, identity(&other, 1, 1000));
        let mut other = actor.clone();
        other.department_id = None;
        assert_ne!(first, identity(&other, 1, 1000));
    }

    #[test]
    fn cart_mutations_lock_and_bind_the_authorized_sources() {
        for clause in [
            "company_id=$2",
            "branch_id=$3",
            "department_id=$4",
            "FOR UPDATE",
        ] {
            assert!(LOCK_CART.contains(clause));
        }
        for clause in [
            "company_id=$2",
            "branch_id=$3",
            "status='active'",
            "FOR SHARE",
        ] {
            assert!(ACTIVE_WAREHOUSE.contains(clause));
        }
        for clause in [
            "ch.company_id=$2",
            "l.channel_id=$3",
            "l.currency=$4",
            "l.version=$5",
            "p.company_id=ch.company_id",
        ] {
            assert!(ACTIVE_LISTING.contains(clause));
        }
    }
}
