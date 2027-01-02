use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use std::collections::BTreeMap;
use std::sync::Arc;

pub(super) struct InventoryPlanExecutors {
    pub(super) holdings: BTreeMap<
        (String, String),
        Arc<dyn erpx_inventory_server::public::native_command_http::InventoryPlanExecutePort>,
    >,
    pub(super) companies: BTreeMap<
        String,
        Arc<dyn erpx_inventory_server::public::native_command_http::InventoryPlanExecutePort>,
    >,
}

impl InventoryPlanExecutors {
    pub(super) fn new(
        holdings: BTreeMap<(String, String), DatabasePool>,
        companies: BTreeMap<String, DatabasePool>,
    ) -> Self {
        Self {
            holdings: holdings
                .into_iter()
                .map(|(key, pool)| {
                    (
                        key,
                        Arc::new(
                            erpx_inventory_server::public::inventory_plan_execute::PgInventoryPlanExecutor::new(pool),
                        ) as Arc<dyn erpx_inventory_server::public::native_command_http::InventoryPlanExecutePort>,
                    )
                })
                .collect(),
            companies: companies
                .into_iter()
                .map(|(key, pool)| {
                    (
                        key,
                        Arc::new(
                            erpx_inventory_server::public::inventory_plan_execute::PgInventoryPlanExecutor::new(pool),
                        ) as Arc<dyn erpx_inventory_server::public::native_command_http::InventoryPlanExecutePort>,
                    )
                })
                .collect(),
        }
    }

    fn select(
        &self,
        request: &erpx_inventory_server::public::native_command_http::InventoryPlanExecuteRequest<
            '_,
        >,
    ) -> Result<
        Arc<dyn erpx_inventory_server::public::native_command_http::InventoryPlanExecutePort>,
        BusinessError,
    > {
        if !request.host.is_empty() {
            return self
                .holdings
                .get(&(request.host.to_owned(), request.holding_slug.to_owned()))
                .cloned()
                .ok_or_else(erpx_inventory_server::public::inventory_plan_execute::unavailable);
        }
        self.companies
            .get(request.company_id)
            .cloned()
            .ok_or_else(erpx_inventory_server::public::inventory_plan_execute::unavailable)
    }
}

impl erpx_inventory_server::public::native_command_http::InventoryPlanExecutePort
    for InventoryPlanExecutors
{
    fn execute_plan<'a>(
        &'a self,
        request: erpx_inventory_server::public::native_command_http::InventoryPlanExecuteRequest<
            'a,
        >,
    ) -> erpx_inventory_server::public::native_command_http::InventoryPlanExecuteFuture<'a> {
        let executor = self.select(&request);
        Box::pin(async move {
            let executor = executor?;
            executor.execute_plan(request).await
        })
    }
}
