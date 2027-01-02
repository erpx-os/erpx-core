use crate::business_http::BusinessScopeSlugs;
use crate::commerce::{ComposedCommerceOrders, commerce_actor};
use crate::ecommerce::{EcommerceConfiguration, ecommerce_actor};
use crate::ecommerce::context as work_context;
use erpx_commerce_server::public::commerce_returns::request_return;
use erpx_commerce_server::public::native_return_lines::{PgCommerceReturnLineRead, read_lines};
use erpx_commerce_server::public::order::{
    CommerceOrderActor, CommerceOrderSaveRepository, OrderAction, OrderKind,
    PgCommerceOrders, SaveOrderCommand,
    SaveOrderInput, SaveOrderLineInput, TransitionCommand, order_detail,
    parse_stock_reservation, save_order_outcome_native, transition_order_guarded,
};
use erpx_commerce_server::public::order_reservation::change_order_reservation;
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, current_package_catalogue,
    lock_purchase_read_sources,
};
use erpx_ecommerce_server::public::cart::{
    AbandonCart, AddCartLine, CartQuoteFacts, CartQuotePort, CreateCart, CreateCheckout,
    EcommerceCartPostgresBackend, ValidatedCheckoutAction,
};
use erpx_ecommerce_server::public::checkout_derivation::{
    CartCheckout, CartLine, OrderLine, derive_approve, derive_checkout_create,
    derive_fulfillment_links, derive_return_request, minor_to_decimal,
    require_checkout_version,
};
use erpx_ecommerce_server::public::ecommerce_http::EcommerceHttpResponse;
use erpx_ecommerce_server::public::ecommerce_route_command_http::{
    EcommerceRouteCheckoutActionHttpRequest, EcommerceRouteCheckoutCreateHttpRequest,
    EcommerceRouteCommandHttpBackend, EcommerceRouteCommandHttpFuture,
};
use erpx_ecommerce_server::public::ecommerce_route_http::{
    EcommerceDetail, EcommerceRouteHttpBackend, EcommerceRouteHttpFuture,
};
use erpx_ecommerce_server::public::native_detail_links::{
    DetailLinkScope, PgDetailLinkRead, read_detail_links,
};
use erpx_ecommerce_server::public::native_lane_39::{
    PgWorkspaceListRead, PgWorkspaceRowRead, WorkspaceScope, read_workspace_lists,
    read_workspace_rows,
};
use erpx_ecommerce_server::public::wave2::{PgOwnerWrite, execute_owner_write};
use erpx_finance_server::public::company_money::{
    ConversionInput, company_currency_scales, company_fx_rates, quote_money_conversion,
};
use erpx_finance_server::public::{FinanceCollation, decimal_to_units, embedded_currency_rules};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CommandKey, FailureKind, RecordId};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ECOMMERCE_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ECOMMERCE_UNAVAILABLE",
        "The Ecommerce workspace is unavailable.",
    )
}

/// `?` -> `$n` renumbering for owner read-plan statements executed on a
/// `PgConnection` (byte-copy of `commerce_invoicing.rs:442`).
fn renumbered(plan_sql: &str) -> String {
    let mut out = String::with_capacity(plan_sql.len() + 8);
    let mut index = 0usize;
    for ch in plan_sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Execute one landed owner read plan (single order bind) on this connection
/// and keep every column as JSON via `to_jsonb(source)`, the
/// `PgDetailLinkRead` row shape (`native_detail_links/postgres.rs`).
async fn order_section(
    connection: &mut PgConnection,
    statement: &str,
    order_id: &str,
) -> Result<Value, Error> {
    let sql = format!(
        "SELECT to_jsonb(source) FROM ({}) source",
        renumbered(statement)
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(order_id)
        .fetch_all(&mut *connection)
        .await?;
    let mut values = Vec::with_capacity(rows.len());
    for row in &rows {
        values.push(row.try_get::<Value, _>(0)?);
    }
    Ok(Value::Array(values))
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_REQUEST_INVALID",
        "Use one bounded Ecommerce request.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// UTC `YYYY-MM-DD` for a millisecond timestamp. Byte-identical copy of the
/// cart backend's private helper (`ecommerce_cart_postgres.rs:121-135`, TS
/// `toISOString().slice(0,10)`); the quote's transaction date must match the
/// date the cart backend stamps into its snapshot JSON (`:324`).
fn utc_date(millis: i64) -> String {
    let days = millis.div_euclid(86_400_000);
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

/// Minor units at scale 2 as a decimal string (inverse of the quote's
/// `decimal_to_units(amount, 2)`), without naming `BigInt` here.
fn minor_two(units: i64) -> String {
    let units = i128::from(units);
    let sign = if units < 0 { "-" } else { "" };
    let absolute = units.unsigned_abs();
    format!("{sign}{}.{:02}", absolute / 100, absolute % 100)
}

struct CartQuoteBackend;

impl CartQuotePort for CartQuoteBackend {
    fn quote<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        now: i64,
        company_id: &'a str,
        currency: &'a str,
        amount_units: &'a str,
    ) -> erpx_ecommerce_server::public::cart::CartQuoteFuture<'a> {
        Box::pin(async move {
            let amount_units: i64 = amount_units
                .parse()
                .map_err(|_| BusinessError::invalid(
                    "ECOMMERCE_WAVE2_VALUE_INVALID",
                    "Review the E-commerce write values.",
                ))?;
            let scales = company_currency_scales(&mut *connection, company_id)
                .await
                .map_err(business)?;
            let rates = company_fx_rates(&mut *connection, company_id)
                .await
                .map_err(business)?;
            let rules = embedded_currency_rules().map_err(|_| unavailable())?;
            let configured_scale = rules
                .scale(currency, scales.get(currency).copied())
                .map_err(|_| BusinessError::invalid(
                    "CURRENCY_SCALE_REQUIRED",
                    "Use a configured ISO currency scale.",
                ))?;
            // TS `planSnapshot` pins the caller's scale (`currencyScale: 2`
            // for cart lines) against the configured Company scale.
            if configured_scale != 2 {
                let message: &'static str = Box::leak(
                    format!(
                        "A {currency} transaction must use {configured_scale} decimal places."
                    )
                    .into_boxed_str(),
                );
                return Err(BusinessError::invalid("CURRENCY_SCALE_MISMATCH", message));
            }
            let collation = FinanceCollation::english().map_err(|_| unavailable())?;
            let quote = quote_money_conversion(
                &rules,
                &scales,
                &rates,
                &ConversionInput {
                    amount: minor_two(amount_units),
                    currency: currency.to_owned(),
                    target_currency: "USD".to_owned(),
                    transaction_date: utc_date(now),
                    require_rate: true,
                },
                &collation,
            )?;
            let converted = quote.converted.ok_or_else(|| {
                BusinessError::invalid(
                    "MANUAL_RATE_REQUIRED",
                    "A confirmed manual currency/USD rate is required.",
                )
            })?;
            let usd_units = decimal_to_units(&converted.amount, 2)
                .map_err(|_| unavailable())?
                .to_string();
            Ok(CartQuoteFacts {
                currency_scale: i64::from(quote.original.scale),
                usd_units,
                rate_id: converted
                    .source_rate_version
                    .filter(|id| id != "USD"),
                used_latest_fallback: converted.used_latest_fallback,
                captured_at: now,
            })
        })
    }
}

#[derive(Clone, Copy)]
struct RouteSources;

impl HoldingWorkSourcePreparation for RouteSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_purchase_read_sources(connection).await?;
            Ok(())
        })
    }
}

fn authentication_probed<'c>(
    _: &'c mut PgConnection,
    _: &'c erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext,
) -> PgWorkFuture<'c, (), BusinessError> {
    Box::pin(async { Ok(()) })
}

/// TS `scoped(row)`: the authorized actor re-scoped to the locked cart or
/// checkout row's branch/department (`application/commerce.ts:54`).
fn scoped_actor(
    current: &erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext,
    branch_id: String,
    department_id: Option<String>,
) -> Result<CommerceOrderActor, Error> {
    let mut actor = commerce_actor(current)?;
    actor.branch_id = Some(RecordId::new(branch_id)?);
    actor.department_id = department_id.map(RecordId::new).transpose()?;
    Ok(actor)
}

/// `ERPX_COMMERCE_PACKAGE_ENFORCEMENT` resolution mirroring TS
/// `commercePackageEnforcementMode`: disabled unless explicitly set, and
/// a non-disabled mode is honored only in the local environment.
fn ecommerce_enforcement_mode() -> Result<PackageEnforcementMode, Error> {
    let raw = std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
        .unwrap_or_else(|_| "disabled".to_owned());
    let mode = match raw.as_str() {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            )
            .into());
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").ok().as_deref() != Some("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        )
        .into());
    }
    Ok(mode)
}

/// Ecommerce purchase admission inside the command unit: capability
/// `sales.ecommerce` (`adapters/purchase-boundary.ts:40,56`), purpose
/// `new-work` for checkout creation and approve-order, `settle-existing`
/// for the other checkout actions (`adapters/ecommerce.ts:178-179`).
/// Mirrors the composed Commerce repo's purchase gate
/// (`commerce.rs:204-229`). Mode resolves from
/// `ERPX_COMMERCE_PACKAGE_ENFORCEMENT` (default disabled, mirroring TS
/// `commercePackageEnforcementMode`); the reader bypasses facts when
/// disabled. Inner composed-repo gates keep their own mode.
async fn require_ecommerce_purchase(
    connection: &mut PgConnection,
    company: &erpx_platform_shared_server::public::CompanyId,
    purpose: CapabilityPurpose,
    now: erpx_platform_shared_server::public::TimestampMillis,
) -> Result<(), Error> {
    let catalogue = current_package_catalogue()?;
    let mode = ecommerce_enforcement_mode()?;
    PgCapabilityDecisionReader::new(company.clone(), connection, &catalogue)
        .require("sales.ecommerce", purpose, mode, now)
        .await
        .map(|_| ())
}

/// One cart-owner write on the caller's connection (never a nested
/// `PgUnitOfWork`): the exact payload + ledger path the cart backend uses
/// for `checkout.create` / `checkout.confirm` / `checkout.fulfillment` /
/// `checkout.return` (`ecommerce_cart_postgres.rs:433-467`).
struct OwnerWrite<'a> {
    company: &'a str,
    actor: &'a str,
    key: &'a CommandKey,
    kind: &'a str,
    record_id: &'a str,
    values: Vec<Value>,
    now: erpx_platform_shared_server::public::TimestampMillis,
}

async fn run_owner_write(
    connection: &mut PgConnection,
    write: OwnerWrite<'_>,
) -> Result<(), Error> {
    let OwnerWrite { company, actor, key, kind, record_id, values, now } = write;
    let raw = json!({"kind": kind, "recordId": record_id, "values": values});
    let mut repository = PgOwnerWrite::new(&mut *connection, company);
    #[cfg(feature = "existing-business")]
    {
        repository = repository.with_money(Arc::new(crate::ecommerce_checkout_commands::FinanceMoneySnapshot));
    }
    execute_owner_write(actor, &raw, Some(key), &mut repository, now).await?;
    Ok(())
}

#[derive(Clone)]
enum CartMutation {
    Create(CreateCart),
    Add(AddCartLine),
    Abandon(AbandonCart),
}

impl CartMutation {
    fn purpose(&self) -> CapabilityPurpose {
        match self {
            Self::Create(_) | Self::Add(_) => CapabilityPurpose::NewWork,
            Self::Abandon(_) => CapabilityPurpose::SettleExisting,
        }
    }
}

fn command_workspace(
    mut request: HoldingWorkspaceRequest,
    company: &erpx_platform_shared_server::public::CompanyId,
) -> Result<HoldingWorkspaceRequest, BusinessError> {
    if &request.company_id != company || request.expected.is_none() {
        return Err(scope());
    }
    request.mutation = true;
    Ok(request)
}

pub struct EcommerceRouteCommandService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: EcommerceConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> EcommerceRouteCommandService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: EcommerceConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self { authorizer, configuration, clock }
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "commerce.read".into(),
            module: Some("ecommerce".into()),
            destination: "ecommerce".into(),
            api: true,
        }
    }

    fn command_input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company().clone();
        move || command_workspace(input()?, &company)
    }

    async fn mutate_cart(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: CapturedHoldingMutation,
        command: CartMutation,
    ) -> Result<EcommerceHttpResponse, Error> {
        let holding = self.configuration.holding().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(move || selection.resolve()),
                Self::access(),
                RouteSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        current.require_permission("commerce.sales")?;
                        let actor = ecommerce_actor(current)?;
                        let now = clock.now();
                        actor.require_write(now)?;
                        require_ecommerce_purchase(connection, &company, command.purpose(), now).await?;
                        if let CartMutation::Create(create) = &command {
                            let currency = create.validate()?.currency;
                            let mapping = erpx_commerce_server::public::ecommerce_listing_source::functional_currency(
                                connection, &company,
                            ).await?;
                            if !mapping.is_some_and(|m| m.currency == currency && m.base_currency == currency) {
                                return Err(BusinessError::invalid(
                                    "ECOMMERCE_CURRENCY_MAPPING_REQUIRED",
                                    "Use the configured Sales functional currency for this cart.",
                                ).into());
                            }
                        }
                        let mut repository = PgOwnerWrite::new(connection, company.as_str())
                            .with_money(Arc::new(crate::ecommerce_checkout_commands::FinanceMoneySnapshot));
                        let data = match command {
                            CartMutation::Create(input) => EcommerceCartPostgresBackend::create_cart(
                                &mut repository, &actor, &input, now,
                            ).await?,
                            CartMutation::Add(input) => EcommerceCartPostgresBackend::add_cart_line(
                                &mut repository, &actor, &input, &CartQuoteBackend, now,
                            ).await?,
                            CartMutation::Abandon(input) => EcommerceCartPostgresBackend::abandon_cart(
                                &mut repository, &actor, &input, now,
                            ).await?,
                        };
                        Ok(EcommerceHttpResponse { data, context: work_context(current) })
                    })
                },
            )
            .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_checkout<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: String,
        cart_id: String,
        expected_version: i64,
        order_date: String,
        due_date: String,
    ) -> Result<EcommerceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::access(),
                RouteSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let cart_id = cart_id.clone();
                    let order_date = order_date.clone();
                    let due_date = due_date.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = ecommerce_actor(current)?;
                        let now = clock.now();
                        actor.require_write(now)?;
                        let company_id = current.selection().workspace().company_id.clone();
                        require_ecommerce_purchase(
                            connection,
                            &company_id,
                            CapabilityPurpose::NewWork,
                            now,
                        )
                        .await?;
                        let branch = actor.branch_id.clone();
                        let department = actor.department_id.clone();
                        let cart_row = sqlx::query(
                            "SELECT c.id,c.party_id,c.warehouse_id,c.branch_id,\
                             c.department_id,c.status,c.version \
                             FROM ecommerce_carts c \
                             WHERE c.id=$1 AND c.company_id=$2 \
                               AND ($3::text IS NULL OR c.branch_id=$3) \
                               AND ($4::text IS NULL OR c.department_id=$4) \
                             FOR UPDATE OF c",
                        )
                        .bind(&cart_id)
                        .bind(company.as_str())
                        .bind(branch.as_ref().map(|v| v.as_str()))
                        .bind(department.as_ref().map(|v| v.as_str()))
                        .fetch_optional(&mut *connection)
                        .await?;
                        let cart_row = cart_row.ok_or_else(|| {
                            BusinessError::new(
                                FailureKind::NotFound,
                                "CART_NOT_FOUND",
                                "Cart not found.",
                            )
                        })?;
                        let cart = CartCheckout {
                            cart_id: cart_row.try_get("id")?,
                            party_id: cart_row.try_get("party_id")?,
                            warehouse_id: cart_row.try_get("warehouse_id")?,
                            branch_id: cart_row.try_get("branch_id")?,
                            department_id: cart_row.try_get("department_id")?,
                            status: cart_row.try_get("status")?,
                            version: cart_row.try_get("version")?,
                        };
                        let checkout_command = CreateCheckout {
                            key: CommandKey::new(&key)?,
                            cart_id: RecordId::new(&cart_id)?,
                            expected_version,
                            order_date: order_date.clone(),
                            due_date: due_date.clone(),
                        };
                        if let Some(data) = PgOwnerWrite::new(&mut *connection, company.as_str())
                            .replay_checkout_create(&actor, &checkout_command, now)
                            .await?
                        {
                            return Ok(EcommerceHttpResponse {
                                data,
                                context: work_context(current),
                            });
                        }
                        let line_rows = sqlx::query(
                            "SELECT product_id,quantity_milli,price_minor \
                             FROM ecommerce_cart_lines WHERE cart_id=$1 ORDER BY ordinal,id",
                        )
                        .bind(&cart_id)
                        .fetch_all(&mut *connection)
                        .await?;
                        let mut lines = Vec::with_capacity(line_rows.len());
                        for row in &line_rows {
                            lines.push(CartLine {
                                product_id: row.try_get("product_id")?,
                                quantity_milli: row.try_get("quantity_milli")?,
                                price_minor: row.try_get("price_minor")?,
                            });
                        }
                        let derived = derive_checkout_create(
                            &cart,
                            &lines,
                            expected_version,
                            &order_date,
                            &due_date,
                        )?;
                        let scoped = scoped_actor(
                            current,
                            derived.branch_id.clone(),
                            derived.department_id.clone(),
                        )?;
                        let command = SaveOrderCommand {
                            key: CommandKey::new(derived.order_key.clone())?,
                            order_id: None,
                            input: SaveOrderInput {
                                kind: OrderKind::Sales,
                                party_id: cart.party_id.clone(),
                                warehouse_id: Some(cart.warehouse_id.clone()),
                                order_date: order_date.clone(),
                                due_date: due_date.clone(),
                                note: format!("E-commerce cart {}", cart.cart_id),
                                price_list_id: None,
                                discount_reason: None,
                                lines: lines
                                    .iter()
                                    .map(|line| SaveOrderLineInput {
                                        product_id: line.product_id.clone(),
                                        quantity: minor_to_decimal(line.quantity_milli, 3),
                                        price: minor_to_decimal(line.price_minor, 2),
                                        tax_bps: 0,
                                    })
                                    .collect(),
                                expected_version: None,
                                request_id: None,
                                request_version: None,
                                rfq_id: None,
                                rfq_version: None,
                            },
                        };
                        let submitted = {
                            let mut repository = ComposedCommerceOrders::new(connection);
                            let outcome = save_order_outcome_native(
                                &scoped, &command, &mut repository, now,
                            )
                            .await?;
                            if outcome.plan.is_some() {
                                sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                                    .execute(&mut *repository.connection())
                                    .await?;
                                repository.require_save_money().await?;
                            }
                            let order_id = outcome.receipt.id.clone();
                            let submit = TransitionCommand {
                                key: CommandKey::new(derived.submit_key.clone())?,
                                order_id: RecordId::new(&order_id)?,
                                action: OrderAction::Submit,
                                expected_version: 1,
                                reason: None,
                            };
                            let receipt = transition_order_guarded(&scoped, &submit, &mut repository, now)
                                .await?;
                            if receipt.id != order_id || receipt.state != "submitted" {
                                return Err(unavailable().into());
                            }
                            repository.require_retained_conversion().await?;
                            receipt
                        };
                        let data = PgOwnerWrite::new(&mut *connection, company.as_str())
                            .persist_checkout_create(
                                &actor,
                                &checkout_command,
                                submitted.id,
                                submitted.version,
                                now,
                            )
                            .await?;
                        Ok(EcommerceHttpResponse {
                            data,
                            context: work_context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn checkout_action<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: String,
        checkout_id: String,
        body: Value,
    ) -> Result<EcommerceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::access(),
                RouteSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let checkout_id = checkout_id.clone();
                    let body = body.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = ecommerce_actor(current)?;
                        let now = clock.now();
                        actor.require_write(now)?;
                        let action_name = body
                            .get("action")
                            .and_then(Value::as_str)
                            .ok_or_else(request_invalid)?;
                        let expected_version = body
                            .get("expectedVersion")
                            .and_then(Value::as_i64)
                            .ok_or_else(request_invalid)?;
                        let reason = body
                            .get("reason")
                            .and_then(Value::as_str)
                            .ok_or_else(request_invalid)?
                            .to_owned();
                        let purpose = if action_name == "approve-order" {
                            CapabilityPurpose::NewWork
                        } else {
                            CapabilityPurpose::SettleExisting
                        };
                        let company_id = current.selection().workspace().company_id.clone();
                        require_ecommerce_purchase(connection, &company_id, purpose, now).await?;
                        // `ecommerce_checkouts` carries no branch/department
                        // columns (insert at `wave2_postgres.rs:371-375`);
                        // TS `scoped(checkout)` reads them via the checkout
                        // detail join, so scope through the cart row.
                        let branch = actor.branch_id.clone();
                        let department = actor.department_id.clone();
                        let row = sqlx::query(
                            "SELECT co.sales_order_id,co.sales_order_version,\
                             co.status,co.version,c.branch_id,c.department_id \
                             FROM ecommerce_checkouts co \
                             JOIN ecommerce_carts c ON c.id=co.cart_id \
                             WHERE co.id=$1 AND c.company_id=$2 \
                               AND ($3::text IS NULL OR c.branch_id=$3) \
                               AND ($4::text IS NULL OR c.department_id=$4) \
                             FOR UPDATE OF co",
                        )
                        .bind(&checkout_id)
                        .bind(company.as_str())
                        .bind(branch.as_ref().map(|v| v.as_str()))
                        .bind(department.as_ref().map(|v| v.as_str()))
                        .fetch_optional(&mut *connection)
                        .await?;
                        let row = row.ok_or_else(|| {
                            BusinessError::new(
                                FailureKind::NotFound,
                                "CHECKOUT_NOT_FOUND",
                                "Checkout not found.",
                            )
                        })?;
                        let sales_order_id: String = row.try_get("sales_order_id")?;
                        let sales_order_version: i64 = row.try_get("sales_order_version")?;
                        let checkout_status: String = row.try_get("status")?;
                        let checkout_version: i64 = row.try_get("version")?;
                        let checkout_branch: String = row.try_get("branch_id")?;
                        let checkout_department: Option<String> =
                            row.try_get("department_id")?;
                        require_checkout_version(checkout_version, expected_version)?;
                        let scoped = scoped_actor(
                            current,
                            checkout_branch.clone(),
                            checkout_department.clone(),
                        )?;
                        let command_key = CommandKey::new(&key)?;
                        let (status, data) = match action_name {
                            "approve-order" => {
                                // TS `commerce.ts:123` guard, mirrored by
                                // `derive_approve` (`checkout_derivation.rs:172-178`).
                                if checkout_status != "submitted" {
                                    return Err(BusinessError::new(
                                        FailureKind::Conflict,
                                        "ECOMMERCE_SOURCE_CHANGED",
                                        "Only a submitted checkout can be approved.",
                                    )
                                    .into());
                                }
                                {
                                    let mut repository =
                                        ComposedCommerceOrders::new(&mut *connection);
                                    let approve = TransitionCommand {
                                        key: CommandKey::new(format!("{key}:approve"))?,
                                        order_id: RecordId::new(&sales_order_id)?,
                                        action: OrderAction::Approve,
                                        expected_version: sales_order_version,
                                        reason: Some(reason.clone()),
                                    };
                                    transition_order_guarded(
                                        &scoped, &approve, &mut repository, now,
                                    )
                                    .await?;
                                    repository.require_retained_conversion().await?;
                                }
                                let document = {
                                    let mut reads = PgCommerceOrders::new(&mut *connection);
                                    order_detail(&scoped, &sales_order_id, &mut reads, now)
                                        .await?
                                };
                                let expires_at = body
                                    .get("expiresAt")
                                    .and_then(Value::as_i64)
                                    .filter(|v| *v >= 1);
                                let order_lines: Vec<OrderLine> = document
                                    .lines
                                    .iter()
                                    .map(|line| OrderLine {
                                        line_id: line.id.clone(),
                                        quantity_milli: line.quantity_milli,
                                        fulfilled_milli: line.fulfilled_milli,
                                    })
                                    .collect();
                                let derived = derive_approve(
                                    &key,
                                    &reason,
                                    expires_at,
                                    now.get(),
                                    &checkout_status,
                                    sales_order_version,
                                    document.order.version,
                                    &order_lines,
                                )?;
                                for reserve in &derived.reserves {
                                    let input: erpx_commerce_server::public::order::ReservationInput =
                                        parse_stock_reservation(&reserve.input)?;
                                    change_order_reservation(
                                        &mut *connection,
                                        company.as_str(),
                                        Some(checkout_branch.as_str()),
                                        checkout_department.as_deref(),
                                        actor.user_id.as_str(),
                                        &sales_order_id,
                                        &input,
                                        &reserve.key,
                                        now.get(),
                                    )
                                    .await
                                    .map_err(business)?;
                                }
                                let action = ValidatedCheckoutAction::ApproveOrder {
                                    checkout_id: checkout_id.clone(),
                                    expected_version,
                                    reason: reason.clone(),
                                    sales_order_version: derived.final_order_version,
                                    expires_at,
                                };
                                run_owner_write(
                                    connection,
                                    OwnerWrite {
                                        company: company.as_str(),
                                        actor: actor.user_id.as_str(),
                                        key: &command_key,
                                        kind: "checkout.confirm",
                                        record_id: &checkout_id,
                                        values: action.values(&key, now.get()),
                                        now,
                                    },
                                )
                                .await?;
                                (
                                    "confirmed".to_owned(),
                                    json!({
                                        "id": checkout_id,
                                        "status": "confirmed",
                                        "version": expected_version + 1,
                                    }),
                                )
                            }
                            "sync-fulfillment" => {
                                let document = {
                                    let mut reads = PgCommerceOrders::new(&mut *connection);
                                    order_detail(&scoped, &sales_order_id, &mut reads, now)
                                        .await?
                                };
                                // TS reads `order.fulfillments` off the
                                // Commerce document (`commerce.ts:134`,
                                // `ecommerce.ts:146-151`); the Rust document
                                // (`domain/order.rs:451-454`) has no
                                // fulfillments field, so list them here.
                                let fulfillment_rows = sqlx::query(
                                    "SELECT f.id FROM commerce_fulfillments f \
                                     JOIN commerce_orders o ON o.id=f.order_id \
                                     WHERE f.order_id=$1 AND o.company_id=$2 \
                                     ORDER BY f.created_at DESC, f.id DESC",
                                )
                                .bind(&sales_order_id)
                                .bind(company.as_str())
                                .fetch_all(&mut *connection)
                                .await?;
                                let mut fulfillment_ids = Vec::with_capacity(fulfillment_rows.len());
                                for frow in &fulfillment_rows {
                                    fulfillment_ids.push(frow.try_get::<String, _>("id")?);
                                }
                                let links = derive_fulfillment_links(
                                    &fulfillment_ids,
                                    document.order.version,
                                    &document.order.state,
                                    now.get(),
                                );
                                let status = document.order.state.clone();
                                let action = ValidatedCheckoutAction::SyncFulfillment {
                                    checkout_id: checkout_id.clone(),
                                    expected_version,
                                    reason: reason.clone(),
                                    status: status.clone(),
                                    sales_order_version: document.order.version,
                                    links,
                                };
                                run_owner_write(
                                    connection,
                                    OwnerWrite {
                                        company: company.as_str(),
                                        actor: actor.user_id.as_str(),
                                        key: &command_key,
                                        kind: "checkout.fulfillment",
                                        record_id: &checkout_id,
                                        values: action.values(&key, now.get()),
                                        now,
                                    },
                                )
                                .await?;
                                (
                                    status.clone(),
                                    json!({
                                        "id": checkout_id,
                                        "status": status,
                                        "version": expected_version + 1,
                                    }),
                                )
                            }
                            "request-return" => {
                                let fulfillment_id = body
                                    .get("fulfillmentId")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned);
                                let fulfillment_version = body
                                    .get("fulfillmentVersion")
                                    .and_then(Value::as_i64);
                                let date = body
                                    .get("date")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned);
                                let return_lines = body.get("lines").cloned();
                                let derived = derive_return_request(
                                    &key,
                                    &reason,
                                    fulfillment_id.as_deref(),
                                    fulfillment_version,
                                    date.as_deref(),
                                    return_lines.as_ref(),
                                )?;
                                let fulfillment_id = fulfillment_id
                                    .as_deref()
                                    .ok_or_else(request_invalid)?;
                                let fulfillment_version = fulfillment_version
                                    .ok_or_else(request_invalid)?;
                                let current: bool = sqlx::query_scalar(
                                    "SELECT EXISTS(SELECT 1 FROM commerce_fulfillments f \
                                     JOIN commerce_orders o ON o.id=f.order_id \
                                     WHERE f.id=$1 AND f.order_id=$2 AND f.version=$3 \
                                       AND o.company_id=$4)",
                                )
                                .bind(fulfillment_id)
                                .bind(&sales_order_id)
                                .bind(fulfillment_version)
                                .bind(company.as_str())
                                .fetch_one(&mut *connection)
                                .await?;
                                if !current {
                                    return Err(BusinessError::new(
                                        FailureKind::NotFound,
                                        "ECOMMERCE_FULFILLMENT_NOT_FOUND",
                                        "Select a current delivery from this checkout.",
                                    )
                                    .into());
                                }
                                let result = request_return(
                                    &mut *connection,
                                    company.as_str(),
                                    actor.user_id.as_str(),
                                    fulfillment_id,
                                    &derived.input,
                                    &derived.key,
                                    now.get(),
                                )
                                .await
                                .map_err(business)?;
                                let commerce_return_id = result
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .ok_or_else(unavailable)?
                                    .to_owned();
                                let return_status = result
                                    .get("status")
                                    .and_then(Value::as_str)
                                    .unwrap_or("requested")
                                    .to_owned();
                                let action = ValidatedCheckoutAction::RequestReturn {
                                    checkout_id: checkout_id.clone(),
                                    expected_version,
                                    reason: reason.clone(),
                                    fulfillment_id: fulfillment_id.to_owned(),
                                    fulfillment_version,
                                    date: date.ok_or_else(request_invalid)?,
                                    commerce_return_id: commerce_return_id.clone(),
                                    return_status,
                                };
                                run_owner_write(
                                    connection,
                                    OwnerWrite {
                                        company: company.as_str(),
                                        actor: actor.user_id.as_str(),
                                        key: &command_key,
                                        kind: "checkout.return",
                                        record_id: &checkout_id,
                                        values: action.values(&key, now.get()),
                                        now,
                                    },
                                )
                                .await?;
                                // TS `commitReturn` receipt carries
                                // `commerceReturnId` (`ecommerce.ts:159`;
                                // the TS integration test reads it).
                                // The cart sub-path receipt omits it
                                // (`ecommerce_cart_postgres.rs:469-477`).
                                (
                                    "return_requested".to_owned(),
                                    json!({
                                        "id": checkout_id,
                                        "status": "return_requested",
                                        "commerceReturnId": commerce_return_id,
                                        "version": expected_version + 1,
                                    }),
                                )
                            }
                            _ => return Err(request_invalid().into()),
                        };
                        let _ = status;
                        Ok(EcommerceHttpResponse {
                            data,
                            context: work_context(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct EcommerceRouteCommandBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<EcommerceRouteCommandService<C>>,
}

impl<C: Clock + Send + Sync + 'static> EcommerceRouteCommandBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<EcommerceRouteCommandService<C>>,
    ) -> Self {
        Self { policy, scopes, service }
    }

    fn cart<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        command: CartMutation,
    ) -> EcommerceRouteCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.context(headers)?;
            self.service
                .mutate_cart(host, proof, selection, command)
                .await
                .map_err(business)
        })
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, CapturedHoldingMutation), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            CapturedHoldingMutation::capture(headers, branch, department),
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> EcommerceRouteCommandHttpBackend
    for EcommerceRouteCommandBackend<C>
{
    fn create_cart<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        command: CreateCart,
    ) -> EcommerceRouteCommandHttpFuture<'a> {
        self.cart(host, headers, CartMutation::Create(command))
    }

    fn add_cart_line<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        command: AddCartLine,
    ) -> EcommerceRouteCommandHttpFuture<'a> {
        self.cart(host, headers, CartMutation::Add(command))
    }

    fn abandon_cart<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        command: AbandonCart,
    ) -> EcommerceRouteCommandHttpFuture<'a> {
        self.cart(host, headers, CartMutation::Abandon(command))
    }

    fn create_checkout<'a>(
        &'a self,
        request: EcommerceRouteCheckoutCreateHttpRequest<'a>,
    ) -> EcommerceRouteCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .create_checkout(
                    request.host,
                    proof,
                    move || selection.resolve(),
                    request.key.to_owned(),
                    request.cart_id.to_owned(),
                    request.expected_version,
                    request.order_date.to_owned(),
                    request.due_date.to_owned(),
                )
                .await
                .map_err(business)
        })
    }

    fn checkout_action<'a>(
        &'a self,
        request: EcommerceRouteCheckoutActionHttpRequest<'a>,
    ) -> EcommerceRouteCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .checkout_action(
                    request.host,
                    proof,
                    move || selection.resolve(),
                    request.key.to_owned(),
                    request.checkout_id.to_owned(),
                    request.body.clone(),
                )
                .await
                .map_err(business)
        })
    }
}
/// TS `ecommercePurchaseControls` (`purchase-boundary.ts`): `None` while
/// enforcement is disabled (the default, mirroring TS); otherwise the
/// `sales.ecommerce` history gate plus the grouped access booleans
/// intersected with the caller's `commerce.sales` / `commerce.approve`
/// permissions. The read gate (`requireEcommercePurchasedRead`, purpose
/// `history`) runs first, as in TS.
async fn purchase_controls(
    connection: &mut PgConnection,
    company: &erpx_platform_shared_server::public::CompanyId,
    current: &erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext,
    now: erpx_platform_shared_server::public::TimestampMillis,
) -> Result<Option<Value>, Error> {
    let mode = ecommerce_enforcement_mode()?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    require_ecommerce_purchase(connection, company, CapabilityPurpose::History, now).await?;
    let catalogue = current_package_catalogue()?;
    let access = PgCapabilityDecisionReader::new(company.clone(), connection, &catalogue)
        .access("sales.ecommerce", mode, now)
        .await?;
    let write = current.require_permission("commerce.sales").is_ok();
    let review = write && current.require_permission("commerce.approve").is_ok();
    Ok(Some(json!({
        "newWork": access.new_work && write,
        "settleExisting": access.settle_existing && write,
        "history": access.history,
        "revision": access.revision,
        "canReview": review,
    })))
}

/// Exact-path `GET /ecommerce` read service: the retained TS `GET` dispatch
/// (bare workspace read, `id=` checkout detail) behind the same authorizer
/// unit shape as the POST command service. Workspace lists/rows come from
/// the landed lane-39 owner readers on the Holding pool; product, party and
/// warehouse candidates are the exact closed statements the TS repository
/// delegated to (`commerce_rd_product_active_options`,
/// `finance_rd_ecommerce_customer_candidates`, `commerce_rd_warehouses_active`).
/// Checkout parts scope the detail row through its cart, then render the
/// native order document plus the owner detail links.
pub struct EcommerceRouteReadService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: EcommerceConfiguration,
    clock: Arc<C>,
    pool: DatabasePool,
}

impl<C: Clock + Send + Sync + 'static> EcommerceRouteReadService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: EcommerceConfiguration,
        clock: Arc<C>,
        pool: DatabasePool,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            pool,
        }
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "commerce.read".into(),
            module: Some("ecommerce".into()),
            destination: "ecommerce".into(),
            api: true,
        }
    }

    fn read_input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company().clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    pub async fn workspace<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        let pool = self.pool.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.read_input(input),
                Self::access(),
                RouteSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let pool = pool.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = ecommerce_actor(current)?;
                        let now = clock.now();
                        let company_id = current.selection().workspace().company_id.clone();
                        // TS adapter order: purchased-read gate, workspace
                        // reads, then purchase controls.
                        require_ecommerce_purchase(
                            connection,
                            &company_id,
                            CapabilityPurpose::History,
                            now,
                        )
                        .await?;
                        let branch = actor.branch_id.as_ref().map(|v| v.as_str().to_owned());
                        let department =
                            actor.department_id.as_ref().map(|v| v.as_str().to_owned());
                        let lists = read_workspace_lists(
                            &PgWorkspaceListRead::new(pool.clone()),
                            company.as_str().to_owned(),
                            branch.clone(),
                            department.clone(),
                        )
                        .await?;
                        let rows = read_workspace_rows(
                            &PgWorkspaceRowRead::new(pool.clone()),
                            WorkspaceScope {
                                company_id: company.as_str(),
                                branch_id: branch.as_deref(),
                                department_id: department.as_deref(),
                            },
                        )
                        .await?;
                        let product_rows = sqlx::query(
                            "SELECT id,name FROM commerce_products \
                             WHERE company_id=$1 AND status='active' ORDER BY name",
                        )
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await?;
                        let mut products = Vec::with_capacity(product_rows.len());
                        for row in &product_rows {
                            products.push(json!({
                                "id": row.try_get::<String, _>("id")?,
                                "name": row.try_get::<String, _>("name")?,
                            }));
                        }
                        let party_rows = sqlx::query(
                            "SELECT id,name FROM finance_parties \
                             WHERE company_id=$1 AND kind='customer' AND status='active' \
                             ORDER BY name",
                        )
                        .bind(company.as_str())
                        .fetch_all(&mut *connection)
                        .await?;
                        let mut parties = Vec::with_capacity(party_rows.len());
                        for row in &party_rows {
                            parties.push(json!({
                                "id": row.try_get::<String, _>("id")?,
                                "name": row.try_get::<String, _>("name")?,
                            }));
                        }
                        let warehouse_rows = sqlx::query(
                            "SELECT id,name,branch_id FROM commerce_warehouses \
                             WHERE company_id=$1 AND status='active' \
                             AND ($2::text IS NULL OR branch_id=$2) ORDER BY name",
                        )
                        .bind(company.as_str())
                        .bind(branch.as_deref())
                        .fetch_all(&mut *connection)
                        .await?;
                        let mut warehouses = Vec::with_capacity(warehouse_rows.len());
                        for row in &warehouse_rows {
                            warehouses.push(json!({
                                "id": row.try_get::<String, _>("id")?,
                                "name": row.try_get::<String, _>("name")?,
                                "branch_id": row.try_get::<String, _>("branch_id")?,
                            }));
                        }
                        let purchase =
                            purchase_controls(connection, &company_id, current, now).await?;
                        let mut data = json!({
                            "channels": lists["channels"],
                            "listings": rows["listings"],
                            "carts": lists["carts"],
                            "checkouts": rows["checkouts"],
                            "products": products,
                            "parties": parties,
                            "warehouses": warehouses,
                        });
                        if let Some(purchase) = purchase {
                            data["purchase"] = purchase;
                        }
                        Ok(json!({ "data": data, "context": work_context(current) }))
                    })
                },
            )
            .await
    }

    pub async fn detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        detail: EcommerceDetail,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding().clone();
        let company = self.configuration.company().clone();
        let clock = self.clock.clone();
        let pool = self.pool.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.read_input(input),
                Self::access(),
                RouteSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let pool = pool.clone();
                    let detail = detail.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = ecommerce_actor(current)?;
                        let now = clock.now();
                        let company_id = current.selection().workspace().company_id.clone();
                        require_ecommerce_purchase(
                            connection,
                            &company_id,
                            CapabilityPurpose::History,
                            now,
                        )
                        .await?;
                        actor.require_read(now)?;
                        let (checkout_id, include_order) = match detail {
                            EcommerceDetail::Cart(cart_id) => {
                                let data = EcommerceCartPostgresBackend::read_authorized(
                                    connection, &actor, &cart_id, now,
                                ).await?;
                                return Ok(json!({"data": data, "context": work_context(current)}));
                            }
                            EcommerceDetail::Checkout(id) => (id, false),
                            EcommerceDetail::CheckoutWithOrder(id) => (id, true),
                        };
                        let checkout_scope = erpx_ecommerce_server::public::native_checkout_detail::CheckoutDetailScope {
                            checkout_id: checkout_id.clone(),
                            company_id: company.as_str().to_owned(),
                            branch_id: actor.branch_id.as_ref().map(|id| id.as_str().to_owned()),
                            department_id: actor.department_id.as_ref().map(|id| id.as_str().to_owned()),
                        };
                        let checkout = erpx_ecommerce_server::public::native_checkout_detail::PgCheckoutDetailRead::read_authorized(
                            connection, &checkout_scope,
                        ).await?;
                        if !include_order {
                            return Ok(json!({"checkout": checkout}));
                        }
                        let sales_order_id = checkout["sales_order_id"].as_str().ok_or_else(unavailable)?.to_owned();
                        let checkout_branch = checkout["branch_id"].as_str().ok_or_else(unavailable)?.to_owned();
                        let checkout_department = match checkout.get("department_id") {
                            Some(Value::Null) => None,
                            Some(Value::String(id)) => Some(id.clone()),
                            _ => return Err(unavailable().into()),
                        };
                        let scoped = scoped_actor(current, checkout_branch, checkout_department)?;
                        let mut order = {
                            let mut reads = PgCommerceOrders::new(&mut *connection);
                            order_detail(&scoped, &sales_order_id, &mut reads, now).await?
                        }
                        .to_wire();
                        // TS `getOrder` sections the checkout UI reads
                        // (`ecommerce-checkout-controls.tsx:18,68-103`):
                        // fulfillments (Finance plan), fulfillmentLines
                        // (Commerce return-line reader), lotAllocations
                        // (Inventory plan). Plans resolved by kind string,
                        // the `executive_generation_worker` precedent.
                        let fulfillments_statement =
                            erpx_finance_server::public::native_finance_read::read_statement(
                                "finance_rd_commerce_fulfillment_list",
                            )
                            .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
                        order["fulfillments"] =
                            order_section(connection, fulfillments_statement.sql, &sales_order_id)
                                .await?;
                        let fulfillment_lines = read_lines(
                            &PgCommerceReturnLineRead::new(pool.clone()),
                            scoped.company_id.as_str(),
                            &sales_order_id,
                        )
                        .await
                        .map_err(PgTransactionError::Business)?;
                        order["fulfillmentLines"] = Value::Array(
                            fulfillment_lines
                                .into_iter()
                                .map(|line| line.into_value())
                                .collect(),
                        );
                        let lots_statement =
                            erpx_inventory_server::public::native_command::read_statement(
                                "inventory_rd_commerce_return_allocations_returned",
                            )
                            .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
                        order["lotAllocations"] =
                            order_section(connection, lots_statement.sql, &sales_order_id).await?;
                        if checkout_id.is_empty() || company_id.as_str().is_empty() {
                            return Err(scope().into());
                        }
                        let links = read_detail_links(
                            &PgDetailLinkRead::new(pool),
                            &DetailLinkScope {
                                checkout_id: checkout_id.clone(),
                                company_id: company_id.as_str().to_owned(),
                            },
                        )
                        .await?;
                        let purchase =
                            purchase_controls(connection, &company_id, current, now).await?;
                        let mut parts = json!({
                            "checkout": checkout,
                            "order": order,
                            "fulfillmentLinks": links["fulfillmentLinks"],
                            "returnLinks": links["returnLinks"],
                        });
                        if let Some(purchase) = purchase {
                            parts["purchase"] = purchase;
                        }
                        Ok(json!({"data": parts, "context": work_context(current)}))
                    })
                },
            )
            .await
    }
}

pub struct EcommerceRouteReadBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<EcommerceRouteReadService<C>>,
}

impl<C: Clock + Send + Sync + 'static> EcommerceRouteReadBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<EcommerceRouteReadService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(String, DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        // The owner router already resolved (Host, slug) to this target and
        // rejected duplicate Host headers before dispatch; re-extract for
        // the authorizer unit.
        let host = headers
            .get("host")
            .and_then(|value| value.to_str().ok())
            .filter(|value| !value.is_empty())
            .ok_or_else(not_found)?
            .to_owned();
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            host,
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.configuration.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> EcommerceRouteHttpBackend for EcommerceRouteReadBackend<C> {
    fn workspace<'a>(&'a self, headers: &'a HeaderMap) -> EcommerceRouteHttpFuture<'a, Value> {
        Box::pin(async move {
            let (host, proof, selection) = self.context(headers)?;
            self.service
                .workspace(&host, proof, move || Ok(selection))
                .await
                .map_err(business)
        })
    }

    fn detail<'a>(
        &'a self,
        headers: &'a HeaderMap,
        detail: EcommerceDetail,
    ) -> EcommerceRouteHttpFuture<'a, Value> {
        Box::pin(async move {
            let (host, proof, selection) = self.context(headers)?;
            self.service
                .detail(&host, proof, move || Ok(selection), detail)
                .await
                .map_err(business)
        })
    }

    fn authenticate<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> EcommerceRouteHttpFuture<'a, ()> {
        Box::pin(async move {
            let host = headers
                .get("host")
                .and_then(|value| value.to_str().ok())
                .filter(|value| !value.is_empty())
                .ok_or_else(not_found)?
                .to_owned();
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            const PROBED: &'static str = "ECOMMERCE_AUTHENTICATION_PROBED";
            let probed = self
                .service
                .authorizer
                .execute_with_sources_deferred(
                    &host,
                    inbound.into_proof(),
                    move || {
                        Err::<HoldingWorkspaceRequest, BusinessError>(BusinessError::new(
                            FailureKind::Conflict,
                            PROBED,
                            "Authentication verified.",
                        ))
                    },
                    EcommerceRouteReadService::<C>::access(),
                    RouteSources,
                    authentication_probed,
                )
                .await;
            match probed {
                Ok(()) => Ok(()),
                Err(PgTransactionError::Business(error)) if error.code == PROBED => Ok(()),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }
}

#[cfg(test)]
mod command_workspace_tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment-version", "3"),
        ] {
            headers.insert(name, value.parse().unwrap());
        }
        headers
    }

    #[test]
    fn command_preserves_rendered_selection_for_live_authorization() {
        let captured = CapturedHoldingMutation::capture(
            &headers(),
            Some("north".into()),
            Some("sales".into()),
        );
        let company = CompanyId::new("company-1").unwrap();
        let request = command_workspace(captured.resolve().unwrap(), &company).unwrap();
        assert!(request.mutation);
        assert_eq!(request.branch_slug.as_deref(), Some("north"));
        assert_eq!(request.department_slug.as_deref(), Some("sales"));
        let expected = request.expected.unwrap();
        assert_eq!(expected.assignment_id.as_str(), "grant-1");
        assert_eq!(expected.revision, 7);
        assert_eq!(expected.assignment_version, 3);
    }

    #[test]
    fn command_denies_missing_duplicate_and_cross_company_selections() {
        let company = CompanyId::new("company-2").unwrap();
        let capture = |headers: &HeaderMap| CapturedHoldingMutation::capture(headers, None, None);
        assert!(command_workspace(capture(&headers()).resolve().unwrap(), &company).is_err());
        let read = capture(&HeaderMap::new())
            .resolve_read(company.clone())
            .unwrap();
        assert!(command_workspace(read, &company).is_err());
        for name in headers().keys() {
            let mut partial = headers();
            let value = partial.remove(name).unwrap();
            assert!(capture(&partial).resolve().is_err());
            let mut duplicate = headers();
            duplicate.append(name.clone(), value);
            assert!(capture(&duplicate).resolve().is_err());
        }
    }
}
