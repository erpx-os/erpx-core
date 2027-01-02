//! Native Projects facade for the project-worker-startup family.
//! Execution runs on the People/Payroll owner ports; see the adapter.
pub use crate::worker_startup::adapters_project_worker_startup_http::{
    PeopleFuture, ProjectWorkerStartupPgTarget, ProjectWorkerStartupTarget, WorkerPersonOption,
    WorkerStartupActor, WorkerStartupAuthority, WorkerStartupAuthorityRequest, WorkerStartupFuture,
    WorkerStartupStorePort, project_worker_startup_router,
    project_worker_startup_router_for_holdings,
    project_worker_startup_router_for_holdings_with_authority,
    project_worker_startup_router_with_authority,
    project_worker_startup_router_for_holdings_without_people,
    project_worker_startup_router_for_holdings_without_people_with_authority,
    project_worker_startup_router_without_people,
    project_worker_startup_router_without_people_with_authority,
};
