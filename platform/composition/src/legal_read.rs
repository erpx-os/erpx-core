//! Composition for the native Legal read-plan route.
//! Standalone module; the lead mounts the router and injects this backend.
use erpx_legal_server::public::native_read_http::{
    LegalPlanBranch, NativeLegalPlanBackend, NativeLegalPlanFuture, NativeLegalPlanRequest,
    NativeLegalPlanTarget, native_legal_read_router, plan,
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

/// Pure owner backend: a closed Legal plan kind on its branch and bounded
/// caller bind values resolve to one exact static statement from the frozen
/// plan registries. No database access, no caller SQL and no TypeScript
/// fallback. The caller executes the returned statement on its own unit
/// with its own snapshot.
pub struct LegalReadPlanBackend;

impl NativeLegalPlanBackend for LegalReadPlanBackend {
    fn plan<'a>(&'a self, request: NativeLegalPlanRequest<'a>) -> NativeLegalPlanFuture<'a> {
        let branch: LegalPlanBranch = request.branch;
        let kind = request.kind;
        let values = request.values;
        let result = plan(branch, kind, values);
        Box::pin(async move { result })
    }
}

pub fn legal_read_composed_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
) -> Result<Router, BusinessError> {
    native_legal_read_router(vec![NativeLegalPlanTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend: Arc::new(LegalReadPlanBackend),
    }])
}

/// Mount every registered Holding target on one router. The caller supplies
/// only exact registered host/slug/origin triples; the owner backend is fixed.
pub fn legal_read_all_composed_router(
    targets: Vec<(String, String, String)>,
) -> Result<Router, BusinessError> {
    native_legal_read_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin)| NativeLegalPlanTarget {
                host,
                holding_slug,
                origin,
                backend: Arc::new(LegalReadPlanBackend),
            })
            .collect(),
    )
}
