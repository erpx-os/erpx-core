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
    EcommerceCartAbandonHttpRequest, EcommerceCartCreateHttpRequest, EcommerceCartHttpBackend,
    EcommerceCartLineHttpRequest, EcommerceCheckoutActionHttpRequest,
    EcommerceCheckoutCreateHttpRequest,
};
use super::ecommerce_http::{EcommerceHttpFuture, EcommerceHttpResponse};
use super::wave2_postgres::PgOwnerWrite;
use crate::application::wave2::{MoneySnapshotWriter, execute_owner_write};
use crate::domain::cart::{
    AbandonCart, CreateCart, ValidatedCartLine, ValidatedCheckoutAction, added_subtotal_units,
    cart_abandon_values, cart_add_line_values, cart_create_values, checkout_create_values,
};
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
    first
        .to_str()
        .ok()
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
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
        Some(value) => match value
            .to_str()
            .ok()
            .filter(|text| !text.is_empty() && text.chars().count() <= 200)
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
    fn create_cart<'a>(
        &'a self,
        request: EcommerceCartCreateHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let key = CommandKey::new(request.key)?;
            let cart = CreateCart {
                key: key.clone(),
                channel_id: RecordId::new(request.channel_id)?,
                party_id: RecordId::new(request.party_id)?,
                warehouse_id: RecordId::new(request.warehouse_id)?,
                currency: request.currency.to_owned(),
            }
            .validate()?;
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
}
