//! Ports for the native R3 evaluation family. No SQL and no HTTP here:
//! People-owned definition/assessment/evidence reads execute in
//! `postgres`; the workspace aggregate (employees, wages, positions,
//! levels, purchase controls), the AI status/queue port and the command
//! engine (purchase-cast replay/commit, authority guards, staged
//! statements) stay composition ports.

use super::domain::{EvaluationActor, EvaluationCommandKind};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type EvaluationFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// People-owned evaluation reads (`rd_evaluation_*` plans).
pub trait EvaluationRead: Send + Sync {
    fn definitions<'a>(&'a self, company_id: &'a str) -> EvaluationFuture<'a, Vec<Value>>;

    fn assessments<'a>(
        &'a self,
        company_id: &'a str,
        cycle_id: &'a str,
        date: &'a str,
    ) -> EvaluationFuture<'a, Vec<Value>>;

    /// `{assessment, evidence, history, salary}` for one assessment id;
    /// attachment-file facts are cross-owner and excluded here.
    fn detail<'a>(
        &'a self,
        actor: &'a EvaluationActor,
        assessment_id: &'a str,
    ) -> EvaluationFuture<'a, Option<Value>>;

    fn evidence<'a>(
        &'a self,
        actor: &'a EvaluationActor,
        evidence_id: &'a str,
    ) -> EvaluationFuture<'a, Option<Value>>;
}

/// The retained `evaluationWorkspace` aggregate (definitions, employees,
/// assessments, wages, positions, levels and purchase controls).
pub trait EvaluationWorkspacePort: Send + Sync {
    fn workspace<'a>(
        &'a self,
        actor: &'a EvaluationActor,
        query: &'a Value,
    ) -> EvaluationFuture<'a, Value>;
}

/// The retained evaluation-AI status read.
pub trait EvaluationAiPort: Send + Sync {
    fn status<'a>(
        &'a self,
        actor: &'a EvaluationActor,
        assessment_id: &'a str,
    ) -> EvaluationFuture<'a, Value>;
}

/// The retained evaluation command engine behind every mounted POST.
pub trait EvaluationCommandPort: Send + Sync {
    fn command<'a>(
        &'a self,
        actor: &'a EvaluationActor,
        kind: EvaluationCommandKind,
        id: Option<&'a str>,
        body: &'a Value,
        key: &'a str,
    ) -> EvaluationFuture<'a, Value>;
}
