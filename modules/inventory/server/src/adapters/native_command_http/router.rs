use super::*;
use super::guard::{company_plan_guard, plan_guard};
use super::plan::{company_plan_lock, company_plan_read, company_write, plan_lock, plan_read, write};

pub fn native_company_command_router(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    native_company_command_router_with_plan_executor(companies, backend, None)
}

pub fn native_company_command_router_with_plan_executor(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
    plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    company_command_router(companies, backend, plan_executor, Vec::new(), false)
}

pub fn native_company_command_router_with_plan_executor_and_origins(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
    plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
    origins: Vec<(String, String)>,
) -> Result<Router, BusinessError> {
    company_command_router(companies, backend, plan_executor, origins, true)
}

fn company_command_router(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
    plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
    origins: Vec<(String, String)>,
    require_origins: bool,
) -> Result<Router, BusinessError> {
    let pairs = companies
        .into_iter()
        .map(|c| (c, backend.clone()))
        .collect::<BTreeMap<_, _>>();
    if pairs.is_empty() {
        return Err(BusinessError::invalid(
            "INVENTORY_NATIVE_COMMAND_CONFIGURATION_INVALID",
            "Use at least one Company target.",
        ));
    }
    let company_origins = origins.iter().cloned().collect::<BTreeMap<_, _>>();
    if require_origins
        && (company_origins.len() != origins.len()
            || company_origins.len() != pairs.len()
            || company_origins.keys().any(|c| !pairs.contains_key(c))
            || company_origins.values().any(|o| !valid_origin(o)))
    {
        return Err(BusinessError::invalid(
            "INVENTORY_NATIVE_COMMAND_CONFIGURATION_INVALID",
            "Use exact distinct registered Company targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/inventory/native-command",
            post(company_write),
        )
        .route(
            "/api/v1/companies/{company_id}/inventory/command-plan",
            post(company_plan_read),
        )
        .route(
            "/api/v1/companies/{company_id}/inventory/guard-plan",
            post(company_plan_guard),
        )
        .route(
            "/api/v1/companies/{company_id}/inventory/lock-plan",
            post(company_plan_lock),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            companies: pairs,
            company_origins,
            plan_executor,
        })))
}

pub fn native_command_router(
    targets: Vec<NativeCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    native_command_router_with_plan_executor(targets, None)
}

pub fn native_command_router_with_plan_executor(
    targets: Vec<NativeCommandHttpTarget>,
    plan_executor: Option<Arc<dyn InventoryPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    let mut cfg = BTreeMap::new();
    for t in targets {
        if t.host.is_empty()
            || !valid_slug(&t.holding_slug)
            || !valid_origin(&t.origin)
            || cfg
                .insert((t.host.clone(), t.holding_slug.clone()), t)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "INVENTORY_NATIVE_COMMAND_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if cfg.is_empty() {
        return Err(BusinessError::invalid(
            "INVENTORY_NATIVE_COMMAND_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/inventory/native-command",
            post(write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inventory/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inventory/guard-plan",
            post(plan_guard),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inventory/lock-plan",
            post(plan_lock),
        )
        .with_state(Arc::new(AppState {
            targets: cfg,
            companies: BTreeMap::new(),
            company_origins: BTreeMap::new(),
            plan_executor,
        })))
}
