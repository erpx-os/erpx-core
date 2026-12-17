use crate::domain::session::{
    RenewPlan, RevokePlan, SessionRow, SessionView, plan_create, plan_renewal, plan_revoke,
    plan_revoke_others, project, session_not_found, validate_actor, view,
};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;

pub type SessionFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait SessionRepository: Send + Sync {
    fn save_new<'a>(&'a self, row: &'a SessionRow) -> SessionFuture<'a, SessionRow>;
    fn list_by_user<'a>(&'a self, user_id: &'a str) -> SessionFuture<'a, Vec<SessionRow>>;
    fn load_by_id<'a>(&'a self, id: &'a str) -> SessionFuture<'a, Option<SessionRow>>;
    fn save_revoke<'a>(&'a self, plan: &'a RevokePlan) -> SessionFuture<'a, SessionRow>;
    fn save_revoke_others<'a>(
        &'a self,
        plans: &'a [RevokePlan],
    ) -> SessionFuture<'a, Vec<SessionRow>>;
    fn save_renewal<'a>(&'a self, plan: &'a RenewPlan) -> SessionFuture<'a, SessionRow>;
}

pub async fn create_session(
    repo: &dyn SessionRepository,
    user_id: &str,
    session_id: &str,
    user_agent: Option<String>,
    now: i64,
) -> Result<SessionView, BusinessError> {
    let row = plan_create(user_id, session_id, user_agent, now)?;
    let saved = repo.save_new(&row).await?;
    Ok(view(&saved, Some(session_id), now))
}

pub async fn list_sessions(
    repo: &dyn SessionRepository,
    user_id: &str,
    current_id: Option<&str>,
    now: i64,
) -> Result<Vec<SessionView>, BusinessError> {
    let actor = validate_actor(user_id)?;
    let rows = repo.list_by_user(&actor).await?;
    project(&rows, current_id, now)
}

pub async fn revoke_session(
    repo: &dyn SessionRepository,
    user_id: &str,
    session_id: &str,
    expected_version: i64,
    now: i64,
) -> Result<SessionView, BusinessError> {
    let actor = validate_actor(user_id)?;
    let rows = repo.list_by_user(&actor).await?;
    let row = rows
        .iter()
        .find(|value| value.id == session_id)
        .ok_or_else(session_not_found)?;
    let plan = plan_revoke(&actor, row, expected_version, now)?;
    let saved = repo.save_revoke(&plan).await?;
    Ok(view(&saved, Some(session_id), now))
}

pub async fn revoke_other_sessions(
    repo: &dyn SessionRepository,
    user_id: &str,
    current_id: &str,
    now: i64,
) -> Result<Vec<String>, BusinessError> {
    let actor = validate_actor(user_id)?;
    let rows = repo.list_by_user(&actor).await?;
    let plans = plan_revoke_others(&actor, &rows, current_id, now)?;
    repo.save_revoke_others(&plans).await?;
    Ok(plans.into_iter().map(|plan| plan.id).collect())
}

pub async fn renew_session_if_due(
    repo: &dyn SessionRepository,
    session_id: &str,
    now: i64,
) -> Result<Option<SessionView>, BusinessError> {
    let Some(row) = repo.load_by_id(session_id).await? else {
        return Err(session_not_found());
    };
    let Some(plan) = plan_renewal(&row, now) else {
        return Ok(None);
    };
    let saved = repo.save_renewal(&plan).await?;
    Ok(Some(view(&saved, Some(session_id), now)))
}
