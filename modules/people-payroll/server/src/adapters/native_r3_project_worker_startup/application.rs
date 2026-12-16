//! Ports for the native R3 project-worker startup. No SQL and no HTTP
//! here: the retained cross-owner engine (Company-HR authority and
//! purchase admission in the worker-startup unit, the Identity account
//! subject/options reads, the Organization source, `activeStaff`, the
//! directory/lifecycle owned writers and the native command
//! replay/commit binding) is supplied by composition; the four
//! People-owned statements are executed by `postgres`
//! (`PgWorkerStartupStore`).

use super::domain::{WorkerStartupActor, WorkerStartupSelection};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type WorkerStartupFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Retained `createWorkerStartup('projects')` operations behind the
/// mounted subpaths: `projectWorkerStartupWorkspace`,
/// `projectWorkerStartupAccounts`, `prepareProjectWorkerStartup`,
/// `previewProjectWorkerPlacement`, `submitProjectWorkerPlacement` and
/// `cancelProjectWorkerPlacement`. Results are the retired results
/// verbatim (`ProjectWorkerStartupView`, `{companyId, accounts}`,
/// `{id, version}`, `{token, ready, blockers}`, `{id, version, status}`,
/// `{id, status: "cancelled"}`).
pub trait WorkerStartupEnginePort: Send + Sync {
    fn workspace<'a>(
        &'a self,
        actor: &'a WorkerStartupActor,
        selection: &'a WorkerStartupSelection,
    ) -> WorkerStartupFuture<'a, Value>;

    fn accounts<'a>(
        &'a self,
        actor: &'a WorkerStartupActor,
        query: &'a str,
    ) -> WorkerStartupFuture<'a, Value>;

    fn prepare<'a>(
        &'a self,
        actor: &'a WorkerStartupActor,
        body: &'a Value,
        key: &'a str,
    ) -> WorkerStartupFuture<'a, Value>;

    fn preview<'a>(
        &'a self,
        actor: &'a WorkerStartupActor,
        person_id: &'a str,
        body: &'a Value,
    ) -> WorkerStartupFuture<'a, Value>;

    fn submit<'a>(
        &'a self,
        actor: &'a WorkerStartupActor,
        person_id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> WorkerStartupFuture<'a, Value>;

    fn cancel<'a>(
        &'a self,
        actor: &'a WorkerStartupActor,
        person_id: &'a str,
        case_id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> WorkerStartupFuture<'a, Value>;
}

/// One People-owned worker-startup statement (`SQL_WORKER_STARTUP_*` in
/// `postgres`). Composition's engine port stages these inside its owner
/// transaction (schema witness, own-receipt history check, starter and
/// placement proof inserts); the Pg store executes each statement
/// verbatim on its own unit of work for owner-local paths.
pub trait WorkerStartupStorePort: Send + Sync {
    fn execute<'a>(
        &'a self,
        statement: &'a str,
        binds: &'a [Value],
    ) -> WorkerStartupFuture<'a, u64>;
}
