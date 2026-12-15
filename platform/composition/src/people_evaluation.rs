//! Composition binding for the native People evaluation route
//! (`GET|POST .../people/evaluation[...]`). The owner crate
//! (`erpx-people-payroll-server`) owns domain, application and the
//! Pg adapters; this module only assembles per-Holding targets.
use erpx_people_payroll_server::public::native_r3_people_evaluation::{
    EvaluationPorts, EvaluationTarget, PgEvaluationExternalPorts,
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

/// One Holding target: Pg service (repository + command ledger) over
/// the Holding pool, cross-owner facts via the owner-local Pg
/// external ports. `evidence_sources`, `money_snapshot` and
/// `ai_provider_snapshot` fail closed (`unavailable()`) until the
/// lead binds the owning services — see the r16w67 report.
pub fn bind_evaluation(
    host: String,
    holding_slug: String,
    pool: DatabasePool,
) -> (EvaluationTarget, Arc<EvaluationPorts>) {
    let origin = format!("https://{host}");
    let ports = EvaluationPorts::with_pg(
        pool.clone(),
        Arc::new(PgEvaluationExternalPorts::new(pool)),
    );
    (
        EvaluationTarget {
            host,
            holding_slug,
            origin,
        },
        ports,
    )
}

pub fn evaluation_router(
    targets: Vec<(EvaluationTarget, Arc<EvaluationPorts>)>,
) -> Result<Router, BusinessError> {
    erpx_people_payroll_server::public::native_r3_people_evaluation::router(targets)
}
```
