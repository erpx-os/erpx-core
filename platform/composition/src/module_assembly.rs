//! Build-time outer assembly: descriptors validate before a router is exposed.
use axum::{
    Json, Router,
    extract::Request,
    http::{Method, StatusCode, header},
    middleware::{self, Next},
    response::IntoResponse,
    routing::get,
};
#[cfg(feature = "existing-business")]
use axum::extract::State;
#[cfg(feature = "existing-business")]
use axum::response::Response;
#[cfg(feature = "existing-business")]
use crate::workflow_install::MandatoryWorkflowAdmission;
use erpx_platform_runtime_server::public::module_contracts::{ModuleCatalog, validate};
#[cfg(feature = "existing-business")]
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
#[cfg(feature = "existing-business")]
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(feature = "existing-business")]
use std::sync::Arc;
const MANIFEST: &str = include_str!("../../../contracts/modules/backend-modules.json");
const CORE: &[&str] = &["erpx-server-shared", "erpx-server-runtime"];
const LINKED: &[&str] = &["erpx-server-agent", "erpx-planning-server", "erpx-server-workflow"];
#[cfg(feature = "existing-business")]
const BUSINESS: &[&str] = &[
    "erpx-server-agent",
    "erpx-server-assets",
    "erpx-server-benefits",
    "erpx-server-billing",
    "erpx-server-brand",
    "erpx-server-crm",
    "erpx-server-customer-360",
    "erpx-server-customer-authority",
    "erpx-server-ecommerce",
    "erpx-server-collaboration",
    "erpx-server-commerce",
    "erpx-server-commercial",
    "erpx-server-field-service",
    "erpx-server-files",
    "erpx-server-finance",
    "erpx-server-identity-access",
    "erpx-server-inventory",
    "erpx-server-learning",
    "erpx-server-legal",
    "erpx-server-maintenance",
    "erpx-server-manufacturing",
    "erpx-planning-server",
    "erpx-server-marketing",
    "erpx-server-manage-erpx",
    "erpx-server-organization",
    "erpx-server-people-payroll",
    "erpx-server-platform-administration",
    "erpx-server-procurement",
    "erpx-server-projects",
    "erpx-server-pms",
    "erpx-server-pos",
    "erpx-server-quality",
    "erpx-server-records",
    "erpx-server-sales",
    "erpx-server-operations",
    "erpx-server-support",
    "erpx-server-talent",
    "erpx-server-work-projection",
    "erpx-server-workflow",
    "erpx-existing-business-composition",
];
#[cfg(all(feature = "field-service", not(feature = "existing-business")))]
const FIELD: &[&str] = &[
    "erpx-field-service-composition",
    "erpx-planning-server",
    "erpx-server-agent",
    "erpx-server-assets",
    "erpx-server-benefits",
    "erpx-server-billing",
    "erpx-server-brand",
    "erpx-server-collaboration",
    "erpx-server-commerce",
    "erpx-server-commercial",
    "erpx-server-crm",
    "erpx-server-customer-authority",
    "erpx-server-field-service",
    "erpx-server-files",
    "erpx-server-finance",
    "erpx-server-identity-access",
    "erpx-server-inventory",
    "erpx-server-learning",
    "erpx-server-maintenance",
    "erpx-server-manage-erpx",
    "erpx-server-marketing",
    "erpx-server-operations",
    "erpx-server-organization",
    "erpx-server-people-payroll",
    "erpx-server-platform-administration",
    "erpx-server-pms",
    "erpx-server-pos",
    "erpx-server-procurement",
    "erpx-server-projects",
    "erpx-server-quality",
    "erpx-server-records",
    "erpx-server-support",
    "erpx-server-work-projection",
    "erpx-server-workflow",
];
const PRODUCTS: &[(&str, &[&str])] = &[
    ("apps", &["erpx-server-operations", "erpx-server-collaboration"]),
    ("pos", &["erpx-server-pos"]),
    ("pms", &["erpx-server-pms"]),
    ("finance", &["erpx-server-finance"]),
    ("people", &["erpx-server-people-payroll", "erpx-server-benefits"]),
    ("crm", &["erpx-server-crm"]),
    (
        "sales",
        &[
            "erpx-server-crm",
            "erpx-server-sales",
            "erpx-server-marketing",
            "erpx-server-ecommerce",
            "erpx-server-customer-360",
            "erpx-server-customer-authority",
        ],
    ),
    (
        "supply",
        &[
            "erpx-server-procurement",
            "erpx-server-inventory",
            "erpx-server-quality",
        ],
    ),
    ("assets", &["erpx-server-assets", "erpx-server-maintenance"]),
    ("projects", &["erpx-server-projects"]),
    ("recruit", &["erpx-server-talent"]),
    ("learn", &["erpx-server-learning"]),
    ("support", &["erpx-server-support"]),
    ("service", &["erpx-server-field-service"]),
    ("legal", &["erpx-server-legal"]),
    (
        "manufacturing",
        &["erpx-server-manufacturing", "erpx-planning-server"],
    ),
    (
        "customer",
        &["erpx-server-customer-360", "erpx-server-customer-authority"],
    ),
    (
        "it",
        &[
            "erpx-server-identity-access",
            "erpx-server-organization",
            "erpx-server-people-payroll",
        ],
    ),
];
const SHORT: &[(&str, &str)] = &[
    ("agent", "erpx-server-agent"),
    ("assets", "erpx-server-assets"),
    ("benefits", "erpx-server-benefits"),
    ("billing", "erpx-server-billing"),
    ("brand", "erpx-server-brand"),
    ("collaboration", "erpx-server-collaboration"),
    ("commerce", "erpx-server-commerce"),
    ("commercial", "erpx-server-commercial"),
    ("crm", "erpx-server-crm"),
    ("customer_360", "erpx-server-customer-360"),
    ("customer_authority", "erpx-server-customer-authority"),
    ("ecommerce", "erpx-server-ecommerce"),
    ("field_service", "erpx-server-field-service"),
    ("files", "erpx-server-files"),
    ("finance", "erpx-server-finance"),
    ("identity_access", "erpx-server-identity-access"),
    ("inventory", "erpx-server-inventory"),
    ("learning", "erpx-server-learning"),
    ("legal", "erpx-server-legal"),
    ("maintenance", "erpx-server-maintenance"),
    ("manage_erpx", "erpx-server-manage-erpx"),
    ("manufacturing", "erpx-server-manufacturing"),
    ("marketing", "erpx-server-marketing"),
    ("operations", "erpx-server-operations"),
    ("organization", "erpx-server-organization"),
    ("people_payroll", "erpx-server-people-payroll"),
    ("planning", "erpx-planning-server"),
    ("platform_administration", "erpx-server-platform-administration"),
    ("pms", "erpx-server-pms"),
    ("pos", "erpx-server-pos"),
    ("procurement", "erpx-server-procurement"),
    ("projects", "erpx-server-projects"),
    ("quality", "erpx-server-quality"),
    ("records", "erpx-server-records"),
    ("sales", "erpx-server-sales"),
    ("support", "erpx-server-support"),
    ("talent", "erpx-server-talent"),
    ("work_projection", "erpx-server-work-projection"),
    ("workflow", "erpx-server-workflow"),
];
fn catalogue() -> Result<ModuleCatalog, &'static str> {
    serde_json::from_str(MANIFEST).map_err(|_| "MODULE_CATALOG_INVALID")
}
fn compiled_ids() -> Vec<&'static str> {
    let mut enabled = CORE.to_vec();
    enabled.extend_from_slice(LINKED);
    #[cfg(feature = "existing-business")]
    enabled.extend_from_slice(BUSINESS);
    #[cfg(all(feature = "field-service", not(feature = "existing-business")))]
    enabled.extend_from_slice(FIELD);
    #[cfg(feature = "module-example")]
    enabled.push("erpx-example");
    let unique: BTreeSet<&'static str> = enabled.into_iter().collect();
    unique.into_iter().collect()
}
fn listed(catalog: &ModuleCatalog, selected: &BTreeSet<String>) -> Vec<serde_json::Value> {
    catalog
        .modules
        .iter()
        .filter(|m| selected.contains(&m.id))
        .map(|m| serde_json::json!({"id":m.id,"version":m.version,"group":m.group}))
        .collect()
}
fn compiled_modules() -> Result<Vec<serde_json::Value>, &'static str> {
    let catalog = catalogue()?;
    let enabled = compiled_ids();
    for id in &enabled {
        let m = catalog
            .modules
            .iter()
            .find(|m| m.id == *id)
            .ok_or("MODULE_SELECTION_INVALID")?;
        let expected = if CORE.contains(id) {
            "core"
        } else if *id == "erpx-example" {
            "example"
        } else {
            "existing-business"
        };
        if m.group != expected {
            return Err("MODULE_SELECTION_INVALID");
        }
    }
    validate(&catalog, &enabled)?;
    let selected: BTreeSet<String> = enabled.iter().map(|id| id.to_string()).collect();
    Ok(listed(&catalog, &selected))
}
pub fn canonical_product_modules(product_id: &str) -> Option<&'static [&'static str]> {
    PRODUCTS
        .iter()
        .find(|(id, _)| *id == product_id)
        .map(|(_, modules)| *modules)
}
fn declared_id(catalog: &ModuleCatalog, name: &str) -> Result<String, &'static str> {
    if let Some((_, id)) = SHORT.iter().find(|(short, _)| *short == name) {
        return Ok(id.to_string());
    }
    match catalog.modules.iter().find(|m| m.id == name) {
        Some(m) if m.group == "existing-business" => Ok(m.id.clone()),
        Some(_) => Err("PRODUCT_MODULE_UNAVAILABLE"),
        None => Err("PRODUCT_MODULE_UNKNOWN"),
    }
}
pub struct ApprovedBinding {
    pub product_id: String,
    pub modules: Vec<String>,
}
pub fn resolve_product_modules(
    product_id: &str,
    declared: &[&str],
) -> Result<Vec<String>, &'static str> {
    resolve(product_id, declared, None)
}
pub fn resolve_bound_product_modules(
    product_id: &str,
    declared: &[&str],
    binding: &ApprovedBinding,
) -> Result<Vec<String>, &'static str> {
    resolve(product_id, declared, Some(binding))
}
fn resolve(
    product_id: &str,
    declared: &[&str],
    binding: Option<&ApprovedBinding>,
) -> Result<Vec<String>, &'static str> {
    let catalog = catalogue()?;
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    for name in declared {
        wanted.insert(declared_id(&catalog, name)?);
    }
    let roots: BTreeSet<String> = match canonical_product_modules(product_id) {
        Some(modules) => {
            let expected: BTreeSet<String> = modules.iter().map(|id| id.to_string()).collect();
            if wanted != expected {
                return Err("PRODUCT_MODULE_MISMATCH");
            }
            expected
        }
        None => {
            let binding = binding
                .filter(|binding| binding.product_id == product_id)
                .ok_or("PRODUCT_EXTERNAL_BINDING_REQUIRED")?;
            if binding.modules.is_empty() {
                return Err("PRODUCT_EXTERNAL_BINDING_REQUIRED");
            }
            let mut approved: BTreeSet<String> = BTreeSet::new();
            for name in &binding.modules {
                approved.insert(
                    declared_id(&catalog, name)
                        .map_err(|_| "PRODUCT_EXTERNAL_BINDING_REQUIRED")?,
                );
            }
            if wanted != approved {
                return Err("PRODUCT_MODULE_MISMATCH");
            }
            approved
        }
    };
    let compiled: BTreeSet<&str> = compiled_ids().into_iter().collect();
    let mut selected: BTreeSet<String> = CORE.iter().map(|id| id.to_string()).collect();
    for id in &roots {
        let module = catalog
            .modules
            .iter()
            .find(|m| &m.id == id)
            .ok_or("PRODUCT_MODULE_UNAVAILABLE")?;
        if module.group != "existing-business" || !compiled.contains(&id.as_str()) {
            return Err("PRODUCT_MODULE_UNAVAILABLE");
        }
        selected.insert(id.clone());
    }
    let mut providers: BTreeMap<String, String> = BTreeMap::new();
    for module in &catalog.modules {
        for contract in module.provides.iter().chain(module.events.iter()) {
            providers
                .entry(contract.name.clone())
                .or_insert_with(|| module.id.clone());
        }
    }
    loop {
        let mut missing: BTreeSet<String> = BTreeSet::new();
        for id in &selected {
            let module = catalog
                .modules
                .iter()
                .find(|m| &m.id == id)
                .ok_or("PRODUCT_MODULE_UNAVAILABLE")?;
            for requirement in module.requires.iter().chain(module.requires_events.iter()) {
                let provided = selected.iter().any(|selected_id| {
                    catalog
                        .modules
                        .iter()
                        .find(|m| &m.id == selected_id)
                        .is_some_and(|m| {
                            m.provides
                                .iter()
                                .chain(m.events.iter())
                                .any(|c| c.name == requirement.name)
                        })
                });
                if !provided {
                    missing.insert(requirement.name.clone());
                }
            }
        }
        if missing.is_empty() {
            break;
        }
        for name in missing {
            let provider = providers
                .get(&name)
                .ok_or("MODULE_CONTRACT_MISSING")?
                .clone();
            if !compiled.contains(&provider.as_str()) {
                return Err("PRODUCT_MODULE_UNAVAILABLE");
            }
            selected.insert(provider);
        }
    }
    let refs: Vec<&str> = selected.iter().map(String::as_str).collect();
    validate(&catalog, &refs)?;
    let mut active: BTreeSet<String> = CORE.iter().map(|id| id.to_string()).collect();
    active.extend(roots);
    Ok(catalog
        .modules
        .iter()
        .filter(|m| active.contains(&m.id))
        .map(|m| m.id.clone())
        .collect())
}
fn with_liveness(router: Router) -> Router {
    router.layer(middleware::from_fn(
        |request: Request, next: Next| async move {
            if matches!(*request.method(), Method::GET | Method::HEAD)
                && request.uri().path() == "/api/health"
            {
                (
                    StatusCode::OK,
                    [(header::CACHE_CONTROL, "no-store")],
                    Json(serde_json::json!({"status": "ok", "businessReady": false})),
                )
                    .into_response()
            } else {
                next.run(request).await
            }
        },
    ))
}
/// Validate compiled registrations without mounting routes or granting readiness.
pub fn validate_build() -> Result<(), &'static str> {
    compiled_modules().map(|_| ())
}
/// Returned descriptors describe compiled registrations, not business readiness.
pub fn assemble() -> Result<Router, &'static str> {
    let listed = compiled_modules()?;
    let routes = if cfg!(feature = "module-example") {
        vec!["/api/modules/example"]
    } else {
        vec![]
    };
    let info = serde_json::json!({"data":{"compiledModules":listed,"registeredExampleRoutes":routes,"scope":"build-registration","businessReady":false},"acceptance":false});
    let router = erpx_platform_runtime_server::public::foundation_router()
        .route("/api/modules", get(move || async move { Json(info) }));
    #[cfg(feature = "module-example")]
    let router = router.merge(crate::module_example::router());
    Ok(with_liveness(router))
}
pub fn assemble_for_product(product_id: &str, declared: &[&str]) -> Result<Router, &'static str> {
    assemble_product(product_id, declared, None)
}
pub fn assemble_bound_for_product(
    product_id: &str,
    declared: &[&str],
    binding: &ApprovedBinding,
) -> Result<Router, &'static str> {
    assemble_product(product_id, declared, Some(binding))
}
fn assemble_product(
    product_id: &str,
    declared: &[&str],
    binding: Option<&ApprovedBinding>,
) -> Result<Router, &'static str> {
    let catalog = catalogue()?;
    let selected = resolve(product_id, declared, binding)?;
    let selected: BTreeSet<String> = selected.into_iter().collect();
    let listed = listed(&catalog, &selected);
    let info = serde_json::json!({"data":{"productId":product_id,"productModules":listed,"registeredExampleRoutes":[],"scope":"signed-product","businessReady":false},"acceptance":false});
    Ok(with_liveness(
        erpx_platform_runtime_server::public::foundation_router()
            .route("/api/modules", get(move || async move { Json(info) })),
    ))
}
#[cfg(feature = "existing-business")]
pub fn assemble_product_guarded(
    product_id: &str,
    declared: &[&str],
    binding: Option<&ApprovedBinding>,
    admission: Arc<MandatoryWorkflowAdmission>,
    pool: DatabasePool,
) -> Result<Router, &'static str> {
    let router = assemble_product(product_id, declared, binding)?;
    Ok(router.layer(middleware::from_fn_with_state(
        AdmissionGuard { admission, pool },
        guard_workflow_admission,
    )))
}

#[cfg(feature = "existing-business")]
#[derive(Clone)]
struct AdmissionGuard {
    admission: Arc<MandatoryWorkflowAdmission>,
    pool: DatabasePool,
}

#[cfg(feature = "existing-business")]
async fn guard_workflow_admission(
    State(guard): State<AdmissionGuard>,
    request: Request,
    next: Next,
) -> Response {
    if matches!(*request.method(), Method::GET | Method::HEAD) {
        return next.run(request).await;
    }
    let tenant = guard.admission.company().clone();
    match workflow_admission_probe(&guard, &tenant).await {
        Ok(()) => next.run(request).await,
        Err(error) => workflow_admission_response(error),
    }
}

#[cfg(feature = "existing-business")]
fn workflow_admission_unavailable() -> PgTransactionError<BusinessError> {
    PgTransactionError::Business(BusinessError::new(
        FailureKind::Unavailable,
        "PRODUCT_API_DATABASE_UNAVAILABLE",
        "The product database is unavailable.",
    ))
}

#[cfg(feature = "existing-business")]
async fn workflow_admission_probe(
    guard: &AdmissionGuard,
    tenant: &CompanyId,
) -> Result<(), PgTransactionError<BusinessError>> {
    use sqlx::Connection as _;
    let mut connection = guard
        .pool
        .raw()
        .acquire()
        .await
        .map_err(|_| workflow_admission_unavailable())?;
    let mut transaction = connection
        .begin()
        .await
        .map_err(|_| workflow_admission_unavailable())?;
    let verified = guard
        .admission
        .run_authorized(&mut transaction, tenant, move |_connection, _selection| {
            Box::pin(async move { Ok::<(), PgTransactionError<BusinessError>>(()) })
        })
        .await;
    match verified {
        Ok(()) => transaction
            .commit()
            .await
            .map_err(|_| workflow_admission_unavailable()),
        Err(error) => {
            let _ = transaction.rollback().await;
            Err(error)
        }
    }
}

#[cfg(feature = "existing-business")]
fn workflow_admission_response(error: PgTransactionError<BusinessError>) -> Response {
    match error {
        PgTransactionError::Business(error) => {
            let status = match error.kind {
                FailureKind::Forbidden => StatusCode::FORBIDDEN,
                _ => StatusCode::SERVICE_UNAVAILABLE,
            };
            (
                status,
                Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
            )
                .into_response()
        }
        PgTransactionError::Persistence(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"error": {"code": "PRODUCT_API_WORKFLOW_ADMISSION_UNAVAILABLE", "message": "The workflow admission check is unavailable."}})),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;
    fn ids(product: &str, declared: &[&str]) -> Result<BTreeSet<String>, &'static str> {
        resolve_product_modules(product, declared).map(|items| items.into_iter().collect())
    }
    fn bound_ids(
        product: &str,
        declared: &[&str],
        binding: &ApprovedBinding,
    ) -> Result<BTreeSet<String>, &'static str> {
        resolve_bound_product_modules(product, declared, binding)
            .map(|items| items.into_iter().collect())
    }
    #[cfg(any(feature = "field-service", feature = "existing-business"))]
    #[test]
    fn finance_selection_excludes_unrelated_peers() {
        let selected = ids("finance", &["finance"]).expect("finance selection");
        assert!(selected.contains("erpx-server-shared"));
        assert!(selected.contains("erpx-server-runtime"));
        assert!(selected.contains("erpx-server-finance"));
        let by_id = ids("finance", &["erpx-server-finance"]).expect("finance full id selection");
        assert!(by_id.contains("erpx-server-finance"));
        for peer in [
            "erpx-server-legal",
            "erpx-server-pms",
            "erpx-server-sales",
            "erpx-server-crm",
            "erpx-server-talent",
            "erpx-example",
        ] {
            assert!(!selected.contains(peer), "{peer}");
        }
    }
    #[cfg(any(feature = "field-service", feature = "existing-business"))]
    #[test]
    fn crm_selection_excludes_sales_and_unrelated_peers() {
        let modules = canonical_product_modules("crm").expect("crm canonical product");
        assert_eq!(modules.len(), 1);
        assert!(modules.contains(&"erpx-server-crm"));
        let sales_modules = canonical_product_modules("sales").expect("sales canonical product");
        assert!(sales_modules.contains(&"erpx-server-crm"));
        assert!(sales_modules.contains(&"erpx-server-sales"));
        let selected = ids("crm", &["crm"]).expect("crm selection");
        assert!(selected.contains("erpx-server-shared"));
        assert!(selected.contains("erpx-server-runtime"));
        assert!(selected.contains("erpx-server-crm"));
        let by_id = ids("crm", &["erpx-server-crm"]).expect("crm full id selection");
        assert!(by_id.contains("erpx-server-crm"));
        for peer in [
            "erpx-server-sales",
            "erpx-server-marketing",
            "erpx-server-ecommerce",
            "erpx-server-customer-360",
            "erpx-server-customer-authority",
            "erpx-server-finance",
            "erpx-server-legal",
            "erpx-server-pos",
            "erpx-example",
        ] {
            assert!(!selected.contains(peer), "{peer}");
        }
        assert_eq!(ids("crm", &["sales"]), Err("PRODUCT_MODULE_MISMATCH"));
    }
    #[cfg(feature = "existing-business")]
    #[test]
    fn people_and_sales_select_every_canonical_root() {
        let people = ids("people", &["people_payroll", "benefits"]).expect("people selection");
        assert!(people.contains("erpx-server-people-payroll"));
        assert!(people.contains("erpx-server-benefits"));
        assert!(!people.contains("erpx-server-finance"));
        assert!(!people.contains("erpx-server-legal"));
        let sales = ids(
            "sales",
            &[
                "crm",
                "sales",
                "marketing",
                "ecommerce",
                "customer_360",
                "customer_authority",
            ],
        )
        .expect("sales selection");
        for root in [
            "erpx-server-crm",
            "erpx-server-sales",
            "erpx-server-marketing",
            "erpx-server-ecommerce",
            "erpx-server-customer-360",
            "erpx-server-customer-authority",
        ] {
            assert!(sales.contains(root), "{root}");
        }
        assert!(!sales.contains("erpx-server-pos"));
        assert!(!sales.contains("erpx-server-legal"));
    }
    #[test]
    fn unknown_product_without_declared_modules_is_rejected() {
        assert_eq!(
            ids("external.example.kitchen", &[]),
            Err("PRODUCT_EXTERNAL_BINDING_REQUIRED")
        );
        assert_eq!(
            ids("bogus-product", &[]),
            Err("PRODUCT_EXTERNAL_BINDING_REQUIRED")
        );
    }
    #[test]
    fn external_product_without_binding_is_rejected() {
        assert_eq!(
            ids("external.example.kitchen", &["pos"]),
            Err("PRODUCT_EXTERNAL_BINDING_REQUIRED")
        );
        assert_eq!(
            ids("external.example.kitchen", &["finance", "legal", "pos"]),
            Err("PRODUCT_EXTERNAL_BINDING_REQUIRED")
        );
    }
    #[test]
    fn external_binding_must_match_product_and_declared_set() {
        let wrong_product = ApprovedBinding {
            product_id: "external.example.other".to_string(),
            modules: vec!["pos".to_string()],
        };
        assert_eq!(
            bound_ids("external.example.kitchen", &["pos"], &wrong_product),
            Err("PRODUCT_EXTERNAL_BINDING_REQUIRED")
        );
        let empty_binding = ApprovedBinding {
            product_id: "external.example.kitchen".to_string(),
            modules: vec![],
        };
        assert_eq!(
            bound_ids("external.example.kitchen", &["pos"], &empty_binding),
            Err("PRODUCT_EXTERNAL_BINDING_REQUIRED")
        );
        let pos_only = ApprovedBinding {
            product_id: "external.example.kitchen".to_string(),
            modules: vec!["pos".to_string()],
        };
        assert_eq!(
            bound_ids("external.example.kitchen", &["pos", "finance"], &pos_only),
            Err("PRODUCT_MODULE_MISMATCH")
        );
        assert_eq!(
            bound_ids("external.example.kitchen", &[], &pos_only),
            Err("PRODUCT_MODULE_MISMATCH")
        );
        let unknown_binding = ApprovedBinding {
            product_id: "external.example.kitchen".to_string(),
            modules: vec!["bogus-module".to_string()],
        };
        assert_eq!(
            bound_ids("external.example.kitchen", &["pos"], &unknown_binding),
            Err("PRODUCT_EXTERNAL_BINDING_REQUIRED")
        );
    }
    #[cfg(any(feature = "field-service", feature = "existing-business"))]
    #[test]
    fn bound_external_product_exposes_only_approved_roots_and_core() {
        let binding = ApprovedBinding {
            product_id: "external.example.kitchen".to_string(),
            modules: vec!["pos".to_string()],
        };
        let selected = bound_ids("external.example.kitchen", &["pos"], &binding)
            .expect("bound external selection");
        assert!(selected.contains("erpx-server-shared"));
        assert!(selected.contains("erpx-server-runtime"));
        assert!(selected.contains("erpx-server-pos"));
        assert!(!selected.contains("erpx-server-workflow"));
        assert!(!selected.contains("erpx-server-finance"));
        assert!(!selected.contains("erpx-server-legal"));
        assert!(!selected.contains("erpx-server-pms"));
    }
    #[cfg(any(feature = "field-service", feature = "existing-business"))]
    #[test]
    fn canonical_product_ignores_binding() {
        let binding = ApprovedBinding {
            product_id: "finance".to_string(),
            modules: vec!["legal".to_string()],
        };
        let selected = bound_ids("finance", &["finance"], &binding).expect("canonical selection");
        assert!(selected.contains("erpx-server-finance"));
        assert!(!selected.contains("erpx-server-legal"));
    }
    #[test]
    fn unknown_and_mismatched_declared_modules_are_rejected() {
        assert_eq!(ids("finance", &["bogus"]), Err("PRODUCT_MODULE_UNKNOWN"));
        assert_eq!(
            ids("finance", &["legal"]),
            Err("PRODUCT_MODULE_MISMATCH")
        );
        assert_eq!(
            ids("external.example.kitchen", &["bogus"]),
            Err("PRODUCT_MODULE_UNKNOWN")
        );
    }
    #[test]
    fn canonical_product_requires_exact_declared_set() {
        assert_eq!(ids("finance", &[]), Err("PRODUCT_MODULE_MISMATCH"));
        assert_eq!(
            ids("people", &["people_payroll"]),
            Err("PRODUCT_MODULE_MISMATCH")
        );
        assert_eq!(
            ids("sales", &["crm", "sales"]),
            Err("PRODUCT_MODULE_MISMATCH")
        );
        assert_eq!(ids("crm", &[]), Err("PRODUCT_MODULE_MISMATCH"));
        assert_eq!(
            ids("crm", &["crm", "sales"]),
            Err("PRODUCT_MODULE_MISMATCH")
        );
        assert_eq!(
            ids("finance", &["finance", "legal"]),
            Err("PRODUCT_MODULE_MISMATCH")
        );
    }
    #[test]
    fn example_module_is_rejected() {
        assert_eq!(
            ids("finance", &["erpx-example"]),
            Err("PRODUCT_MODULE_UNAVAILABLE")
        );
    }
    #[cfg(feature = "existing-business")]
    #[test]
    fn manufacturing_selection_picks_planning_and_excludes_unrelated_products() {
        let selected = ids("manufacturing", &["manufacturing", "planning"])
            .expect("manufacturing selection");
        assert!(selected.contains("erpx-server-shared"));
        assert!(selected.contains("erpx-server-runtime"));
        assert!(selected.contains("erpx-server-manufacturing"));
        assert!(selected.contains("erpx-planning-server"));
        for peer in [
            "erpx-server-finance",
            "erpx-server-legal",
            "erpx-server-pms",
            "erpx-server-sales",
            "erpx-server-crm",
            "erpx-server-talent",
            "erpx-server-field-service",
            "erpx-server-projects",
            "erpx-example",
        ] {
            assert!(!selected.contains(peer), "{peer}");
        }
        let declared = ids("manufacturing", &["planning", "manufacturing"])
            .expect("manufacturing declared selection");
        assert!(declared.contains("erpx-planning-server"));
        assert!(declared.contains("erpx-server-manufacturing"));
        assert_eq!(
            ids("manufacturing", &["finance"]),
            Err("PRODUCT_MODULE_MISMATCH")
        );
    }
    #[cfg(feature = "existing-business")]
    #[test]
    fn customer_selection_picks_exact_roots_and_excludes_unrelated_peers() {
        let modules = canonical_product_modules("customer").expect("customer canonical product");
        assert_eq!(modules.len(), 2);
        assert!(modules.contains(&"erpx-server-customer-360"));
        assert!(modules.contains(&"erpx-server-customer-authority"));
        let sales_modules = canonical_product_modules("sales").expect("sales canonical product");
        assert!(sales_modules.contains(&"erpx-server-customer-360"));
        assert!(sales_modules.contains(&"erpx-server-customer-authority"));
        let support_modules =
            canonical_product_modules("support").expect("support canonical product");
        assert_eq!(support_modules.len(), 1);
        assert!(support_modules.contains(&"erpx-server-support"));
        let selected =
            ids("customer", &["customer_360", "customer_authority"]).expect("customer selection");
        assert!(selected.contains("erpx-server-shared"));
        assert!(selected.contains("erpx-server-runtime"));
        assert!(selected.contains("erpx-server-customer-360"));
        assert!(selected.contains("erpx-server-customer-authority"));
        let by_id = ids(
            "customer",
            &[
                "erpx-server-customer-360",
                "erpx-server-customer-authority",
            ],
        )
        .expect("customer full id selection");
        assert!(by_id.contains("erpx-server-customer-360"));
        assert!(by_id.contains("erpx-server-customer-authority"));
        for peer in [
            "erpx-server-crm",
            "erpx-server-sales",
            "erpx-server-marketing",
            "erpx-server-ecommerce",
            "erpx-server-support",
            "erpx-server-finance",
            "erpx-server-identity-access",
            "erpx-server-organization",
            "erpx-server-people-payroll",
            "erpx-server-legal",
            "erpx-example",
        ] {
            assert!(!selected.contains(peer), "{peer}");
        }
        assert_eq!(
            ids("customer", &["customer_360"]),
            Err("PRODUCT_MODULE_MISMATCH")
        );
        assert_eq!(
            ids("customer", &["customer_authority"]),
            Err("PRODUCT_MODULE_MISMATCH")
        );
        assert_eq!(ids("customer", &[]), Err("PRODUCT_MODULE_MISMATCH"));
        assert_eq!(
            ids("customer", &["sales"]),
            Err("PRODUCT_MODULE_MISMATCH")
        );
        assert_eq!(
            ids("customer", &["customer_360", "customer_authority", "crm"]),
            Err("PRODUCT_MODULE_MISMATCH")
        );
    }
    #[cfg(any(feature = "field-service", feature = "existing-business"))]
    #[test]
    fn it_selection_picks_exact_roots_and_excludes_unrelated_peers() {
        let modules = canonical_product_modules("it").expect("it canonical product");
        assert_eq!(modules.len(), 3);
        for root in [
            "erpx-server-identity-access",
            "erpx-server-organization",
            "erpx-server-people-payroll",
        ] {
            assert!(modules.contains(&root), "{root}");
        }
        let selected = ids("it", &["identity_access", "organization", "people_payroll"])
            .expect("it selection");
        assert!(selected.contains("erpx-server-shared"));
        assert!(selected.contains("erpx-server-runtime"));
        assert!(selected.contains("erpx-server-identity-access"));
        assert!(selected.contains("erpx-server-organization"));
        assert!(selected.contains("erpx-server-people-payroll"));
        let by_id = ids(
            "it",
            &[
                "erpx-server-identity-access",
                "erpx-server-organization",
                "erpx-server-people-payroll",
            ],
        )
        .expect("it full id selection");
        assert!(by_id.contains("erpx-server-identity-access"));
        assert!(by_id.contains("erpx-server-organization"));
        assert!(by_id.contains("erpx-server-people-payroll"));
        for peer in [
            "erpx-server-customer-360",
            "erpx-server-customer-authority",
            "erpx-server-crm",
            "erpx-server-sales",
            "erpx-server-finance",
            "erpx-server-support",
            "erpx-server-benefits",
            "erpx-server-manage-erpx",
            "erpx-server-workflow",
            "erpx-server-legal",
            "erpx-example",
        ] {
            assert!(!selected.contains(peer), "{peer}");
        }
        assert_eq!(ids("it", &["identity_access"]), Err("PRODUCT_MODULE_MISMATCH"));
        assert_eq!(
            ids("it", &["identity_access", "organization"]),
            Err("PRODUCT_MODULE_MISMATCH")
        );
        assert_eq!(
            ids("it", &["people_payroll", "benefits"]),
            Err("PRODUCT_MODULE_MISMATCH")
        );
        assert_eq!(
            ids(
                "it",
                &[
                    "identity_access",
                    "organization",
                    "people_payroll",
                    "customer_360",
                ]
            ),
            Err("PRODUCT_MODULE_MISMATCH")
        );
    }
    #[cfg(feature = "existing-business")]
    #[test]
    fn all_canonical_products_select_exact_roots() {
        assert_eq!(PRODUCTS.len(), 18);
        for &(product, modules) in PRODUCTS {
            let mut expected: BTreeSet<String> = CORE.iter().map(|id| id.to_string()).collect();
            expected.extend(modules.iter().map(|id| id.to_string()));
            assert_eq!(
                ids(product, modules).expect("canonical selection"),
                expected,
                "{product}"
            );
        }
    }
    #[cfg(any(feature = "field-service", feature = "existing-business"))]
    #[tokio::test]
    async fn product_router_lists_only_selected_product_and_stays_unready() {
        let router = assemble_for_product("finance", &["finance"]).expect("finance router");
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/modules")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 128 * 1024)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["data"]["productId"], "finance");
        assert_eq!(body["data"]["businessReady"], false);
        assert!(body["data"].get("compiledModules").is_none());
        let listed_ids: BTreeSet<_> = body["data"]["productModules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap())
            .collect();
        assert!(listed_ids.contains("erpx-server-finance"));
        assert!(listed_ids.contains("erpx-server-runtime"));
        assert!(!listed_ids.contains("erpx-server-legal"));
        for (path, status) in [
            ("/api/health", StatusCode::OK),
            ("/api/ready", StatusCode::SERVICE_UNAVAILABLE),
            ("/api/modules/example", StatusCode::NOT_FOUND),
        ] {
            let response = router
                .clone()
                .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), status, "{path}");
        }
    }
    #[cfg(any(feature = "field-service", feature = "existing-business"))]
    #[tokio::test]
    async fn finance_product_router_exposes_no_journal_routes() {
        let router = assemble_for_product("finance", &["finance"]).expect("finance router");
        for (method, path) in [
            ("GET", "/api/v1/holdings/acme/finance/journals"),
            ("POST", "/api/v1/holdings/acme/finance/journals"),
            ("POST", "/api/v1/holdings/acme/finance/journals/batch-post"),
            (
                "POST",
                "/api/v1/holdings/acme/finance/journals/journal-1/edit",
            ),
        ] {
            let response = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{method} {path}");
        }
    }
    #[cfg(any(feature = "field-service", feature = "existing-business"))]
    #[tokio::test]
    async fn bound_external_router_lists_only_approved_roots() {
        let binding = ApprovedBinding {
            product_id: "external.example.kitchen".to_string(),
            modules: vec!["pos".to_string()],
        };
        let router = assemble_bound_for_product("external.example.kitchen", &["pos"], &binding)
            .expect("bound external router");
        let response = router
            .oneshot(
                Request::builder()
                    .uri("/api/modules")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 128 * 1024)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["data"]["productId"], "external.example.kitchen");
        assert_eq!(body["data"]["businessReady"], false);
        assert!(body["data"].get("compiledModules").is_none());
        let listed_ids: BTreeSet<_> = body["data"]["productModules"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap())
            .collect();
        assert!(listed_ids.contains("erpx-server-pos"));
        assert!(listed_ids.contains("erpx-server-runtime"));
        assert!(!listed_ids.contains("erpx-server-workflow"));
        assert!(!listed_ids.contains("erpx-server-finance"));
    }
}
