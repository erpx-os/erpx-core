//! Composition bind for the retained POS initial-physical-stock
//! subtree: delegates to the inventory initial-physical read/command
//! backends (identical owner units and wire shapes) and maps their
//! Values onto the POS domain view/receipt types.
#![cfg(feature = "private-field-api")]
use erpx_inventory_server::public::native_initial_physical_commands::{
    CountActionInput, FlowAssignInput,
};
use erpx_inventory_server::public::service_initial_physical_count::CountAction;
use erpx_inventory_server::public::native_initial_physical_reads::{
    InitialSelection, SeedInput,
};
use erpx_platform_shared_server::public::{BusinessError, Clock};
use erpx_pos_server::public::initial_physical_stock_http::{
    Action, AssignFlowRequest, BranchChoice, CountReceipt, CreateRequest, DecisionLine,
    FlowAssignReceipt, FlowRequest, InitialStockHttpFuture, LotLine, PosInitialStockHttpBackend,
    ProductChoice, Readiness, Record, SelectionView, TransitionRequest, Unavailable, View,
    WarehouseChoice, WorkspaceRequest,
};
use serde_json::Value;
use std::sync::Arc;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "POS_INITIAL_PHYSICAL_STOCK_WORKSPACE_INVALID",
        "The initial physical stock workspace is unavailable.",
    )
}

fn text(value: &Value, key: &str) -> Result<String, BusinessError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(invalid)
}

fn opt_text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn boolean(value: &Value, key: &str) -> Result<bool, BusinessError> {
    value.get(key).and_then(Value::as_bool).ok_or_else(invalid)
}

fn integer(value: &Value, key: &str) -> Result<i64, BusinessError> {
    value.get(key).and_then(Value::as_i64).ok_or_else(invalid)
}

fn rows<'a>(value: &'a Value, key: &str) -> Result<Vec<&'a Value>, BusinessError> {
    let array = value.get(key).and_then(Value::as_array).ok_or_else(invalid)?;
    if array.iter().any(|row| !row.is_object()) {
        return Err(invalid());
    }
    Ok(array.iter().collect())
}

fn unavailable(value: Option<&str>) -> Option<Unavailable> {
    match value {
        Some("purchase-required") => Some(Unavailable::PurchaseRequired),
        Some("stock-authority-required") => Some(Unavailable::StockAuthorityRequired),
        Some("selection-required") => Some(Unavailable::SelectionRequired),
        Some("selection-unavailable") => Some(Unavailable::SelectionUnavailable),
        Some("variance-account-required") => Some(Unavailable::VarianceAccountRequired),
        Some("period-required") => Some(Unavailable::PeriodRequired),
        Some("prior-stock-history") => Some(Unavailable::PriorStockHistory),
        Some("pos-posting-required") => Some(Unavailable::PosPostingRequired),
        Some("pos-accounting-required") => Some(Unavailable::PosAccountingRequired),
        Some("schema-required") => Some(Unavailable::SchemaRequired),
        _ => None,
    }
}

fn view_from_value(value: &Value) -> Result<View, BusinessError> {
    let selection = value.get("selection").ok_or_else(invalid)?;
    let readiness = value.get("readiness").ok_or_else(invalid)?;
    let record = match value.get("record") {
        None | Some(Value::Null) => None,
        Some(record) => Some(record_from_value(record)?),
    };
    Ok(View {
        company_id: text(value, "companyId")?,
        available: boolean(value, "available")?,
        currency: opt_text(value, "currency"),
        document_currency: opt_text(value, "documentCurrency"),
        context_key: opt_text(value, "contextKey"),
        unavailable_reason: unavailable(value.get("unavailableReason").and_then(Value::as_str)),
        can_prepare: boolean(value, "canPrepare")?,
        can_create_warehouse: boolean(value, "canCreateWarehouse")?,
        can_create_product: boolean(value, "canCreateProduct")?,
        selection: SelectionView {
            warehouse_id: opt_text(selection, "warehouseId"),
            product_id: opt_text(selection, "productId"),
            count_date: opt_text(selection, "countDate"),
        },
        readiness: Readiness {
            schema_available: boolean(readiness, "schemaAvailable")?,
            posting_configured: boolean(readiness, "postingConfigured")?,
            accounting_approved: boolean(readiness, "accountingApproved")?,
            variance_account_available: boolean(readiness, "varianceAccountAvailable")?,
            posting_period_available: boolean(readiness, "postingPeriodAvailable")?,
        },
        warehouses: rows(value, "warehouses")?
            .iter()
            .map(|row| {
                Ok(WarehouseChoice {
                    id: text(row, "id")?,
                    name: text(row, "name")?,
                    branch_id: text(row, "branchId")?,
                })
            })
            .collect::<Result<Vec<_>, BusinessError>>()?,
        branches: rows(value, "branches")?
            .iter()
            .map(|row| {
                Ok(BranchChoice {
                    id: text(row, "id")?,
                    name: text(row, "name")?,
                })
            })
            .collect::<Result<Vec<_>, BusinessError>>()?,
        products: rows(value, "products")?
            .iter()
            .map(|row| {
                Ok(ProductChoice {
                    id: text(row, "id")?,
                    sku: text(row, "sku")?,
                    name: text(row, "name")?,
                    unit: text(row, "unit")?,
                    tracking_mode: text(row, "trackingMode")?,
                })
            })
            .collect::<Result<Vec<_>, BusinessError>>()?,
        record,
    })
}

fn record_from_value(value: &Value) -> Result<Record, BusinessError> {
    Ok(Record {
        id: text(value, "id")?,
        number: text(value, "number")?,
        status: text(value, "status")?,
        version: integer(value, "version")?,
        count_date: text(value, "countDate")?,
        reason: text(value, "reason")?,
        warehouse_id: text(value, "warehouseId")?,
        warehouse_name: text(value, "warehouseName")?,
        product_id: text(value, "productId")?,
        sku: text(value, "sku")?,
        product_name: text(value, "productName")?,
        unit: text(value, "unit")?,
        tracking_mode: text(value, "trackingMode")?,
        counted_quantity: text(value, "countedQuantity")?,
        counted_value: text(value, "countedValue")?,
        unit_cost: opt_text(value, "unitCost"),
        lots: rows(value, "lots")?
            .iter()
            .map(|lot| {
                Ok(LotLine {
                    lot_code: opt_text(lot, "lotCode"),
                    serial_number: opt_text(lot, "serialNumber"),
                    manufactured_date: opt_text(lot, "manufacturedDate"),
                    expiry_date: opt_text(lot, "expiryDate"),
                    counted_quantity: text(lot, "countedQuantity")?,
                    unit_cost: opt_text(lot, "unitCost"),
                })
            })
            .collect::<Result<Vec<_>, BusinessError>>()?,
        journal_id: opt_text(value, "journalId"),
        can_submit: boolean(value, "canSubmit")?,
        can_approve: boolean(value, "canApprove")?,
        can_post: boolean(value, "canPost")?,
        can_reject: boolean(value, "canReject")?,
        can_cancel: boolean(value, "canCancel")?,
        decisions: rows(value, "decisions")?
            .iter()
            .map(|decision| {
                Ok(DecisionLine {
                    action: text(decision, "action")?,
                    reason: opt_text(decision, "reason"),
                    actor_name: text(decision, "actorName")?,
                    created_at: integer(decision, "createdAt")?,
                })
            })
            .collect::<Result<Vec<_>, BusinessError>>()?,
    })
}

fn count_receipt(value: &Value) -> Result<CountReceipt, BusinessError> {
    Ok(CountReceipt {
        id: text(value, "id")?,
        status: text(value, "status")?,
        version: integer(value, "version")?,
    })
}

fn flow_receipt(value: &Value) -> Result<FlowAssignReceipt, BusinessError> {
    Ok(FlowAssignReceipt {
        id: text(value, "id")?,
        version: integer(value, "version")?,
    })
}

/// POS initial-physical-stock HTTP backend delegating to the mounted
/// inventory initial-physical read/command backends.
pub(crate) struct PosInitialStockBackend<C> {
    reads: Arc<crate::inventory_initial_physical_reads::InventoryInitialPhysicalReadBackend<C>>,
    commands: Arc<crate::inventory_initial_physical_commands::InventoryInitialPhysicalCommandBackend<C>>,
    company: String,
}

impl<C> PosInitialStockBackend<C> {
    pub(crate) fn new(
        reads: Arc<crate::inventory_initial_physical_reads::InventoryInitialPhysicalReadBackend<C>>,
        commands: Arc<crate::inventory_initial_physical_commands::InventoryInitialPhysicalCommandBackend<C>>,
        company: String,
    ) -> Self {
        Self {
            reads,
            commands,
            company,
        }
    }
}

impl<C: Clock + Send + Sync + 'static> PosInitialStockHttpBackend for PosInitialStockBackend<C> {
    fn company_id(&self) -> &str {
        &self.company
    }

    fn workspace<'a>(
        &'a self,
        request: WorkspaceRequest<'a>,
    ) -> InitialStockHttpFuture<'a, View> {
        Box::pin(async move {
            let selection = InitialSelection {
                count_id: request.selection.count_id.to_owned(),
                warehouse_id: request.selection.warehouse_id.to_owned(),
                product_id: request.selection.product_id.to_owned(),
                count_date: request.selection.count_date.to_owned(),
            };
            let value = self
                .reads
                .pos_workspace(request.host, request.headers, selection)
                .await?;
            view_from_value(&value)
        })
    }

    fn flow<'a>(&'a self, request: FlowRequest<'a>) -> InitialStockHttpFuture<'a, Value> {
        Box::pin(async move {
            self.reads
                .pos_flow(request.host, request.headers, request.count_id.to_owned())
                .await
        })
    }

    fn create<'a>(
        &'a self,
        request: CreateRequest<'a>,
    ) -> InitialStockHttpFuture<'a, CountReceipt> {
        Box::pin(async move {
            let input = request.input;
            let product_id = input
                .lines
                .first()
                .map(|line| line.product_id.clone())
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "VALIDATION_FAILED",
                        "Request validation failed.",
                    )
                })?;
            let wire = serde_json::json!({
                "warehouseId": input.warehouse_id,
                "countDate": input.count_date,
                "reason": input.reason,
                "lines": input.lines.iter().map(|line| serde_json::json!({
                    "productId": line.product_id,
                    "countedQuantity": line.counted_quantity,
                    "unitCost": line.unit_cost,
                    "allocations": line.allocations.iter().map(|allocation| serde_json::json!({
                        "lotId": allocation.lot_id,
                        "lotCode": allocation.lot_code,
                        "serialNumber": allocation.serial_number,
                        "manufacturedDate": allocation.manufactured_date,
                        "expiryDate": allocation.expiry_date,
                        "countedQuantity": allocation.counted_quantity,
                        "unitCost": allocation.unit_cost,
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            });
            let seed = SeedInput {
                context_key: input.context_key.clone(),
                warehouse_id: input.warehouse_id.clone(),
                product_id,
                count_date: input.count_date.clone(),
                input: wire,
            };
            let value = self
                .reads
                .pos_seed(request.host, request.headers, request.key, seed)
                .await?;
            count_receipt(&value)
        })
    }

    fn assign_flow<'a>(
        &'a self,
        request: AssignFlowRequest<'a>,
    ) -> InitialStockHttpFuture<'a, FlowAssignReceipt> {
        Box::pin(async move {
            let input = FlowAssignInput {
                step_key: request.input.step_key.clone(),
                user_id: request.input.user_id.clone(),
                expected_version: request.input.expected_version,
                record_version: request.input.record_version,
                reason: request.input.reason.clone(),
                save_default: request.input.save_default,
            };
            let value = self
                .commands
                .pos_assign_flow(
                    request.host,
                    request.headers,
                    request.count_id.to_owned(),
                    input,
                    request.key.to_owned(),
                )
                .await?;
            flow_receipt(&value)
        })
    }

    fn transition<'a>(
        &'a self,
        request: TransitionRequest<'a>,
    ) -> InitialStockHttpFuture<'a, CountReceipt> {
        Box::pin(async move {
            let action = match request.action {
                Action::Submit => CountAction::Submit,
                Action::Approve => CountAction::Approve,
                Action::Post => CountAction::Post,
                Action::Reject => CountAction::Reject,
                Action::Cancel => CountAction::Cancel,
            };
            let input = CountActionInput {
                expected_version: request.input.expected_version,
                attachment_set_ids: request.input.attachment_set_ids.clone(),
                reason: request.input.reason.clone(),
            };
            let value = self
                .commands
                .pos_transition(
                    request.host,
                    request.headers,
                    request.count_id.to_owned(),
                    action,
                    input,
                    request.key.to_owned(),
                )
                .await?;
            count_receipt(&value)
        })
    }
}
