//! Native Planning workspace use case.
//!
//! Repository SQL stays on the caller's retained serializable Holding
//! transaction. The application checks the current Planning read policy before
//! any owner read and validates the bounded source before presentation.
use crate::workspace_read::domain_planning::{
    PlanningActor, PlanningRecommendation, PlanningScenario, PlanningWorkspace, identifier,
    recommendation_id_invalid, recommendation_not_found, scenario_id_invalid, scenario_not_found,
    validate_recommendation_row, validate_workspace,
};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use std::future::Future;

pub type PlanningReadFuture<'a, T, E> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PlanningWorkspaceRepository: Send {
    type Error: From<BusinessError> + Send;

    fn workspace<'a>(
        &'a mut self,
        actor: &'a PlanningActor,
    ) -> PlanningReadFuture<'a, PlanningWorkspace, Self::Error>;

    fn scenario<'a>(
        &'a mut self,
        actor: &'a PlanningActor,
        id: &'a str,
    ) -> PlanningReadFuture<'a, Option<PlanningScenario>, Self::Error> {
        Box::pin(async move {
            let workspace = self.workspace(actor).await?;
            Ok(workspace
                .scenarios
                .into_iter()
                .find(|scenario| scenario.id == id))
        })
    }

    fn recommendation<'a>(
        &'a mut self,
        actor: &'a PlanningActor,
        id: &'a str,
    ) -> PlanningReadFuture<'a, Option<PlanningRecommendation>, Self::Error> {
        Box::pin(async move {
            let workspace = self.workspace(actor).await?;
            Ok(workspace
                .recommendations
                .into_iter()
                .find(|recommendation| recommendation.id == id))
        })
    }
}

pub async fn planning_workspace<R: PlanningWorkspaceRepository>(
    actor: &PlanningActor,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<PlanningWorkspace, R::Error> {
    actor.require_read(now)?;
    let workspace = repository.workspace(actor).await?;
    validate_workspace(actor, workspace).map_err(Into::into)
}

pub async fn planning_scenario<R: PlanningWorkspaceRepository>(
    actor: &PlanningActor,
    repository: &mut R,
    scenario_id: &str,
    now: TimestampMillis,
) -> Result<PlanningScenario, R::Error> {
    actor.require_read(now).map_err(Into::into)?;
    if !identifier(scenario_id) {
        return Err(scenario_id_invalid().into());
    }
    let scenario = repository
        .scenario(actor, scenario_id)
        .await?
        .ok_or_else(|| R::Error::from(scenario_not_found()))?;
    let workspace = PlanningWorkspace {
        scenarios: vec![scenario.clone()],
        recommendations: Vec::new(),
        resources: Vec::new(),
        calendar: Vec::new(),
        allocations: Vec::new(),
    };
    validate_workspace(actor, workspace).map_err(R::Error::from)?;
    Ok(scenario)
}

pub async fn planning_recommendation<R: PlanningWorkspaceRepository>(
    actor: &PlanningActor,
    repository: &mut R,
    recommendation_id: &str,
    now: TimestampMillis,
) -> Result<PlanningRecommendation, R::Error> {
    actor.require_read(now).map_err(Into::into)?;
    if !identifier(recommendation_id) {
        return Err(recommendation_id_invalid().into());
    }
    let recommendation = repository
        .recommendation(actor, recommendation_id)
        .await?
        .ok_or_else(|| R::Error::from(recommendation_not_found()))?;
    validate_recommendation_row(actor, &recommendation).map_err(R::Error::from)?;
    Ok(recommendation)
}
