//! PostgreSQL backend for the typed Ecommerce cart/checkout HTTP ingress.
//!
//! Each typed command is bound to its closed wave2 owner write (the exact
//! positional payloads built in `domain::cart`) and executed through
//! `execute_owner_write` + `PgOwnerWrite`, so the owner SQL, command ledger,
//! audit and outbox writes stay in the single existing implementation. The
//! only new SQL here reads the current listing/cart facts the retained TS
//! repository read before binding its write. Caller identity and Company
//! scope come from the composition-owned private-gateway context headers
//! (`x-erpx-context-*`), exactly as the wave2 composition backend reads
//! them; this backend never mints a session or authority.
use super::ecommerce_cart_http::{
    EcommerceCartAbandonHttpRequest, EcommerceCartCreateHttpRequest, EcommerceCartDetailHttpRequest,
    EcommerceCartHttpBackend, EcommerceCartLineHttpRequest, EcommerceCheckoutActionHttpRequest,
    EcommerceCheckoutCreateHttpRequest,
};
use super::ecommerce_http::{EcommerceHttpFuture, EcommerceHttpResponse};
use super::wave2_postgres::PgOwnerWrite;
use crate::application::wave2::{MoneySnapshotWriter, execute_owner_write};
use crate::domain::cart::{
    AbandonCart, CART_DETAIL_MAX_LINES, CartDetail, CartDetailLine, CartLineRecord, CartRecord,
    CreateCart, ValidatedCartLine, ValidatedCheckoutAction, added_subtotal_units,
    cart_abandon_values, cart_add_line_values, cart_create_values, checkout_create_values,
    valid_cart_identifier,
};
use crate::domain::command::valid_currency;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, serde_json};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, FailureKind, RecordId,
};
use serde_json::{Value, json};
use sqlx::Row;
use std::{future::Future, pin::Pin, sync::Arc};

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

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const CONTEXT_MODULES: HeaderName = HeaderName::from_static("x-erpx-context-modules");
const CONTEXT_EXPIRES_AT: HeaderName = HeaderName::from_static("x-erpx-context-expires-at");

#[derive(Clone, Debug)]
struct Caller {
    user_id: String,
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
}

fn context_header(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    std::str::from_utf8(first.as_bytes())
        .ok()
        .filter(|value| {
            !value.is_empty() && value.chars().count() <= 200 && valid_cart_identifier(value)
        })
        .map(str::to_owned)
}

fn scope_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unavailable());
    }
    match first {
        None => Ok(None),
        Some(value) => match std::str::from_utf8(value.as_bytes())
            .ok()
            .filter(|text| {
                !text.is_empty() && text.chars().count() <= 200 && valid_cart_identifier(text)
            })
        {
            Some(text) => Ok(Some(text.to_owned())),
            None => Err(unavailable()),
        },
    }
}

fn caller(headers: &HeaderMap) -> Result<Caller, BusinessError> {
    let user_id = context_header(headers, CONTEXT_USER).ok_or_else(|| {
        BusinessError::new(
            FailureKind::Unauthenticated,
            "SIGN_IN_REQUIRED",
            "Sign in to change this E-commerce workspace.",
        )
    })?;
    let company_id = context_header(headers, CONTEXT_COMPANY).ok_or_else(unavailable)?;
    Ok(Caller {
        user_id,
        company_id,
        branch_id: scope_header(headers, CONTEXT_BRANCH)?,
        department_id: scope_header(headers, CONTEXT_DEPARTMENT)?,
    })
}

fn stamp_list(headers: &HeaderMap, name: HeaderName) -> Result<Option<Vec<String>>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unavailable());
    }
    match first {
        None => Ok(None),
        Some(value) => match value
            .to_str()
            .ok()
            .filter(|text| !text.is_empty() && text.chars().count() <= 8192)
        {
            Some(text) => Ok(Some(text.split(',').map(str::to_owned).collect())),
            None => Err(unavailable()),
        },
    }
}

fn require_read_stamp(headers: &HeaderMap, now: i64) -> Result<(), BusinessError> {
    let permissions = stamp_list(headers, CONTEXT_PERMISSIONS)?.ok_or_else(|| {
        BusinessError::new(
            FailureKind::Forbidden,
            "ECOMMERCE_PERMISSION_REQUIRED",
            "Your selected role does not grant E-commerce read access.",
        )
    })?;
    if !permissions.iter().any(|value| value == "commerce.read") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ECOMMERCE_PERMISSION_REQUIRED",
            "Your selected role does not grant E-commerce read access.",
        ));
    }
    let modules = stamp_list(headers, CONTEXT_MODULES)?.ok_or_else(|| {
        BusinessError::new(
            FailureKind::Forbidden,
            "ECOMMERCE_MODULE_FORBIDDEN",
            "Your current role cannot access E-commerce.",
        )
    })?;
    if !modules.iter().any(|value| value == "ecommerce") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ECOMMERCE_MODULE_FORBIDDEN",
            "Your current role cannot access E-commerce.",
        ));
    }
    let mut values = headers.get_all(CONTEXT_EXPIRES_AT).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(unavailable());
    }
    let value = first.ok_or_else(unavailable)?;
    let expires_at = value
        .to_str()
        .ok()
        .and_then(|text| text.parse::<i64>().ok())
        .ok_or_else(unavailable)?;
    if now >= expires_at {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your selected work context changed. Review the current workspace and role.",
        ));
    }
    Ok(())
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

pub struct EcommerceCartPostgresBackend<C> {
    holding: DatabasePool,
    clock: Arc<C>,
    money: Option<Arc<dyn MoneySnapshotWriter>>,
    quote: Option<Arc<dyn CartQuotePort>>,
}

impl<C: Clock + Send + Sync + 'static> EcommerceCartPostgresBackend<C> {
    pub fn new(holding: DatabasePool, clock: Arc<C>) -> Self {
        Self {
            holding,
            clock,
            money: None,
            quote: None,
        }
    }

    /// Composition binds the Finance owners for cart-line quote evidence.
    pub fn with_money(mut self, money: Arc<dyn MoneySnapshotWriter>) -> Self {
        self.money = Some(money);
        self
    }

    pub fn with_quote(mut self, quote: Arc<dyn CartQuotePort>) -> Self {
        self.quote = Some(quote);
        self
    }

    fn receipt(caller: &Caller, data: Value) -> EcommerceHttpResponse {
        EcommerceHttpResponse {
            data,
            context: json!({
                "userId": caller.user_id,
                "companyId": caller.company_id,
            }),
        }
    }

    async fn run_write(
        &self,
        caller: Caller,
        key: CommandKey,
        raw: Value,
    ) -> Result<Value, BusinessError> {
        let holding = self.holding.clone();
        let clock = self.clock.clone();
        let money = self.money.clone();
        PgUnitOfWork::new(holding)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let caller = caller.clone();
                let key = key.clone();
                let raw = raw.clone();
                let money = money.clone();
                let clock = clock.clone();
                Box::pin(async move {
                    let mut repository = PgOwnerWrite::new(&mut *connection, &caller.company_id);
                    if let Some(money) = money {
                        repository = repository.with_money(money);
                    }
                    execute_owner_write(
                        &caller.user_id,
                        &raw,
                        Some(&key),
                        &mut repository,
                        clock.now(),
                    )
                    .await
                })
            })
            .await
            .map_err(business)
    }
}

impl<C: Clock + Send + Sync + 'static> EcommerceCartHttpBackend
    for EcommerceCartPostgresBackend<C>
{
    fn cart_detail<'a>(
        &'a self,
        request: EcommerceCartDetailHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            require_read_stamp(request.headers, self.clock.now().get())?;
            if !valid_cart_identifier(request.cart_id) {
                return Err(BusinessError::invalid(
                    "ECOMMERCE_REQUEST_INVALID",
                    "Use one bounded Ecommerce request.",
                ));
            }
            let cart_id = RecordId::new(request.cart_id)?;
            let pool = self.holding.clone();
            let row = sqlx::query(CART_DETAIL_SQL)
                .bind(cart_id.as_str())
                .bind(caller.company_id.as_str())
                .bind(caller.branch_id.as_deref())
                .bind(caller.department_id.as_deref())
                .fetch_optional(pool.raw())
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
                .fetch_all(pool.raw())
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
            Ok(Self::receipt(&caller, cart_detail_value(cart, lines)?))
        })
    }

    fn create_cart<'a>(
        &'a self,
        request: EcommerceCartCreateHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let key = CommandKey::new(request.key)?;
            if !valid_cart_identifier(request.channel_id)
                || !valid_cart_identifier(request.party_id)
                || !valid_cart_identifier(request.warehouse_id)
            {
                return Err(BusinessError::invalid(
                    "ECOMMERCE_REQUEST_INVALID",
                    "Use one bounded Ecommerce request.",
                ));
            }
            let cart = CreateCart {
                key: key.clone(),
                channel_id: RecordId::new(request.channel_id)?,
                party_id: RecordId::new(request.party_id)?,
                warehouse_id: RecordId::new(request.warehouse_id)?,
                currency: request.currency.to_owned(),
            }
            .validate()?;
            if !valid_cart_identifier(&cart.id) {
                return Err(BusinessError::invalid(
                    "ECOMMERCE_REQUEST_INVALID",
                    "Use one bounded Ecommerce request.",
                ));
            }
            let now = self.clock.now().get();
            let values = cart_create_values(
                &cart,
                &caller.company_id,
                caller.branch_id.as_deref(),
                caller.department_id.as_deref(),
                &caller.user_id,
                now,
            );
            let raw = json!({"kind":"cart.create","recordId":cart.id,"values":values});
            self.run_write(caller.clone(), key, raw).await?;
            Ok(Self::receipt(
                &caller,
                json!({"id":cart.id,"status":"open","version":1}),
            ))
        })
    }

    fn add_cart_line<'a>(
        &'a self,
        request: EcommerceCartLineHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let key = CommandKey::new(request.key)?;
            let quote = self.quote.clone().ok_or_else(unavailable)?;
            let holding = self.holding.clone();
            let clock = self.clock.clone();
            let money = self.money.clone();
            let company = caller.company_id.clone();
            let user = caller.user_id.clone();
            let cart_id = request.cart_id.to_owned();
            let listing_id = request.listing_id.to_owned();
            let listing_version = request.listing_version;
            let expected_version = request.expected_version;
            let quantity_milli = request.quantity_milli;
            let line_id = format!("ecommerce-cart-line-{}", key.as_str());
            let command_key = key.clone();
            let data = PgUnitOfWork::new(holding)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let quote = quote.clone();
                    let money = money.clone();
                    let clock = clock.clone();
                    let company = company.clone();
                    let user = user.clone();
                    let cart_id = cart_id.clone();
                    let listing_id = listing_id.clone();
                    let key = command_key.clone();
                    let line_id = line_id.clone();
                    Box::pin(async move {
                        let now = clock.now().get();
                        let listing = sqlx::query(
                            "SELECT l.product_id,l.price_minor \
                                 FROM ecommerce_listings l \
                                 JOIN ecommerce_channels ch ON ch.id=l.channel_id \
                                 WHERE l.id=$1 AND ch.company_id=$2",
                        )
                        .bind(&listing_id)
                        .bind(&company)
                        .fetch_optional(&mut *connection)
                        .await?;
                        let cart = sqlx::query(
                            "SELECT currency FROM ecommerce_carts \
                                 WHERE id=$1 AND company_id=$2",
                        )
                        .bind(&cart_id)
                        .bind(&company)
                        .fetch_optional(&mut *connection)
                        .await?;
                        let (Some(listing), Some(cart)) = (listing, cart) else {
                            return Err(BusinessError::new(
                                FailureKind::NotFound,
                                "ECOMMERCE_SOURCE_NOT_FOUND",
                                "Cart or listing not found.",
                            )
                            .into());
                        };
                        let product_id: String = listing.try_get("product_id")?;
                        let price_minor: i64 = listing.try_get("price_minor")?;
                        let currency: String = cart.try_get("currency")?;
                        let amount =
                            added_subtotal_units(quantity_milli, price_minor).ok_or_else(|| {
                                BusinessError::invalid(
                                    "ECOMMERCE_WAVE2_VALUE_INVALID",
                                    "Review the E-commerce write values.",
                                )
                            })?;
                        let facts = quote
                            .quote(&company, &currency, &amount.to_string())
                            .await?;
                        let snapshot = serde_json::to_string(&json!([
                            company,
                            "ecommerce_cart_command",
                            key.as_str(),
                            "added_subtotal",
                            utc_date(now),
                            currency,
                            facts.currency_scale,
                            amount.to_string(),
                            facts.usd_units,
                            facts.rate_id,
                            facts.used_latest_fallback,
                            facts.captured_at,
                        ]))
                        .map_err(|_| {
                            BusinessError::invalid(
                                "ECOMMERCE_WAVE2_VALUE_INVALID",
                                "Review the E-commerce write values.",
                            )
                        })?;
                        let validated = ValidatedCartLine {
                            cart_id: cart_id.clone(),
                            listing_id: listing_id.clone(),
                            listing_version,
                            expected_version,
                            quantity_milli,
                            line_id: line_id.clone(),
                        };
                        let values = cart_add_line_values(
                            &validated,
                            &product_id,
                            price_minor,
                            now,
                            &snapshot,
                        );
                        let raw = json!({
                            "kind":"cart.add-line",
                            "recordId":cart_id,
                            "values":values,
                        });
                        let mut repository = PgOwnerWrite::new(&mut *connection, &company);
                        if let Some(money) = money {
                            repository = repository.with_money(money);
                        }
                        execute_owner_write(&user, &raw, Some(&key), &mut repository, clock.now())
                            .await
                    })
                })
                .await
                .map_err(business)?;
            let _ = data;
            Ok(Self::receipt(
                &caller,
                json!({
                    "id":request.cart_id,
                    "status":"open",
                    "version":request.expected_version + 1,
                }),
            ))
        })
    }

    fn abandon_cart<'a>(
        &'a self,
        request: EcommerceCartAbandonHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let key = CommandKey::new(request.key)?;
            let cart = AbandonCart {
                key: key.clone(),
                cart_id: RecordId::new(request.cart_id)?,
                expected_version: request.expected_version,
                reason: request.reason.to_owned(),
            }
            .validate()?;
            let now = self.clock.now().get();
            let raw = json!({
                "kind":"cart.abandon",
                "recordId":cart.cart_id,
                "values":cart_abandon_values(&cart, now),
            });
            self.run_write(caller.clone(), key, raw).await?;
            Ok(Self::receipt(
                &caller,
                json!({
                    "id":cart.cart_id,
                    "status":"abandoned",
                    "version":cart.expected_version + 1,
                }),
            ))
        })
    }

    fn create_checkout<'a>(
        &'a self,
        request: EcommerceCheckoutCreateHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let key = CommandKey::new(request.key)?;
            let checkout = crate::domain::cart::ValidatedCheckout {
                id: format!("ecommerce-checkout-{}", request.cart_id),
                cart_id: request.cart_id.to_owned(),
                expected_version: request.expected_version,
                sales_order_id: request.sales_order_id.to_owned(),
            };
            if checkout.expected_version < 1 || RecordId::new(request.cart_id).is_err() {
                return Err(BusinessError::invalid(
                    "ECOMMERCE_REQUEST_INVALID",
                    "Use one bounded Ecommerce request.",
                ));
            }
            let now = self.clock.now().get();
            let raw = json!({
                "kind":"checkout.create",
                "recordId":checkout.id,
                "values":checkout_create_values(&checkout, &caller.user_id, now),
            });
            self.run_write(caller.clone(), key, raw).await?;
            Ok(Self::receipt(
                &caller,
                json!({"id":checkout.id,"status":"submitted","version":1}),
            ))
        })
    }

    fn checkout_action<'a>(
        &'a self,
        request: EcommerceCheckoutActionHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let key = CommandKey::new(request.key)?;
            let now = self.clock.now().get();
            let (kind, status) = match request.action {
                ValidatedCheckoutAction::ApproveOrder { .. } => ("checkout.confirm", "confirmed"),
                ValidatedCheckoutAction::SyncFulfillment { status, .. } => {
                    ("checkout.fulfillment", status.as_str())
                }
                ValidatedCheckoutAction::RequestReturn { .. } => {
                    ("checkout.return", "return_requested")
                }
            };
            let raw = json!({
                "kind":kind,
                "recordId":request.action.checkout_id(),
                "values":request.action.values(key.as_str(), now),
            });
            self.run_write(caller.clone(), key, raw).await?;
            Ok(Self::receipt(
                &caller,
                json!({
                    "id":request.action.checkout_id(),
                    "status":status,
                    "version":request.action.expected_version() + 1,
                }),
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_date_matches_iso_slice() {
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(86_400_000), "1970-01-02");
        assert_eq!(utc_date(1_735_689_600_000), "2025-01-01");
        assert_eq!(utc_date(1_735_775_999_999), "2025-01-01");
        assert_eq!(utc_date(1_735_776_000_000), "2025-01-02");
    }

    #[test]
    fn caller_requires_the_private_gateway_context() {
        let mut headers = HeaderMap::new();
        assert!(caller(&headers).is_err());
        headers.insert(
            CONTEXT_USER,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static("user-1"),
        );
        assert!(caller(&headers).is_err());
        headers.insert(
            CONTEXT_COMPANY,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "company-1",
            ),
        );
        let resolved = caller(&headers).unwrap();
        assert_eq!(resolved.user_id, "user-1");
        assert_eq!(resolved.company_id, "company-1");
        assert_eq!(resolved.branch_id, None);
    }

    #[test]
    fn caller_fails_closed_on_present_invalid_scope_headers() {
        let mut headers = HeaderMap::new();
        headers.insert(
            CONTEXT_USER,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static("user-1"),
        );
        headers.insert(
            CONTEXT_COMPANY,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "company-1",
            ),
        );
        headers.insert(
            CONTEXT_BRANCH,
            erpx_platform_runtime_server::public::http_support::HeaderValue::from_static(
                "branch-1",
            ),
        );
        let resolved = caller(&headers).unwrap();
        assert_eq!(resolved.branch_id.as_deref(), Some("branch-1"));
        for (name, value) in [
            (CONTEXT_BRANCH, "x".repeat(201)),
            (CONTEXT_DEPARTMENT, String::new()),
        ] {
            let mut bad = headers.clone();
            bad.insert(
                name,
                erpx_platform_runtime_server::public::http_support::HeaderValue::from_str(&value)
                    .unwrap(),
            );
            assert_eq!(
                caller(&bad).unwrap_err().code,
                "ECOMMERCE_WAVE2_UNAVAILABLE",
                "{value:?}"
            );
        }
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
    fn require_read_stamp_enforces_present_gateway_stamps() {
        use erpx_platform_runtime_server::public::http_support::HeaderValue;
        let mut headers = HeaderMap::new();
        assert_eq!(
            require_read_stamp(&headers, 100).unwrap_err().code,
            "ECOMMERCE_PERMISSION_REQUIRED"
        );
        headers.insert(
            CONTEXT_PERMISSIONS,
            HeaderValue::from_static("finance.read"),
        );
        assert_eq!(
            require_read_stamp(&headers, 100).unwrap_err().code,
            "ECOMMERCE_PERMISSION_REQUIRED"
        );
        headers.insert(
            CONTEXT_PERMISSIONS,
            HeaderValue::from_static("finance.read,commerce.read"),
        );
        assert_eq!(
            require_read_stamp(&headers, 100).unwrap_err().code,
            "ECOMMERCE_MODULE_FORBIDDEN"
        );
        headers.insert(CONTEXT_MODULES, HeaderValue::from_static("inventory"));
        assert_eq!(
            require_read_stamp(&headers, 100).unwrap_err().code,
            "ECOMMERCE_MODULE_FORBIDDEN"
        );
        headers.insert(CONTEXT_MODULES, HeaderValue::from_static("ecommerce"));
        assert_eq!(
            require_read_stamp(&headers, 100).unwrap_err().code,
            "ECOMMERCE_WAVE2_UNAVAILABLE"
        );
        headers.insert(CONTEXT_EXPIRES_AT, HeaderValue::from_static("100"));
        assert_eq!(
            require_read_stamp(&headers, 100).unwrap_err().code,
            "WORK_CONTEXT_CHANGED"
        );
        headers.insert(CONTEXT_EXPIRES_AT, HeaderValue::from_static("101"));
        assert!(require_read_stamp(&headers, 100).is_ok());
        headers.insert(CONTEXT_EXPIRES_AT, HeaderValue::from_static("soon"));
        assert_eq!(
            require_read_stamp(&headers, 100).unwrap_err().code,
            "ECOMMERCE_WAVE2_UNAVAILABLE"
        );
        headers.insert(CONTEXT_EXPIRES_AT, HeaderValue::from_static("101"));
        headers.append(
            CONTEXT_PERMISSIONS,
            HeaderValue::from_static("commerce.read"),
        );
        assert_eq!(
            require_read_stamp(&headers, 100).unwrap_err().code,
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

    #[test]
    fn caller_refuses_traversal_and_whitespace_scope_identifiers() {
        use erpx_platform_runtime_server::public::http_support::HeaderValue;
        let scoped = |branch: &str, department: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(CONTEXT_USER, HeaderValue::from_static("user-1"));
            headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("company-1"));
            headers.insert(CONTEXT_BRANCH, HeaderValue::from_str(branch).unwrap());
            headers.insert(
                CONTEXT_DEPARTMENT,
                HeaderValue::from_str(department).unwrap(),
            );
            caller(&headers)
        };
        let resolved = scoped("支店-東京-1", "café-dépt-1").unwrap();
        assert_eq!(resolved.branch_id.as_deref(), Some("支店-東京-1"));
        assert_eq!(resolved.department_id.as_deref(), Some("café-dépt-1"));
        for value in ["bad id", "..", "../branch-1", "a/b", "a\\b"] {
            assert_eq!(
                scoped(value, "dept-1").unwrap_err().code,
                "ECOMMERCE_WAVE2_UNAVAILABLE",
                "branch {value:?}"
            );
            assert_eq!(
                scoped("branch-1", value).unwrap_err().code,
                "ECOMMERCE_WAVE2_UNAVAILABLE",
                "department {value:?}"
            );
        }
        let mut headers = HeaderMap::new();
        headers.insert(CONTEXT_USER, HeaderValue::from_static("user-1"));
        headers.insert(
            CONTEXT_COMPANY,
            HeaderValue::from_static("../company-1"),
        );
        assert_eq!(
            caller(&headers).unwrap_err().code,
            "ECOMMERCE_WAVE2_UNAVAILABLE"
        );
        headers.insert(CONTEXT_USER, HeaderValue::from_static("bad id"));
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("company-1"));
        assert_eq!(caller(&headers).unwrap_err().code, "SIGN_IN_REQUIRED");
    }

    #[test]
    fn caller_accepts_unicode_context_and_refuses_invalid_utf8_headers() {
        use erpx_platform_runtime_server::public::http_support::HeaderValue;
        let mut headers = HeaderMap::new();
        headers.insert(CONTEXT_USER, HeaderValue::from_str("用户-ü-1").unwrap());
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_str("公司-東京-1").unwrap());
        let resolved = caller(&headers).unwrap();
        assert_eq!(resolved.user_id, "用户-ü-1");
        assert_eq!(resolved.company_id, "公司-東京-1");
        for name in [CONTEXT_USER, CONTEXT_COMPANY, CONTEXT_BRANCH, CONTEXT_DEPARTMENT] {
            let mut bad = headers.clone();
            bad.insert(name.clone(), HeaderValue::from_bytes(&[0xFF, 0xFE]).unwrap());
            let code = caller(&bad).unwrap_err().code;
            if name == CONTEXT_USER {
                assert_eq!(code, "SIGN_IN_REQUIRED", "{name:?}");
            } else {
                assert_eq!(code, "ECOMMERCE_WAVE2_UNAVAILABLE", "{name:?}");
            }
        }
    }
}
