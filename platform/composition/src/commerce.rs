//! Native Commerce order HTTP mount. Current Account/Holding authority remains
//! with the selected coordinator; owner ports supply quotation and sales-order
//! facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_commerce_server::public::order::PgCommerceOrders;
use erpx_commerce_server::public::order::{
    AuditEntry, CommerceFulfillmentRepository, CommerceOrderActor, CommerceOrderCommandRepository,
    CommerceOrderFuture, CommerceOrderSaveRepository, CommercePurchasePurpose, ConvertedReadback,
    OrderCommandReceipt, OutboxEntry, PurchaseCapabilityScope, ReceiptEntry, ReservationInput,
    SalesOrderLineRow, SalesOrderRow, SaveOrderCommand, SaveOrderInput, SaveOrderLinePlan,
    SaveOrderPlan, SaveOrderPriceList, SaveOrderProduct, SaveOrderWarehouse,
    SaveHandoffPreparation, SaveRequestFact,

    ServiceCompletionCommand, ServiceCompletionLineInput, TransitionCommand, TransitionPlan,
    fulfill_service_order, order_detail, save_order_outcome_native, transition_order_guarded,
};
use erpx_commerce_server::public::order_http::ServiceCompletionInput;
use erpx_commerce_server::public::order_http::{
    CommerceFulfillFacts, CommerceOrderHttpBackend, CommerceOrderHttpCommand,
    CommerceOrderHttpFuture, CommerceOrderHttpRequest, CommerceOrderHttpResponse,
    CommerceOrderHttpTarget, CommerceOrderReservationHttpRequest,
    CommercePurchaseReceiptHttpBackend, CommercePurchaseReceiptHttpRequest,
    CommercePurchaseReceiptHttpTarget, CommerceSalesDeliveryHttpBackend,
    CommerceSalesDeliveryHttpRequest,
};
use erpx_commerce_server::public::receipt::{
    CommerceReceipt, PgCommerceReceipt, ReceiptCommand,
    receive_purchase_order_with_goods_valuation,
};
use erpx_commerce_server::public::receipt_http::{
    CommerceReceiptHttpBackend, CommerceReceiptHttpFuture, CommerceReceiptHttpRequest,
    CommerceReceiptHttpResponse, CommerceReceiptHttpTarget,
};
use erpx_commerce_server::public::sales_delivery::{
    CommerceSalesDeliveryGoods, CommerceSalesDeliveryStock, PgCommerceSalesDelivery,
    PreparedSalesDelivery, SalesDeliveryCommand, SalesDeliveryJournalRequest,
    SalesDeliveryPlanAllocation, SalesDeliveryPlanLine, SalesDeliveryStockApplied,
    SalesDeliveryStockAppliedAllocation, SalesDeliveryStockAppliedLine, SalesDeliveryStockRequest,
    deliver_sales_order, sales_delivery_wire,
};
use erpx_commercial_server::public::{
    capability_decision::PgCapabilityDecisionReader,
    purchases::{
        CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader, PurchaseRequest,
        current_package_catalogue,
    },
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_inventory_server::public::stock_issue::{
    StockIssueAllocationInput, StockIssueAppliedReceipt, StockIssueInput, StockIssueLineInput,
    StockIssuePlan, StockIssueSource, apply_stock_issue, lock_stock_issue_sources,
    prepare_stock_issue, read_stock_issue_source, validate_stock_issue_plan,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, RecordId, TimestampMillis,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

/// Commerce repository wrapper that keeps the owner row adapter unchanged while
/// supplying the real Finance/Inventory cross-owner guard ports on the same
/// serializable connection.
pub(crate) struct ComposedCommerceOrders<'c> {
    inner: PgCommerceOrders<'c>,
    prepared_conversion:
        Option<erpx_finance_server::public::commerce_order_money::PreparedCommerceOrderMoney>,
    retained_conversion:
        Option<erpx_finance_server::public::commerce_order_money::RetainedCommerceOrderMoney>,
    retained_save:
        Option<erpx_finance_server::public::commerce_order_money::RetainedCommerceOrderMoney>,
    save_party: Option<
        erpx_finance_server::public::commerce_order_party_guard::CurrentCommerceOrderPartyGuard,
    >,
    save_price: Option<
        erpx_sales_server::public::commerce_order_price_guard::CurrentCommerceOrderPriceGuard,
    >,
    save_pricing: Option<
        erpx_sales_server::public::commerce_selected_pricing::CurrentCommerceSelectedPricing,
    >,
}

impl<'c> ComposedCommerceOrders<'c> {
    pub(crate) fn new(connection: &'c mut PgConnection) -> Self {
        Self {
            inner: PgCommerceOrders::new(connection),
            prepared_conversion: None,
            retained_conversion: None,
            retained_save: None,
            save_party: None,
            save_price: None,
            save_pricing: None,
        }
    }

    pub(crate) fn connection(&mut self) -> &mut PgConnection {
        self.inner.connection()
    }

    /// Same post-transition revalidation the Commerce HTTP transition
    /// performs after `transition_order_guarded` (commerce.rs transition).
    pub(crate) async fn require_retained_conversion(&mut self) -> Result<(), Error> {
        if let Some(effect) = self.retained_conversion.take() {
            sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                .execute(&mut *self.inner.connection())
                .await?;
            effect.require_current(self.inner.connection()).await?;
        }
        Ok(())
    }
}

impl CommerceOrderCommandRepository for ComposedCommerceOrders<'_> {
    type Error = Error;

    fn current_authority<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        write: bool,
        approve: bool,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        self.inner.current_authority(actor, write, approve, now)
    }

    fn lock_command<'a>(&'a mut self, key: &'a str) -> CommerceOrderFuture<'a, (), Self::Error> {
        self.inner.lock_command(key)
    }

    fn digest<'a>(&'a mut self, value: &'a str) -> CommerceOrderFuture<'a, String, Self::Error> {
        self.inner.digest(value)
    }

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> CommerceOrderFuture<'a, Option<OrderCommandReceipt>, Self::Error> {
        self.inner.receipt(key)
    }

    fn lock_order<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<SalesOrderRow>, Self::Error> {
        self.inner.lock_order(actor, id)
    }

    fn count_fulfillments<'a>(
        &'a mut self,
        order_id: &'a str,
    ) -> CommerceOrderFuture<'a, i64, Self::Error> {
        self.inner.count_fulfillments(order_id)
    }

    fn transition<'a>(
        &'a mut self,
        plan: &'a TransitionPlan,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        self.inner.transition(plan)
    }

    fn insert_converted_order<'a>(
        &'a mut self,
        plan: &'a TransitionPlan,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        self.inner.insert_converted_order(plan)
    }

    fn copy_converted_lines<'a>(
        &'a mut self,
        quote_id: &'a str,
        sales_id: &'a str,
    ) -> CommerceOrderFuture<'a, u64, Self::Error> {
        self.inner.copy_converted_lines(quote_id, sales_id)
    }

    fn converted_readback<'a>(
        &'a mut self,
        sales_id: &'a str,
        company: &'a CompanyId,
    ) -> CommerceOrderFuture<'a, Option<ConvertedReadback>, Self::Error> {
        self.inner.converted_readback(sales_id, company)
    }

    fn readback_order<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<SalesOrderRow>, Self::Error> {
        self.inner.readback_order(actor, id)
    }

    fn sales_order_credit_allows<'a>(
        &'a mut self,
        company: &'a CompanyId,
        party_id: &'a str,
        order_total_minor: i64,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        let connection = self.inner.connection();
        Box::pin(async move {
            erpx_finance_server::public::sales_order_credit::sales_order_credit_allows(
                connection,
                company,
                party_id,
                order_total_minor,
            )
            .await
        })
    }

    /// Company purchase gate for quote/sales-order work, mirroring the
    /// retained commerce adapter boundary. The reader runs on the caller's
    /// serializable unit so the grant decision and the owner write share one
    /// transaction; a missing grant fails with PACKAGE_REQUIRED.
    fn require_purchased_capability<'a>(
        &'a mut self,
        company: &'a CompanyId,
        scope: PurchaseCapabilityScope,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        let connection = self.inner.connection();
        let company = company.clone();
        Box::pin(async move {
            let catalogue = current_package_catalogue()?;
            let purpose = match scope.purpose {
                CommercePurchasePurpose::NewWork => CapabilityPurpose::NewWork,
                CommercePurchasePurpose::SettleExisting => CapabilityPurpose::SettleExisting,
                CommercePurchasePurpose::History => CapabilityPurpose::History,
            };
            PgCapabilityDecisionReader::new(company, connection, &catalogue)
                .require(
                    scope.capability,
                    purpose,
                    PackageEnforcementMode::Enforced,
                    now,
                )
                .await
                .map(|_| ())
        })
    }

    fn release_confirmed_sales_reservations<'a>(
        &'a mut self,
        company: &'a CompanyId,
        order_id: &'a str,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        let connection = self.inner.connection();
        Box::pin(async move {
            erpx_inventory_server::public::commerce_order_cancellation::release_confirmed_sales_order_reservations(
                connection,
                company,
                order_id,
            )
            .await
            .map(|_| ())
        })
    }

    fn prepare_converted_order_money<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        command: &'a TransitionCommand,
        order: &'a SalesOrderRow,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        Box::pin(async move {
            if self.prepared_conversion.is_some() || self.retained_conversion.is_some() {
                return Err(erpx_commerce_server::public::order::version_conflict().into());
            }
            let total = order
                .subtotal_minor
                .checked_add(order.tax_minor)
                .ok_or_else(erpx_commerce_server::public::order::version_conflict)?;
            let input =
                erpx_finance_server::public::commerce_order_money::CommerceOrderMoneyInput {
                    order_id: format!("order-{}", command.key.as_str()),
                    version: 1,
                    transaction_date: order.order_date.clone(),
                    currency: order.currency.clone(),
                    total,
                    lines: Vec::new(),
                };
            self.prepared_conversion = Some(
                erpx_finance_server::public::commerce_order_money::prepare_commerce_order_revision_money(
                    self.inner.connection(), &actor.company_id, &input, now,
                ).await?
            );
            Ok(())
        })
    }

    fn apply_converted_order_money<'a>(
        &'a mut self,
        sales_id: &'a str,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let prepared = self
                .prepared_conversion
                .take()
                .ok_or_else(erpx_commerce_server::public::order::version_conflict)?;
            if prepared.input().order_id != sales_id
                || prepared.input().version != 1
                || self.retained_conversion.is_some()
            {
                return Err(erpx_commerce_server::public::order::version_conflict().into());
            }
            let _ = now;
            self.retained_conversion = Some(prepared.apply(self.inner.connection()).await?);
            Ok(())
        })
    }

    fn insert_receipt<'a>(
        &'a mut self,
        entry: &'a ReceiptEntry<'a>,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        self.inner.insert_receipt(entry, now)
    }

    fn audit<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        entry: &'a AuditEntry<'a>,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        self.inner.audit(actor, entry, now)
    }

    fn outbox<'a>(
        &'a mut self,
        entry: &'a OutboxEntry<'a>,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        self.inner.outbox(entry, now)
    }
}

impl CommerceOrderSaveRepository for ComposedCommerceOrders<'_> {
    fn setup_currency<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> CommerceOrderFuture<'a, Option<String>, Self::Error> {
        self.inner.setup_currency(company)
    }

    fn next_quote_number<'a>(
        &'a mut self,
        company: &'a CompanyId,
        date: &'a str,
    ) -> CommerceOrderFuture<'a, String, Self::Error> {
        self.inner.next_quote_number(company, date)
    }

    fn save_warehouse<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<SaveOrderWarehouse>, Self::Error> {
        self.inner.save_warehouse(actor, id)
    }

    fn save_product<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<SaveOrderProduct>, Self::Error> {
        self.inner.save_product(company, id)
    }

    fn save_linked_request_id<'a>(
        &'a mut self,
        company: &'a CompanyId,
        order_id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<String>, Self::Error> {
        self.inner.save_linked_request_id(company, order_id)
    }

    fn save_request_fact<'a>(
        &'a mut self,
        company: &'a CompanyId,
        request_id: &'a str,
    ) -> CommerceOrderFuture<'a, Option<SaveRequestFact>, Self::Error> {
        self.inner.save_request_fact(company, request_id)
    }

    fn prepare_save_handoffs<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        command: &'a SaveOrderCommand,
        order_id: &'a str,
        editing: bool,
        effective_request: Option<&'a SaveRequestFact>,
        currency: &'a str,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, SaveHandoffPreparation, Self::Error> {
        self.inner.prepare_save_handoffs(
            actor,
            command,
            order_id,
            editing,
            effective_request,
            currency,
            now,
        )
    }

    fn apply_save_handoffs<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        command: &'a SaveOrderCommand,
        order_id: &'a str,
        preparation: &'a SaveHandoffPreparation,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        self.inner
            .apply_save_handoffs(actor, command, order_id, preparation, now)
    }

    fn save_party_valid<'a>(
        &'a mut self,
        company: &'a CompanyId,
        party_id: &'a str,
        kind: erpx_commerce_server::public::order::OrderKind,
        currency: &'a str,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        self.inner
            .save_party_valid(company, party_id, kind, currency)
    }

    fn save_price_list<'a>(
        &'a mut self,
        company: &'a CompanyId,
        party_id: &'a str,
        date: &'a str,
        selected: Option<&'a str>,
    ) -> CommerceOrderFuture<'a, Option<SaveOrderPriceList>, Self::Error> {
        self.inner
            .save_price_list(company, party_id, date, selected)
    }

    fn insert_order<'a>(
        &'a mut self,
        plan: &'a SaveOrderPlan,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        self.inner.insert_order(plan)
    }

    fn update_order<'a>(
        &'a mut self,
        plan: &'a SaveOrderPlan,
    ) -> CommerceOrderFuture<'a, bool, Self::Error> {
        self.inner.update_order(plan)
    }

    fn delete_order_lines<'a>(
        &'a mut self,
        order_id: &'a str,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        self.inner.delete_order_lines(order_id)
    }

    fn insert_order_line<'a>(
        &'a mut self,
        line: &'a SaveOrderLinePlan,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        self.inner.insert_order_line(line)
    }

    fn readback_lines<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        order_id: &'a str,
    ) -> CommerceOrderFuture<'a, Vec<SalesOrderLineRow>, Self::Error> {
        self.inner.readback_lines(actor, order_id)
    }

    fn save_order_money<'a>(
        &'a mut self,
        actor: &'a CommerceOrderActor,
        command: &'a SaveOrderCommand,
        plan: &'a SaveOrderPlan,
        now: TimestampMillis,
    ) -> CommerceOrderFuture<'a, (), Self::Error> {
        Box::pin(async move {
            erpx_finance_server::public::commerce_order_money::lock_commerce_order_money_sources(
                self.inner.connection(),
            )
            .await?;
            erpx_finance_server::public::commerce_order_party_guard::lock_commerce_order_party_source(
                self.inner.connection(),
            )
            .await?;
            // Absence itself is a retained observation, so the Sales pricing
            // fence is required even when no list was selected.
            erpx_sales_server::public::commerce_selected_pricing::lock_commerce_selected_pricing(
                self.inner.connection(),
            )
            .await?;
            let input = erpx_finance_server::public::commerce_order_money::CommerceOrderMoneyInput {
                order_id: plan.id.clone(),
                version: plan.version,
                transaction_date: plan.order_date.clone(),
                currency: plan.currency.clone(),
                total: plan
                    .subtotal_minor
                    .checked_add(plan.tax_minor)
                    .ok_or_else(erpx_commerce_server::public::order::version_conflict)?,
                lines: plan
                    .lines
                    .iter()
                    .map(|line| {
                        erpx_finance_server::public::commerce_order_money::CommerceOrderMoneyLine {
                            id: line.id.clone(),
                            unit_price: line.price_minor,
                            subtotal: line.subtotal_minor,
                            tax: line.tax_minor,
                        }
                    })
                    .collect(),
            };
            self.retained_save = Some(
                erpx_finance_server::public::commerce_order_money::snapshot_commerce_order_revision_retained(
                    self.inner.connection(),
                    &actor.company_id,
                    &input,
                    now,
                )
                .await?,
            );
            let kind = if plan.kind == "purchase" {
                erpx_finance_server::public::commerce_order_party_guard::CommerceOrderPartyKind::Supplier
            } else {
                erpx_finance_server::public::commerce_order_party_guard::CommerceOrderPartyKind::Customer
            };
            let guard =
                erpx_finance_server::public::commerce_order_party_guard::observe_commerce_order_party_guard(
                    self.inner.connection(),
                    &actor.company_id,
                    &plan.party_id,
                    kind,
                    &plan.currency,
                )
                .await?;
            if !guard.matched() {
                return Err(erpx_commerce_server::public::order::version_conflict().into());
            }
            self.save_party = Some(guard);
            let pricing =
                erpx_sales_server::public::commerce_selected_pricing::inspect_commerce_selected_pricing(
                    self.inner.connection(),
                    &actor.company_id,
                    &plan.party_id,
                    &plan.order_date,
                    &plan.currency,
                    command.input.price_list_id.as_deref(),
                )
                .await?;
            if let Some(list_id) = plan.price_list_id.as_deref() {
                let version = plan
                    .price_list_version
                    .ok_or_else(erpx_commerce_server::public::order::version_conflict)?;
                let selected_id = pricing
                    .value()
                    .and_then(|value| value.list.get("id"))
                    .and_then(serde_json::Value::as_str);
                let selected_version = pricing
                    .value()
                    .and_then(|value| value.list.get("version"))
                    .and_then(serde_json::Value::as_i64);
                if selected_id != Some(list_id) || selected_version != Some(version) {
                    return Err(erpx_commerce_server::public::order::version_conflict().into());
                }
                let selected = pricing
                    .value()
                    .ok_or_else(erpx_commerce_server::public::order::version_conflict)?;
                let maximum = selected
                    .list
                    .get("max_auto_discount_bps")
                    .and_then(serde_json::Value::as_i64)
                    .ok_or_else(erpx_commerce_server::public::order::version_conflict)?;
                for line in &plan.lines {
                    let item = selected
                        .items
                        .iter()
                        .find(|item| {
                            item.get("product_id").and_then(serde_json::Value::as_str)
                                == Some(line.product_id.as_str())
                        })
                        .ok_or_else(erpx_commerce_server::public::order::version_conflict)?;
                    if item.get("price_minor").and_then(serde_json::Value::as_i64)
                        != Some(line.list_price_minor)
                        || item.get("tax_bps").and_then(serde_json::Value::as_i64)
                            != Some(line.tax_bps)
                    {
                        return Err(erpx_commerce_server::public::order::version_conflict().into());
                    }
                }
                if i64::from(plan.lines.iter().any(|line| line.discount_bps > maximum))
                    != plan.discount_approval_required
                {
                    return Err(erpx_commerce_server::public::order::version_conflict().into());
                }
                let price_guard =
                    erpx_sales_server::public::commerce_order_price_guard::observe_commerce_order_price_guard(
                        self.inner.connection(),
                        &actor.company_id,
                        list_id,
                        version,
                        &plan.order_date,
                    )
                    .await?;
                if !price_guard.matched() {
                    return Err(erpx_commerce_server::public::order::version_conflict().into());
                }
                self.save_price = Some(price_guard);
            } else if pricing.value().is_some() || plan.price_list_version.is_some() {
                return Err(erpx_commerce_server::public::order::version_conflict().into());
            }
            self.save_pricing = Some(pricing);
            Ok(())
        })
    }

    fn require_save_money<'a>(&'a mut self) -> CommerceOrderFuture<'a, (), Self::Error> {
        Box::pin(async move {
            let missing = || {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "COMMERCE_SAVE_MONEY_REQUIRED",
                    "The Finance order Money source is unavailable.",
                )
            };
            let retained = self.retained_save.take().ok_or_else(missing)?;
            let party = self.save_party.take().ok_or_else(missing)?;
            retained.require_current(self.inner.connection()).await?;
            party.require_current(self.inner.connection()).await?;
            if let Some(price) = self.save_price.take() {
                price.require_current(self.inner.connection()).await?;
            }
            let pricing = self.save_pricing.take().ok_or_else(missing)?;
            pricing.require_current(self.inner.connection()).await?;
            Ok(())
        })
    }
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMMERCE_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_UNAVAILABLE",
        "The Commerce workspace is unavailable.",
    )
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_REQUEST_INVALID",
        "The Commerce request is invalid.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct CommerceSources {
    money: bool,
}

impl HoldingWorkSourcePreparation for CommerceSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            if self.money {
                erpx_finance_server::public::commerce_order_money::lock_commerce_order_money_sources(connection).await?;
            }
            Ok(())
        })
    }
}

#[derive(Clone, Copy)]
struct CommerceSaveSources;
impl HoldingWorkSourcePreparation for CommerceSaveSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::commerce_order_money::lock_commerce_order_money_sources_before_snapshot(&mut *connection).await?;
            erpx_finance_server::public::commerce_order_party_guard::lock_commerce_order_party_source(&mut *connection).await?;
            erpx_sales_server::public::commerce_selected_pricing::lock_commerce_selected_pricing(
                &mut *connection,
            )
            .await?;
            erpx_finance_server::public::commerce_order_money::attest_commerce_order_money_sources(
                connection,
            )
            .await
        })
    }
}

#[derive(Clone)]
pub struct CommerceConfiguration {
    holding: HoldingId,
    companies: Vec<CompanyId>,
}

impl CommerceConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self {
            holding,
            companies: vec![company],
        }
    }

    pub fn for_companies(
        holding: HoldingId,
        companies: Vec<CompanyId>,
    ) -> Result<Self, BusinessError> {
        if companies.is_empty()
            || companies
                .iter()
                .enumerate()
                .any(|(i, c)| companies[..i].contains(c))
        {
            return Err(scope());
        }
        Ok(Self { holding, companies })
    }
}

pub(crate) fn commerce_actor(current: &AuthorizedWorkContext) -> Result<CommerceOrderActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(CommerceOrderActor {
        user_id: current.user_id().clone(),
        person_user_ids: current.command_iam_metadata().person_user_ids.clone(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.clone(),
        role: Some(assignment.role.clone()),
        authority_revision: Some(selected.revision()),
        assignment_version: Some(assignment.version),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    })
}

fn context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "companyId": workspace.company_id.as_str(),
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "branchSlug": workspace.branch_slug,
        "departmentSlug": workspace.department_slug,
        "assignmentId": assignment.id.as_str(),
        "assignmentVersion": assignment.version,
        "revision": selected.revision(),
        "role": assignment.role,
        "assignmentScopeKind": match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

pub struct CommerceService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: CommerceConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> CommerceService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: CommerceConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "commerce.read".into(),
            module: Some("sales".into()),
            destination: "commerce".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
        mutation: bool,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let companies = self.configuration.companies.clone();
        move || {
            let request = input()?;
            if !companies.contains(&request.company_id) || request.mutation != mutation {
                return Err(scope());
            }
            Ok(request)
        }
    }

    pub async fn detail<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        order_id: String,
    ) -> Result<CommerceOrderHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, false),
                Self::access(),
                CommerceSources { money: false },
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let order_id = order_id.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = commerce_actor(current)?;
                        let mut repository = PgCommerceOrders::new(connection);
                        let now = clock.now();
                        let data = order_detail(&actor, &order_id, &mut repository, now).await?;
                        Ok(CommerceOrderHttpResponse {
                            data: data.to_wire(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Routing-only kind/state read for fulfill dispatch [C-3: READ pair —
    /// input(false) here, resolve_rendered_read() in the backend arm].
    /// Writes nothing; each branch backend re-validates under its own lock.
    /// Missing order returns not_found() (404 NOT_FOUND); order_http maps
    /// NotFound to the 503 TS unavailable code.
    pub async fn fulfill_facts<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        order_id: String,
    ) -> Result<CommerceFulfillFacts, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, false),
                Self::access(),
                CommerceSources { money: false },
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let order_id = order_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = commerce_actor(current)?;
                        let row = sqlx::query_as::<_, (String, String)>(
                            "SELECT kind, state FROM commerce_orders \
                             WHERE id=$1 AND company_id=$2",
                        )
                        .bind(&order_id)
                        .bind(actor.company_id.as_str())
                        .fetch_optional(connection)
                        .await?;
                        let (kind, state) =
                            row.ok_or_else(|| PgTransactionError::Business(not_found()))?;
                        Ok(CommerceFulfillFacts { kind, state })
                    })
                },
            )
            .await
    }

    async fn pending_quotation_count<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<i64, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, false),
                Self::access(),
                CommerceSources { money: false },
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.sales")?;
                        current.require_permission("commerce.approve")?;
                        let actor = commerce_actor(current)?;
                        let now = clock.now();
                        let catalogue = current_package_catalogue()?;
                        PgCapabilityDecisionReader::new(actor.company_id.clone(), connection, &catalogue)
                            .require("sales.quotes", CapabilityPurpose::NewWork, PackageEnforcementMode::Enforced, now)
                            .await?;
                        PgCommerceOrders::new(connection).pending_quotation_count(&actor, now).await
                    })
                },
            )
            .await
    }

    async fn editor_options<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<CommerceOrderHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, false),
                Self::access(),
                CommerceSources { money: false },
                move |connection, current| {
                    let holding = holding.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.sales")?;
                        let actor = commerce_actor(current)?;
                        let branch = actor.branch_id.as_ref().map(|value| value.as_str());
                        let data: Option<Value> = sqlx::query_scalar(
                            "SELECT jsonb_build_object(
                              'currency', d.currency,
                              'parties', COALESCE((SELECT jsonb_agg(p) FROM (
                                SELECT id,name,kind,status,currency FROM finance_parties
                                WHERE company_id=$1 AND currency=d.currency AND kind='customer'
                                  AND status='active' AND person_id IS NULL ORDER BY name,id LIMIT 250
                              ) p), '[]'::jsonb),
                              'products', COALESCE((SELECT jsonb_agg(p) FROM (
                                SELECT id,sku,name,status,item_type,price_minor,tax_bps FROM commerce_products
                                WHERE company_id=$1 AND status='active' ORDER BY sku,id LIMIT 250
                              ) p), '[]'::jsonb),
                              'warehouses', COALESCE((SELECT jsonb_agg(w) FROM (
                                SELECT id,name,status FROM commerce_warehouses
                                WHERE company_id=$1 AND status='active' AND ($2::text IS NULL OR branch_id=$2)
                                ORDER BY name,id LIMIT 250
                              ) w), '[]'::jsonb),
                              'nodes', '[]'::jsonb,
                              'priceLists', COALESCE((SELECT jsonb_agg(l) FROM (
                                SELECT id,name,customer_id,valid_from,valid_until FROM sales_price_lists
                                WHERE company_id=$1 AND status='active'
                                ORDER BY customer_id NULLS LAST,name,id LIMIT 250
                              ) l), '[]'::jsonb),
                              'priceListItems', COALESCE((SELECT jsonb_agg(i) FROM (
                                SELECT i.price_list_id,i.product_id,i.price_minor,i.tax_bps
                                FROM sales_price_list_items i JOIN sales_price_lists l ON l.id=i.price_list_id
                                WHERE l.company_id=$1 AND l.status='active'
                                ORDER BY i.price_list_id,i.ordinal LIMIT 2000
                              ) i), '[]'::jsonb)
                            ) FROM finance_sales_defaults d
                            JOIN finance_charts c ON c.id=d.chart_id AND c.company_id=$1 AND c.status='active'
                            WHERE d.company_id=$1 AND d.status='approved'
                            ORDER BY d.created_at DESC,d.id LIMIT 1",
                        )
                        .bind(actor.company_id.as_str())
                        .bind(branch)
                        .fetch_optional(connection)
                        .await?;
                        let data = data.ok_or_else(|| BusinessError::new(
                            FailureKind::Conflict,
                            "COMMERCE_SETUP_REQUIRED",
                            "Prepare and independently approve service Sales posting defaults.",
                        ))?;
                        Ok(CommerceOrderHttpResponse { data, context: context(current) })
                    })
                },
            )
            .await
    }

    pub async fn transition<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        order_id: String,
        idempotency_key: String,
        action: erpx_commerce_server::public::order::OrderAction,
        expected_version: i64,
        reason: Option<String>,
    ) -> Result<CommerceOrderHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, true),
                Self::access(),
                CommerceSources { money: false },
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let order_id = order_id.clone();
                    let idempotency_key = idempotency_key.clone();
                    let action = action;
                    let expected_version = expected_version;
                    let reason = reason.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = commerce_actor(current)?;
                        let order_record =
                            RecordId::new(&order_id).map_err(|_| request_invalid())?;
                        let command_key =
                            CommandKey::new(&idempotency_key).map_err(|_| request_invalid())?;
                        let command = TransitionCommand {
                            key: command_key,
                            order_id: order_record,
                            action,
                            expected_version,
                            reason,
                        };
                        let mut repository = ComposedCommerceOrders::new(connection);
                        let now = clock.now();
                        let receipt =
                            transition_order_guarded(&actor, &command, &mut repository, now)
                                .await?;
                        if let Some(effect) = repository.retained_conversion.take() {
                            sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                                .execute(&mut *repository.inner.connection())
                                .await?;
                            effect
                                .require_current(repository.inner.connection())
                                .await?;
                        }
                        Ok(CommerceOrderHttpResponse {
                            data: receipt.to_wire(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Native stock reservation (`commerce.stock.reserve`): TS
    /// `allowed(actor, 'stock')` is `inventory.prepare`, required here in
    /// the same unit as the owner reservation service.
    pub async fn change_reservation<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        order_id: String,
        idempotency_key: String,
        reservation: ReservationInput,
    ) -> Result<CommerceOrderHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, true),
                Self::access(),
                CommerceSources { money: false },
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let order_id = order_id.clone();
                    let idempotency_key = idempotency_key.clone();
                    let reservation = reservation.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("inventory.prepare")?;
                        let actor = commerce_actor(current)?;
                        let command_key =
                            CommandKey::new(&idempotency_key).map_err(|_| request_invalid())?;
                        let now = clock.now().get();
                        let data = erpx_commerce_server::public::order_reservation::change_order_reservation(
                            &mut *connection,
                            actor.company_id.as_str(),
                            actor.branch_id.as_ref().map(|value| value.as_str()),
                            actor.department_id.as_ref().map(|value| value.as_str()),
                            actor.user_id.as_str(),
                            &order_id,
                            &reservation,
                            command_key.as_str(),
                            now,
                        )
                        .await?;
                        Ok(CommerceOrderHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn fulfill<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        order_id: String,
        idempotency_key: String,
        completion: ServiceCompletionInput,
    ) -> Result<CommerceOrderHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, true),
                Self::access(),
                CommerceSources { money: true },
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let order_id = order_id.clone();
                    let idempotency_key = idempotency_key.clone();
                    let completion = completion.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = commerce_actor(current)?;
                        let order_record = RecordId::new(&order_id).map_err(|_| request_invalid())?;
                        let command_key =
                            CommandKey::new(&idempotency_key).map_err(|_| request_invalid())?;
                        let date = completion.date.clone();
                        let command = ServiceCompletionCommand {
                            key: command_key,
                            order_id: order_record,
                            date: completion.date,
                            evidence_note: completion.evidence_note,
                            expected_version: completion.expected_version,
                            lines: completion
                                .lines
                                .into_iter()
                                .map(|line| ServiceCompletionLineInput {
                                    line_id: line.line_id,
                                    quantity: line.quantity,
                                })
                                .collect(),
                        };
                        let now = clock.now();
                        let mut repository = PgCommerceOrders::new(connection);
                        let outcome =
                            fulfill_service_order(&actor, &command, &mut repository, now).await?;
                        if outcome.created {
                            let money_lines = repository
                                .fulfillment_money_lines(&outcome.receipt.fulfillment_id)
                                .await?;
                            let currency = repository
                                .order_currency(&order_id)
                                .await?
                                .ok_or_else(not_found)?;
                            drop(repository);
                            let money = money_lines
                                .into_iter()
                                .map(|(id, subtotal, tax)| {
                                    erpx_finance_server::public::commerce_order_money::CommerceFulfillmentMoneyLine {
                                        id,
                                        subtotal,
                                        tax,
                                    }
                                })
                                .collect::<Vec<_>>();
                            erpx_finance_server::public::commerce_order_money::snapshot_commerce_fulfillment_money(
                                connection,
                                &actor.company_id,
                                &date,
                                &currency,
                                &money,
                                now,
                            )
                            .await?;
                        }
                        Ok(CommerceOrderHttpResponse {
                            data: outcome.receipt.to_wire(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Native sales goods/mixed delivery. Inventory supplies the stock-issue
    /// plan/apply seam and Finance the delivery goods journal on the same
    /// caller-owned serializable unit as the Commerce order/fulfillment rows.
    #[allow(clippy::too_many_arguments)]
    pub async fn deliver<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        order_id: String,
        idempotency_key: String,
        command: SalesDeliveryCommand,
    ) -> Result<CommerceOrderHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, true),
                Self::access(),
                CommerceSources { money: true },
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let order_id = order_id.clone();
                    let idempotency_key = idempotency_key.clone();
                    let command = command.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        if command.order_id.as_str() != order_id
                            || command.key.as_str() != idempotency_key
                        {
                            return Err(request_invalid().into());
                        }
                        let actor = commerce_actor(current)?;
                        let now = clock.now();
                        let mut repository = PgCommerceSalesDelivery::new();
                        let mut stock = ComposedStockIssue;
                        let mut goods = ComposedGoodsValuation::new(clock.clone());
                        let receipt = deliver_sales_order(
                            &actor,
                            &command,
                            &mut repository,
                            &mut stock,
                            &mut goods,
                            connection,
                            now,
                        )
                        .await?;
                        Ok(CommerceOrderHttpResponse {
                            data: sales_delivery_wire(&receipt),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    /// Shared purchase-receipt unit for the standalone receipt route and the
    /// folded fulfill branch. Returns (receipt, rendered context); callers
    /// own wire mapping so the standalone shape stays byte-identical.
    async fn receive_goods_unit<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: ReceiptCommand,
    ) -> Result<(CommerceReceipt, Value), Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, true),
                Self::access(),
                CommerceSources { money: true },
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let clock = clock.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies
                                .contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        let actor = commerce_actor(current)?;
                        let now = clock.now();
                        let mut repository = PgCommerceReceipt;
                        let mut stock = erpx_inventory_server::public::commerce_receipt::InventoryStockReceipt::production();
                        let mut goods = ComposedGoodsValuation::new(clock.clone());
                        let receipt = receive_purchase_order_with_goods_valuation(
                            &actor,
                            &command,
                            &mut repository,
                            &mut stock,
                            &mut goods,
                            connection,
                            now,
                        )
                        .await?;
                        Ok((receipt, context(current)))
                    })
                },
            )
            .await
    }

    pub async fn receive_goods<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: ReceiptCommand,
    ) -> Result<CommerceReceiptHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let (receipt, rendered) =
            self.receive_goods_unit(host, proof, input, command).await?;
        let data = receipt
            .to_result_json()
            .map_err(PgTransactionError::Business)
            .and_then(|json| {
                serde_json::from_str::<Value>(&json)
                    .map_err(|_| PgTransactionError::Business(unavailable()))
            })?;
        Ok(CommerceReceiptHttpResponse {
            data,
            context: rendered,
        })
    }

    /// Folded fulfill purchase branch [WRITE pair: input(true) in the unit,
    /// resolve() in the backend arm]. Exact-4 wire for
    /// valid_fulfillment_receipt; standalone route keeps {orderId,...}.
    pub async fn receive_purchase_fulfill<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        command: ReceiptCommand,
    ) -> Result<CommerceOrderHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let (receipt, rendered) =
            self.receive_goods_unit(host, proof, input, command).await?;
        Ok(CommerceOrderHttpResponse {
            data: serde_json::json!({
                "id": receipt.order_id,
                "fulfillmentId": receipt.fulfillment_id,
                "version": receipt.version,
                "state": receipt.state,
            }),
            context: rendered,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn save<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        order_id: Option<String>,
        idempotency_key: String,
        save_input: SaveOrderInput,
    ) -> Result<CommerceOrderHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let companies = self.configuration.companies.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, true),
                Self::access(),
                CommerceSources { money: false },
                move |connection, current| {
                    let holding = holding.clone();
                    let companies = companies.clone();
                    let order_id = order_id.clone();
                    let idempotency_key = idempotency_key.clone();
                    let save_input = save_input.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || !companies.contains(&current.selection().workspace().company_id)
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("commerce.read")?;
                        let actor = commerce_actor(current)?;
                        let order_record = order_id
                            .as_deref()
                            .map(RecordId::new)
                            .transpose()
                            .map_err(|_| request_invalid())?;
                        let command_key =
                            CommandKey::new(&idempotency_key).map_err(|_| request_invalid())?;
                        let command = SaveOrderCommand {
                            key: command_key,
                            order_id: order_record,
                            input: save_input,
                        };
                        let now = clock.now();
                        let mut repository = ComposedCommerceOrders::new(connection);
                        let outcome =
                            save_order_outcome_native(&actor, &command, &mut repository, now)
                                .await?;
                        if outcome.plan.is_some() {
                            sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                                .execute(&mut *repository.inner.connection())
                                .await?;
                            repository.require_save_money().await?;
                        }
                        Ok(CommerceOrderHttpResponse {
                            data: outcome.receipt.to_wire(),
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

/// Inventory stock-issue seam for the native sales delivery. It binds the
/// Commerce request onto the Inventory public stock-issue port and returns the
/// exact per-line applied facts, all on the caller's serializable unit. It never
/// commits, retries or opens a second connection.
struct ComposedStockIssue;

impl CommerceSalesDeliveryStock for ComposedStockIssue {
    type Source = StockIssueSource;
    type Plan = StockIssuePlan;
    type Applied = StockIssueAppliedReceipt;

    fn lock<'a>(&'a mut self, c: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { lock_stock_issue_sources(c).await })
    }

    fn read<'a>(
        &'a mut self,
        c: &'a mut PgConnection,
        company: &'a str,
        branch: Option<&'a str>,
        department: Option<&'a str>,
        order_id: &'a str,
    ) -> PgWorkFuture<'a, Self::Source, BusinessError> {
        Box::pin(
            async move { read_stock_issue_source(c, company, branch, department, order_id).await },
        )
    }

    fn prepare<'a>(
        &'a mut self,
        _c: &'a mut PgConnection,
        source: &'a Self::Source,
        request: &'a SalesDeliveryStockRequest,
    ) -> PgWorkFuture<'a, PreparedSalesDelivery<Self::Plan>, BusinessError> {
        Box::pin(async move {
            let input = StockIssueInput {
                expected_order_version: request.expected_order_version,
                date: request.date.clone(),
                lines: request
                    .lines
                    .iter()
                    .map(|line| StockIssueLineInput {
                        line_id: line.line_id.clone(),
                        quantity_milli: line.quantity_milli,
                        allocations: line
                            .allocations
                            .iter()
                            .map(|allocation| StockIssueAllocationInput {
                                lot_id: allocation.lot_id.clone(),
                                quantity_milli: allocation.quantity_milli,
                            })
                            .collect(),
                    })
                    .collect(),
            };
            let plan = prepare_stock_issue(source, &input)?;
            let lines = plan
                .lines
                .iter()
                .map(|line| SalesDeliveryPlanLine {
                    line_id: line.line_id.clone(),
                    product_id: line.product_id.clone(),
                    tracking_mode: line.tracking_mode.clone(),
                    ordered_milli: line.ordered_milli,
                    quantity_milli: line.quantity_milli,
                    stock_value_minor: line.stock_value_minor,
                    expected_fulfilled_milli: line.expected_fulfilled_milli,
                    stock_version: line.expected_stock_version,
                    allocations: line
                        .allocations
                        .iter()
                        .map(|allocation| SalesDeliveryPlanAllocation {
                            lot_id: allocation.lot_id.clone(),
                            lot_code: allocation.lot_code.clone(),
                            serial_number: allocation.serial_number.clone(),
                            quantity_milli: allocation.quantity_milli,
                            value_minor: allocation.value_minor,
                        })
                        .collect(),
                })
                .collect();
            Ok(PreparedSalesDelivery {
                order_version: plan.order_version,
                warehouse_id: plan.warehouse_id.clone(),
                branch_id: plan.branch_id.clone(),
                total_value_minor: plan.total_value_minor,
                plan,
                lines,
            })
        })
    }

    fn apply<'a>(
        &'a mut self,
        c: &'a mut PgConnection,
        plan: &'a Self::Plan,
        fulfillment_id: &'a str,
        command_key: &'a str,
        actor: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, Self::Applied, BusinessError> {
        Box::pin(async move {
            apply_stock_issue(c, plan, fulfillment_id, command_key, actor, now).await
        })
    }

    fn applied_facts(&self, applied: &Self::Applied) -> SalesDeliveryStockApplied {
        SalesDeliveryStockApplied {
            fulfillment_id: applied.fulfillment_id.clone(),
            replayed: applied.replayed,
            lines: applied
                .lines
                .iter()
                .map(|line| SalesDeliveryStockAppliedLine {
                    line_id: line.line_id.clone(),
                    stock_version: line.stock_version,
                    quantity_milli: line.quantity_milli,
                    value_minor: line.value_minor,
                    allocations: line
                        .allocations
                        .iter()
                        .map(|allocation| SalesDeliveryStockAppliedAllocation {
                            lot_id: allocation.lot_id.clone(),
                            quantity_milli: allocation.quantity_milli,
                            value_minor: allocation.value_minor,
                            balance_version: allocation.balance_version,
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    fn require_applied<'a>(
        &'a mut self,
        c: &'a mut PgConnection,
        plan: &'a Self::Plan,
        applied: &'a Self::Applied,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            validate_stock_issue_plan(plan)?;
            if applied.fulfillment_id.is_empty() || applied.replayed {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "STOCK_DELIVERY_EVIDENCE_INVALID",
                    "The Inventory delivery evidence is unavailable.",
                )
                .into());
            }
            for line in &applied.lines {
                let row: Option<(i64, i64)> = sqlx::query_as(
                    "SELECT quantity_milli,value_minor FROM commerce_stock_moves \
                     WHERE id=$1 AND fulfillment_id=$2",
                )
                .bind(&line.stock_move_id)
                .bind(&applied.fulfillment_id)
                .fetch_optional(&mut *c)
                .await?;
                if row != Some((-line.quantity_milli, -line.value_minor)) {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "STOCK_DELIVERY_EVIDENCE_INVALID",
                        "The Inventory delivery evidence changed.",
                    )
                    .into());
                }
            }
            Ok(())
        })
    }
}

/// Finance goods-valuation port for the native purchase receipt. The
/// implementation resolves the Company chart/quote, values document amounts and
/// posts the draft goods journal on the caller's serializable unit. It never
/// commits, retries or writes Commerce/Inventory rows.
struct ComposedGoodsValuation<C> {
    clock: Arc<C>,
    resolved: Option<erpx_finance_server::public::commerce_goods_journal::CommerceGoodsValuation>,
}

impl<C> ComposedGoodsValuation<C> {
    fn new(clock: Arc<C>) -> Self {
        Self {
            clock,
            resolved: None,
        }
    }
}

fn finance_actor_from(
    user_id: &str,
    holding_id: &str,
    company_id: &str,
    assignment_id: &str,
) -> Result<erpx_finance_server::public::FinanceActor, BusinessError> {
    Ok(erpx_finance_server::public::FinanceActor {
        user_id: erpx_platform_shared_server::public::UserId::new(user_id)
            .map_err(|_| goods_finance_unavailable())?,
        holding_id: HoldingId::new(holding_id).map_err(|_| goods_finance_unavailable())?,
        company_id: CompanyId::new(company_id).map_err(|_| goods_finance_unavailable())?,
        assignment_id: erpx_platform_shared_server::public::AssignmentId::new(assignment_id)
            .map_err(|_| goods_finance_unavailable())?,
    })
}

fn goods_finance_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GOODS_FINANCE_VALUATION_REQUIRED",
        "The Finance goods valuation is unavailable.",
    )
}

impl<C: Clock + Send + Sync + 'static>
    erpx_commerce_server::public::receipt::CommerceReceiptGoodsValuation
    for ComposedGoodsValuation<C>
{
    fn lock<'a>(&'a mut self, _c: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }

    fn resolve<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        request: &'a erpx_commerce_server::public::receipt::GoodsValuationRequest,
    ) -> PgWorkFuture<'a, erpx_commerce_server::public::receipt::GoodsValuation, BusinessError>
    {
        Box::pin(async move {
            let actor = finance_actor_from(
                &request.user_id,
                &request.holding_id,
                &request.company_id,
                &request.assignment_id,
            )
            .map_err(PgTransactionError::Business)?;
            let resolved = erpx_finance_server::public::commerce_goods_journal::resolve_commerce_goods_valuation(
                connection,
                &erpx_finance_server::public::commerce_goods_journal::CommerceGoodsValuationRequest {
                    actor,
                    chart_id: request.chart_id.clone(),
                    business_date: request.business_date.clone(),
                    document_currency: request.document_currency.clone(),
                },
            )
            .await?;
            let valuation = erpx_commerce_server::public::receipt::GoodsValuation {
                stock_currency: resolved.stock_currency().to_owned(),
                fx_rate_micros: resolved.fx_rate_micros(),
                source_rate_id: resolved.fx().source_rate_id.clone(),
                target_rate_id: resolved.fx().target_rate_id.clone(),
                used_latest_fallback: resolved.fx().used_latest_fallback,
            };
            self.resolved = Some(resolved);
            Ok(valuation)
        })
    }

    fn stock_value(
        &self,
        valuation: &erpx_commerce_server::public::receipt::GoodsValuation,
        document_minor: i64,
    ) -> Result<i64, BusinessError> {
        let resolved = self
            .resolved
            .as_ref()
            .filter(|resolved| {
                resolved.stock_currency() == valuation.stock_currency
                    && resolved.fx_rate_micros() == valuation.fx_rate_micros
            })
            .ok_or_else(goods_finance_unavailable)?;
        resolved.stock_value_minor(document_minor).map_err(business)
    }

    fn post<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        request: &'a erpx_commerce_server::public::receipt::GoodsJournalRequest,
        valuation: &'a erpx_commerce_server::public::receipt::GoodsValuation,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(async move {
            if self.resolved.as_ref().is_none_or(|resolved| {
                resolved.stock_currency() != valuation.stock_currency
                    || resolved.fx_rate_micros() != valuation.fx_rate_micros
            }) {
                return Err(PgTransactionError::Business(goods_finance_unavailable()));
            }
            let posting = erpx_finance_server::public::commerce_goods_journal::CommerceGoodsJournalPosting {
                journal_id: request.journal_id.clone(),
                actor: finance_actor_from(
                    &request.user_id,
                    &request.holding_id,
                    &request.company_id,
                    &request.assignment_id,
                )
                .map_err(PgTransactionError::Business)?,
                chart_id: request.chart_id.clone(),
                business_date: request.business_date.clone(),
                fulfillment_id: request.fulfillment_id.clone(),
                memo: request.memo.clone(),
                inventory_account_id: request.inventory_account_id.clone(),
                kind: erpx_finance_server::public::commerce_goods_journal::CommerceGoodsKind::Receipt {
                    clearing_account_id: request.clearing_account_id.clone(),
                },
                document_currency: request.document_currency.clone(),
                document_subtotal_minor: request.document_subtotal_minor,
                stock_value_minor: request.stock_value_minor,
                fx_rate_micros: Some(request.fx_rate_micros),
            };
            let journal_id =
                erpx_finance_server::public::commerce_goods_journal::post_commerce_goods_journal(
                    connection,
                    self.clock.as_ref(),
                    &posting,
                )
                .await?;
            Ok(journal_id)
        })
    }
}

/// Finance goods-journal seam for the native sales goods/mixed delivery. It
/// resolves and posts on the caller's serializable unit and never writes
/// Commerce/Inventory rows.
impl<C: Clock + Send + Sync + 'static> CommerceSalesDeliveryGoods for ComposedGoodsValuation<C> {
    fn lock<'a>(&'a mut self, _c: &'a mut PgConnection) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }

    fn resolve<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        request: &'a erpx_commerce_server::public::receipt::GoodsValuationRequest,
    ) -> PgWorkFuture<'a, erpx_commerce_server::public::receipt::GoodsValuation, BusinessError>
    {
        Box::pin(async move {
            let actor = finance_actor_from(
                &request.user_id,
                &request.holding_id,
                &request.company_id,
                &request.assignment_id,
            )
            .map_err(PgTransactionError::Business)?;
            let resolved = erpx_finance_server::public::commerce_goods_journal::resolve_commerce_goods_valuation(
                connection,
                &erpx_finance_server::public::commerce_goods_journal::CommerceGoodsValuationRequest {
                    actor,
                    chart_id: request.chart_id.clone(),
                    business_date: request.business_date.clone(),
                    document_currency: request.document_currency.clone(),
                },
            )
            .await?;
            let valuation = erpx_commerce_server::public::receipt::GoodsValuation {
                stock_currency: resolved.stock_currency().to_owned(),
                fx_rate_micros: resolved.fx_rate_micros(),
                source_rate_id: resolved.fx().source_rate_id.clone(),
                target_rate_id: resolved.fx().target_rate_id.clone(),
                used_latest_fallback: resolved.fx().used_latest_fallback,
            };
            self.resolved = Some(resolved);
            Ok(valuation)
        })
    }

    fn post<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        request: &'a SalesDeliveryJournalRequest,
        valuation: &'a erpx_commerce_server::public::receipt::GoodsValuation,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(async move {
            if self.resolved.as_ref().is_none_or(|resolved| {
                resolved.stock_currency() != valuation.stock_currency
                    || resolved.fx_rate_micros() != valuation.fx_rate_micros
            }) {
                return Err(PgTransactionError::Business(goods_finance_unavailable()));
            }
            let posting = erpx_finance_server::public::commerce_goods_journal::CommerceGoodsJournalPosting {
                journal_id: request.journal_id.clone(),
                actor: finance_actor_from(
                    &request.user_id,
                    &request.holding_id,
                    &request.company_id,
                    &request.assignment_id,
                )
                .map_err(PgTransactionError::Business)?,
                chart_id: request.chart_id.clone(),
                business_date: request.business_date.clone(),
                fulfillment_id: request.fulfillment_id.clone(),
                memo: request.memo.clone(),
                inventory_account_id: request.inventory_account_id.clone(),
                kind: erpx_finance_server::public::commerce_goods_journal::CommerceGoodsKind::Delivery {
                    cogs_account_id: request.cogs_account_id.clone(),
                },
                document_currency: request.currency.clone(),
                document_subtotal_minor: request.amount_minor,
                stock_value_minor: request.amount_minor,
                fx_rate_micros: Some(request.fx_rate_micros),
            };
            let journal_id =
                erpx_finance_server::public::commerce_goods_journal::post_commerce_goods_journal(
                    connection,
                    self.clock.as_ref(),
                    &posting,
                )
                .await?;
            Ok(journal_id)
        })
    }
}

pub struct CommerceBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<CommerceService<C>>,
}

impl<C: Clock + Send + Sync + 'static> CommerceBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<CommerceService<C>>,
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
    ) -> Result<(DeviceProof, Result<CapturedHoldingMutation, BusinessError>), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let selection = self.scopes.slugs(headers).map(|(branch, department)| {
            CapturedHoldingMutation::capture(headers, branch, department)
        });
        Ok((inbound.into_proof(), selection))
    }
}

impl<C: Clock + Send + Sync + 'static> CommerceOrderHttpBackend for CommerceBackend<C> {
    fn pending_quotation_count<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> CommerceOrderHttpFuture<'a, i64> {
        Box::pin(async move {
            let (proof, selection) = self.context(headers)?;
            self.service
                .pending_quotation_count(host, proof, move || selection?.resolve_rendered_read())
                .await
                .map_err(business)
        })
    }

    fn editor_options<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(headers)?;
            self.service
                .editor_options(host, proof, move || selection?.resolve_rendered_read())
                .await
                .map_err(business)
        })
    }

    fn execute<'a>(
        &'a self,
        request: CommerceOrderHttpRequest<'a>,
    ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            match request.command {
                CommerceOrderHttpCommand::Detail { order_id } => self
                    .service
                    .detail(
                        request.host,
                        proof,
                        move || selection?.resolve_rendered_read(),
                        order_id,
                    )
                    .await
                    .map_err(business),
                CommerceOrderHttpCommand::Transition {
                    order_id,
                    idempotency_key,
                    action,
                    expected_version,
                    reason,
                } => self
                    .service
                    .transition(
                        request.host,
                        proof,
                        move || selection?.resolve(),
                        order_id,
                        idempotency_key,
                        action,
                        expected_version,
                        reason,
                    )
                    .await
                    .map_err(business),
                CommerceOrderHttpCommand::Save {
                    order_id,
                    idempotency_key,
                    input,
                } => self
                    .service
                    .save(
                        request.host,
                        proof,
                        move || selection?.resolve(),
                        order_id,
                        idempotency_key,
                        input,
                    )
                    .await
                    .map_err(business),
                CommerceOrderHttpCommand::Fulfill {
                    order_id,
                    idempotency_key,
                    input,
                } => self
                    .service
                    .fulfill(
                        request.host,
                        proof,
                        move || selection?.resolve(),
                        order_id,
                        idempotency_key,
                        input,
                    )
                    .await
                    .map_err(business),
            }
        })
    }

    fn change_reservation<'a>(
        &'a self,
        request: CommerceOrderReservationHttpRequest<'a>,
    ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .change_reservation(
                    request.host,
                    proof,
                    move || selection?.resolve(),
                    request.order_id,
                    request.idempotency_key,
                    request.input,
                )
                .await
                .map_err(business)
        })
    }

    fn fulfill_facts<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        order_id: &'a str,
    ) -> CommerceOrderHttpFuture<'a, CommerceFulfillFacts> {
        Box::pin(async move {
            let (proof, selection) = self.context(headers)?;
            self.service
                .fulfill_facts(
                    host,
                    proof,
                    move || selection?.resolve_rendered_read(),
                    order_id.to_owned(),
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> CommerceSalesDeliveryHttpBackend for CommerceBackend<C> {
    fn deliver<'a>(
        &'a self,
        request: CommerceSalesDeliveryHttpRequest<'a>,
    ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .deliver(
                    request.host,
                    proof,
                    move || selection?.resolve(),
                    request.order_id,
                    request.idempotency_key,
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> CommerceReceiptHttpBackend for CommerceBackend<C> {
    fn receive<'a>(
        &'a self,
        request: CommerceReceiptHttpRequest<'a>,
    ) -> CommerceReceiptHttpFuture<'a, CommerceReceiptHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .receive_goods(
                    request.host,
                    proof,
                    move || selection?.resolve(),
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> CommercePurchaseReceiptHttpBackend
    for CommerceBackend<C>
{
    fn receive_purchase<'a>(
        &'a self,
        request: CommercePurchaseReceiptHttpRequest<'a>,
    ) -> CommerceOrderHttpFuture<'a, CommerceOrderHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .receive_purchase_fulfill(
                    request.host,
                    proof,
                    move || selection?.resolve(),
                    request.command,
                )
                .await
                .map_err(business)
        })
    }
}

#[allow(dead_code)]
fn _router(targets: Vec<CommerceOrderHttpTarget>) -> Result<axum::Router, BusinessError> {
    erpx_commerce_server::public::order_http::commerce_order_http_router(targets)
}

// Commerce returns session port: the posting-prerequisites session
// adapter (Holding work authorizer) projected onto the returns actor
// facts. Journal/invoice ports remain deny-by-default in the PDA mount
// until real Finance implementations land (approve/complete fail
// closed 503; request is fully served).
use erpx_commerce_server::public::commerce_returns_backend::{
    CommerceReturnsActor, CommerceReturnsBackendFuture, CommerceReturnsSessionPort,
};
use erpx_commerce_server::public::commerce_returns_http::CommerceReturnsHttpRequest;
use erpx_finance_server::public::native_r3_posting_prereq::PostingPrereqSessionPort as _;

pub(crate) struct CommerceReturnsSessionAdapter {
    sessions: Arc<crate::posting_prereq_bind::PostingPrereqSessionAdapter>,
}

impl CommerceReturnsSessionPort for CommerceReturnsSessionAdapter {
    fn resolve<'a>(
        &'a self,
        request: CommerceReturnsHttpRequest<'a>,
    ) -> CommerceReturnsBackendFuture<'a, CommerceReturnsActor> {
        Box::pin(async move {
            let session = self
                .sessions
                .resolve(request.host, request.holding_slug, request.headers)
                .await?;
            Ok(CommerceReturnsActor {
                holding_id: session.holding_id.clone(),
                assignment_id: session.actor.assignment_id.clone(),
                user_id: session.actor.user_id.clone(),
                person_user_ids: session.person_user_ids.clone(),
                company_id: session.actor.company_id.clone(),
                branch_id: session.actor.branch_id.clone(),
                department_id: session.actor.department_id.clone(),
                sales: session.has_permission("commerce.sales"),
                purchase: session.has_permission("commerce.purchase"),
                approve: session.has_permission("commerce.approve"),
                finance_approve: session.has_permission("finance.approve"),
            })
        })
    }
}

pub(crate) fn commerce_returns_session_adapter(
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
) -> Arc<CommerceReturnsSessionAdapter> {
    Arc::new(CommerceReturnsSessionAdapter {
        sessions: Arc::new(crate::posting_prereq_bind::PostingPrereqSessionAdapter::new(
            authorizer, policy,
        )),
    })
}
// Commerce GET-read session ports: the posting-prerequisites session
// adapter (Holding work authorizer, as commerce_returns_session_adapter
// above) projected onto the pricing / overview actor facts, plus the
// owner scope reads and the Commercial purchased-access read on the
// Holding write pool. Gate order stays in the owner backends
// (`commerce_pricing_backend` / `commerce_overview_backend`); these
// adapters only supply facts, except the overview current-assignment
// denial, which TS raises from `commerceOrderReadKinds` itself.
use erpx_commerce_server::public::commerce_overview_backend::{
    CommerceOverviewActor, CommerceOverviewBackendFuture, CommerceOverviewSessionPort,
};
use erpx_commerce_server::public::commerce_overview_http::CommerceOverviewHttpRequest;
use erpx_commerce_server::public::commerce_pricing_backend::{
    CommercePricingActor, CommercePricingBackendFuture, CommercePricingMode,
    CommercePricingPurchase, CommercePricingSessionPort,
};
use erpx_commerce_server::public::commerce_pricing_http::CommercePricingHttpRequest;

fn commerce_reads_unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn commerce_reads_renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut index = 0usize;
    for ch in sql.chars() {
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

/// TS `commercePackageEnforcementMode` (same reader as work_probe).
fn commerce_package_mode() -> Result<PackageEnforcementMode, BusinessError> {
    crate::work_probe::package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
}

/// TS pricing-purchases `authority()` scope read for one permission
/// (`sales_rd_pricing_scope_read` / `sales_rd_pricing_scope_sales`,
/// binds `[assignmentId, userId, role, companyId]`).
async fn pricing_scope_allowed(
    connection: &mut PgConnection,
    kind: &str,
    assignment_id: &str,
    user_id: &str,
    role: &str,
    company_id: &str,
) -> Result<bool, BusinessError> {
    use sqlx::Row as _;
    let unavailable = || {
        commerce_reads_unavailable(
            "COMMERCE_PRICING_UNAVAILABLE",
            "The Commerce pricing workspace service is unavailable.",
        )
    };
    let statement = erpx_sales_server::public::native_sales_read_sql::read_statement(kind)
        .ok_or_else(unavailable)?;
    let sql = commerce_reads_renumber(statement.sql);
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(assignment_id)
        .bind(user_id)
        .bind(role)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    row.map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| unavailable())
        .map(|value| value.unwrap_or(false))
}

/// TS purchase-boundary `requireCurrent` identity read for one
/// permission (`commerce_rd_purchase_scope_allowed`, binds
/// `[assignmentId, userId, role, permission, companyId, branchId,
/// departmentId]` with the actor's own workspace scope).
async fn commerce_read_scope_allowed(
    connection: &mut PgConnection,
    assignment_id: &str,
    user_id: &str,
    role: &str,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<bool, BusinessError> {
    use sqlx::Row as _;
    let unavailable = || {
        commerce_reads_unavailable(
            "COMMERCE_OVERVIEW_UNAVAILABLE",
            "The Commerce overview service is unavailable.",
        )
    };
    let statement = erpx_commerce_server::public::native_commerce_read_sql::read_statement(
        erpx_commerce_server::public::native_commerce_read_sql::RD_PURCHASE_SCOPE_ALLOWED,
    )
    .ok_or_else(unavailable)?;
    let sql = commerce_reads_renumber(statement.sql);
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(assignment_id)
        .bind(user_id)
        .bind(role)
        .bind("commerce.read")
        .bind(company_id)
        .bind(branch_id)
        .bind(department_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    row.map(|row| row.try_get::<bool, _>("allowed"))
        .transpose()
        .map_err(|_| unavailable())
        .map(|value| value.unwrap_or(false))
}

/// TS `readPurchasedAccesses(database, mode, companyId, capabilities)`:
/// per-capability (newWork, settleExisting, history) axes plus the
/// inspection revision, mirroring PostingPrereqPurchaseAdapter.
async fn commerce_purchased_facts(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company_id: &str,
    capabilities: &[&str],
    mode: PackageEnforcementMode,
    code: &'static str,
    message: &'static str,
) -> Result<(std::collections::BTreeMap<String, (bool, bool, bool)>, String), BusinessError> {
    let catalogue = current_package_catalogue()?;
    let company = CompanyId::new(company_id.to_owned())?;
    let now = TimestampMillis::new(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis().min(i64::MAX as u128) as i64)
            .unwrap_or(0),
    );
    let mut reader =
        PgCompanyPurchaseReader::new(holding.clone(), company, connection, &catalogue);
    let wanted: Vec<String> = capabilities
        .iter()
        .map(|capability| (*capability).to_owned())
        .collect();
    let mut axes: std::collections::BTreeMap<(String, &'static str), bool> =
        std::collections::BTreeMap::new();
    let mut revision = String::new();
    for (purpose, axis) in [
        (CapabilityPurpose::NewWork, "new_work"),
        (CapabilityPurpose::SettleExisting, "settle_existing"),
        (CapabilityPurpose::History, "history"),
    ] {
        let inspection = reader
            .inspect(
                &PurchaseRequest {
                    capabilities: wanted.clone(),
                    purpose,
                    mode,
                },
                now,
            )
            .await
            .map_err(business)?;
        if revision.is_empty() {
            revision = inspection.revision.clone();
        }
        for access in &inspection.access {
            axes.insert((access.capability.clone(), axis), access.allowed_by_mode);
        }
    }
    let mut facts = std::collections::BTreeMap::new();
    for capability in capabilities {
        let get = |axis: &str| {
            axes.get(&((*capability).to_owned(), axis))
                .copied()
                .ok_or_else(|| commerce_reads_unavailable(code, message))
        };
        facts.insert(
            (*capability).to_owned(),
            (get("new_work")?, get("settle_existing")?, get("history")?),
        );
    }
    Ok((facts, revision))
}

pub(crate) struct CommercePricingSessionAdapter {
    sessions: Arc<crate::posting_prereq_bind::PostingPrereqSessionAdapter>,
    pool: DatabasePool,
    holding: HoldingId,
}

impl CommercePricingSessionPort for CommercePricingSessionAdapter {
    fn resolve<'a>(
        &'a self,
        request: CommercePricingHttpRequest<'a>,
    ) -> CommercePricingBackendFuture<'a, CommercePricingActor> {
        Box::pin(async move {
            let session = self
                .sessions
                .resolve(request.host, request.holding_slug, request.headers)
                .await?;
            let mode = commerce_package_mode()?;
            // TS: disabled -> `purchase` is undefined and `authority()`
            // never runs; the backend's disabled branch ignores
            // `current`, so `true` here is inert. On (shadow/enforced)
            // TS runs both scope reads, then readPurchasedAccesses for
            // 'sales.orders'; the backend re-enforces Company scope ->
            // access-changed -> enforced-history order over these facts.
            // TS `authority()` checks Company scope before any read; mirror
            // that here so a scoped actor keeps the backend's
            // COMPANY_PRICING_SCOPE_REQUIRED even if a read would fail.
            let scoped_out =
                session.actor.branch_id.is_some() || session.actor.department_id.is_some();
            let (current, purchase) = if mode == PackageEnforcementMode::Disabled {
                (true, None)
            } else if scoped_out {
                (false, None)
            } else {
                let mut connection = self.pool.raw().acquire().await.map_err(|_| {
                    commerce_reads_unavailable(
                        "COMMERCE_PRICING_UNAVAILABLE",
                        "The Commerce pricing workspace service is unavailable.",
                    )
                })?;
                let read_current = pricing_scope_allowed(
                    &mut connection,
                    erpx_sales_server::public::native_sales_read_sql::RD_PRICING_SCOPE_READ,
                    &session.actor.assignment_id,
                    &session.actor.user_id,
                    &session.actor.role,
                    &session.actor.company_id,
                )
                .await?;
                let sales_current = pricing_scope_allowed(
                    &mut connection,
                    erpx_sales_server::public::native_sales_read_sql::RD_PRICING_SCOPE_SALES,
                    &session.actor.assignment_id,
                    &session.actor.user_id,
                    &session.actor.role,
                    &session.actor.company_id,
                )
                .await?;
                let (axes, revision) = commerce_purchased_facts(
                    &mut connection,
                    &self.holding,
                    &session.actor.company_id,
                    &["sales.orders"],
                    mode,
                    "COMMERCE_PRICING_UNAVAILABLE",
                    "The Commerce pricing workspace service is unavailable.",
                )
                .await?;
                let (new_work, settle_existing, history) = axes
                    .get("sales.orders")
                    .copied()
                    .ok_or_else(|| {
                        commerce_reads_unavailable(
                            "COMMERCE_PRICING_UNAVAILABLE",
                            "The Commerce pricing workspace service is unavailable.",
                        )
                    })?;
                (
                    read_current && sales_current,
                    Some(CommercePricingPurchase {
                        new_work,
                        settle_existing,
                        history,
                        revision,
                    }),
                )
            };
            Ok(CommercePricingActor {
                company_id: session.actor.company_id.clone(),
                branch_id: session.actor.branch_id.clone(),
                department_id: session.actor.department_id.clone(),
                commerce_read: session.has_permission("commerce.read"),
                commerce_sales: session.has_permission("commerce.sales"),
                can_approve: session.has_permission("commerce.approve"),
                current,
                mode: match mode {
                    PackageEnforcementMode::Disabled => CommercePricingMode::Disabled,
                    PackageEnforcementMode::Shadow => CommercePricingMode::Shadow,
                    PackageEnforcementMode::Enforced => CommercePricingMode::Enforced,
                },
                purchase,
            })
        })
    }
}

pub(crate) fn commerce_pricing_session_adapter(
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
    pool: DatabasePool,
) -> Arc<CommercePricingSessionAdapter> {
    Arc::new(CommercePricingSessionAdapter {
        sessions: Arc::new(crate::posting_prereq_bind::PostingPrereqSessionAdapter::new(
            authorizer, policy,
        )),
        pool,
        holding,
    })
}

pub(crate) struct CommerceOverviewSessionAdapter {
    sessions: Arc<crate::posting_prereq_bind::PostingPrereqSessionAdapter>,
    pool: DatabasePool,
    holding: HoldingId,
}

impl CommerceOverviewSessionPort for CommerceOverviewSessionAdapter {
    fn resolve<'a>(
        &'a self,
        request: CommerceOverviewHttpRequest<'a>,
    ) -> CommerceOverviewBackendFuture<'a, CommerceOverviewActor> {
        Box::pin(async move {
            let session = self
                .sessions
                .resolve(request.host, request.holding_slug, request.headers)
                .await?;
            let commerce_read = session.has_permission("commerce.read");
            // TS `commerceOverview`: `allowed(actor, "read")` first, so a
            // missing permission wins over mode/kinds and the backend
            // raises PERMISSION_REQUIRED before any read (kinds unused).
            // Enforcement on: `commerceOrderReadKinds` requireCurrent
            // denial is COMMERCE_ACCESS_CHANGED, raised here exactly as
            // TS raises it; otherwise Some(csv) of history-entitled kinds
            // in quote/sales/purchase order (empty -> Some("")), and
            // disabled -> None (TS finance-joined fallback read).
            let order_kinds = if !commerce_read {
                None
            } else {
                match commerce_package_mode()? {
                    PackageEnforcementMode::Disabled => None,
                    mode => {
                        let mut connection =
                            self.pool.raw().acquire().await.map_err(|_| {
                                commerce_reads_unavailable(
                                    "COMMERCE_OVERVIEW_UNAVAILABLE",
                                    "The Commerce overview service is unavailable.",
                                )
                            })?;
                        let allowed = commerce_read_scope_allowed(
                            &mut connection,
                            &session.actor.assignment_id,
                            &session.actor.user_id,
                            &session.actor.role,
                            &session.actor.company_id,
                            session.actor.branch_id.as_deref(),
                            session.actor.department_id.as_deref(),
                        )
                        .await?;
                        if !allowed {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "COMMERCE_ACCESS_CHANGED",
                                "Choose a current authorized Commerce work role.",
                            ));
                        }
                        let (axes, _revision) = commerce_purchased_facts(
                            &mut connection,
                            &self.holding,
                            &session.actor.company_id,
                            &["sales.quotes", "sales.orders", "supply.purchasing"],
                            mode,
                            "COMMERCE_OVERVIEW_UNAVAILABLE",
                            "The Commerce overview service is unavailable.",
                        )
                        .await?;
                        let kinds: Vec<&str> = ["quote", "sales", "purchase"]
                            .into_iter()
                            .filter(|kind| {
                                let capability = match *kind {
                                    "quote" => "sales.quotes",
                                    "sales" => "sales.orders",
                                    _ => "supply.purchasing",
                                };
                                axes.get(capability)
                                    .is_some_and(|(_, _, history)| *history)
                            })
                            .collect();
                        Some(kinds.join(","))
                    }
                }
            };
            Ok(CommerceOverviewActor {
                company_id: session.actor.company_id.clone(),
                branch_id: session.actor.branch_id.clone(),
                department_id: session.actor.department_id.clone(),
                commerce_read,
                order_kinds,
            })
        })
    }
}

pub(crate) fn commerce_overview_session_adapter(
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
    pool: DatabasePool,
) -> Arc<CommerceOverviewSessionAdapter> {
    Arc::new(CommerceOverviewSessionAdapter {
        sessions: Arc::new(crate::posting_prereq_bind::PostingPrereqSessionAdapter::new(
            authorizer, policy,
        )),
        pool,
        holding,
    })
}
