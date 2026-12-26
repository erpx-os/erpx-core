use crate::domain::session::{
    MAX_ROWS, RenewPlan, RevokePlan, SessionRow, SessionView, digest_token, generate_token,
    plan_create, plan_renewal, plan_revoke, plan_revoke_others, project, revoke_applied,
    session_invalid, session_not_found, valid_id, valid_token, validate_actor, validate_row,
    view,
};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;

pub type SessionFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait SessionRepository: Send + Sync {
    fn save_new<'a>(&'a self, row: &'a SessionRow) -> SessionFuture<'a, SessionRow>;
    fn list_by_user<'a>(
        &'a self,
        user_id: &'a str,
        limit: usize,
        now: i64,
    ) -> SessionFuture<'a, Vec<SessionRow>>;
    fn load_for_user<'a>(
        &'a self,
        user_id: &'a str,
        id: &'a str,
    ) -> SessionFuture<'a, Option<SessionRow>>;
    fn save_revoke<'a>(&'a self, plan: &'a RevokePlan) -> SessionFuture<'a, SessionRow>;
    fn save_revoke_others<'a>(
        &'a self,
        plans: &'a [RevokePlan],
    ) -> SessionFuture<'a, Vec<SessionRow>>;
    fn save_renewal<'a>(&'a self, plan: &'a RenewPlan) -> SessionFuture<'a, SessionRow>;
}

async fn load_presented(
    repo: &dyn SessionRepository,
    actor: &str,
    presented: &str,
) -> Result<Option<SessionRow>, BusinessError> {
    if !valid_token(presented) && !valid_id(presented) {
        return Ok(None);
    }
    if let Some(row) = repo.load_for_user(actor, presented).await? {
        return Ok(Some(row));
    }
    let digest = digest_token(presented);
    if digest == presented {
        return Ok(None);
    }
    repo.load_for_user(actor, &digest).await
}

pub async fn create_session(
    repo: &dyn SessionRepository,
    user_id: &str,
    user_agent: Option<String>,
    now: i64,
) -> Result<SessionView, BusinessError> {
    let actor = validate_actor(user_id)?;
    let token = generate_token()?;
    let row = plan_create(&actor, &token, user_agent, now)?;
    let saved = repo.save_new(&row).await?;
    let mut outcome = view(&saved, Some(token.as_str()), now);
    outcome.token = Some(token);
    Ok(outcome)
}

pub async fn list_sessions(
    repo: &dyn SessionRepository,
    user_id: &str,
    current_id: Option<&str>,
    now: i64,
) -> Result<Vec<SessionView>, BusinessError> {
    let actor = validate_actor(user_id)?;
    let rows = repo.list_by_user(&actor, MAX_ROWS, now).await?;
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
    let row = load_presented(repo, &actor, session_id)
        .await?
        .ok_or_else(session_not_found)?;
    if row.user_id != actor {
        return Err(session_not_found());
    }
    validate_row(&row)?;
    if now < 1 {
        return Err(session_invalid());
    }
    if revoke_applied(&row, expected_version) {
        return Ok(view(&row, Some(session_id), now));
    }
    let plan = plan_revoke(&actor, &row, expected_version, now)?;
    let saved = match repo.save_revoke(&plan).await {
        Ok(saved) => saved,
        Err(error) if error.code == "SESSION_CHANGED" => {
            let current = load_presented(repo, &actor, session_id)
                .await?
                .ok_or_else(session_not_found)?;
            if current.user_id == actor && revoke_applied(&current, expected_version) {
                current
            } else {
                return Err(error);
            }
        }
        Err(error) => return Err(error),
    };
    Ok(view(&saved, Some(session_id), now))
}

pub async fn revoke_other_sessions(
    repo: &dyn SessionRepository,
    user_id: &str,
    current_id: &str,
    now: i64,
) -> Result<Vec<String>, BusinessError> {
    let actor = validate_actor(user_id)?;
    let rows = repo.list_by_user(&actor, MAX_ROWS, now).await?;
    let plans = plan_revoke_others(&actor, &rows, current_id, now)?;
    repo.save_revoke_others(&plans).await?;
    Ok(plans.into_iter().map(|plan| plan.id).collect())
}

pub async fn renew_session_if_due(
    repo: &dyn SessionRepository,
    user_id: &str,
    token: &str,
    now: i64,
) -> Result<Option<SessionView>, BusinessError> {
    let actor = validate_actor(user_id)?;
    if !valid_token(token) && !valid_id(token) {
        return Err(session_not_found());
    }
    let digest = digest_token(token);
    let Some(row) = repo.load_for_user(&actor, &digest).await? else {
        return Err(session_not_found());
    };
    if row.user_id != actor {
        return Err(session_not_found());
    }
    let Some(plan) = plan_renewal(&row, now) else {
        return Ok(None);
    };
    let saved = repo.save_renewal(&plan).await?;
    Ok(Some(view(&saved, Some(token), now)))
}
