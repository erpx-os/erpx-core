use crate::application::session::{SessionFuture, SessionRepository};
use crate::domain::session::{
    MAX_VERSION, RenewPlan, RevokePlan, SessionRow, session_changed, session_invalid,
    source_invalid, valid_id, validate_actor, validate_row,
};
use std::collections::BTreeSet;
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Mutex;

pub struct MemorySessions {
    rows: Mutex<Vec<SessionRow>>,
}

impl MemorySessions {
    pub fn new(rows: Vec<SessionRow>) -> Self {
        Self {
            rows: Mutex::new(rows),
        }
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Vec<SessionRow>>, BusinessError> {
        self.rows.lock().map_err(|_| source_invalid())
    }
}

fn check_revoke(plan: &RevokePlan) -> Result<(), BusinessError> {
    if !valid_id(&plan.id)
        || validate_actor(&plan.user_id).is_err()
        || !(2..=MAX_VERSION).contains(&plan.version)
        || plan.revoked_at < 1
    {
        return Err(session_invalid());
    }
    Ok(())
}

fn check_renewal(plan: &RenewPlan) -> Result<(), BusinessError> {
    if !valid_id(&plan.id)
        || validate_actor(&plan.user_id).is_err()
        || !(2..=MAX_VERSION).contains(&plan.version)
        || plan.expires_at < 1
        || plan.updated_at < 1
    {
        return Err(session_invalid());
    }
    Ok(())
}

impl SessionRepository for MemorySessions {
    fn save_new<'a>(&'a self, row: &'a SessionRow) -> SessionFuture<'a, SessionRow> {
        Box::pin(async move {
            validate_row(row)?;
            let mut rows = self.lock()?;
            if let Some(existing) = rows.iter().find(|value| value.id == row.id) {
                if existing.user_id != row.user_id {
                    return Err(source_invalid());
                }
                if existing == row {
                    return Ok(existing.clone());
                }
                return Err(session_changed());
            }
            rows.push(row.clone());
            Ok(row.clone())
        })
    }

    fn list_by_user<'a>(
        &'a self,
        user_id: &'a str,
        limit: usize,
        now: i64,
    ) -> SessionFuture<'a, Vec<SessionRow>> {
        Box::pin(async move {
            let actor = validate_actor(user_id)?;
            let rows = self.lock()?;
            let mut mine: Vec<SessionRow> = rows
                .iter()
                .filter(|row| {
                    row.user_id == actor
                        && row.revoked_at.is_none()
                        && row.expires_at > now
                        && row.absolute_expires_at > now
                })
                .cloned()
                .collect();
            mine.sort_by(|left, right| {
                right
                    .created_at
                    .cmp(&left.created_at)
                    .then_with(|| left.id.cmp(&right.id))
            });
            mine.truncate(limit);
            Ok(mine)
        })
    }

    fn load_for_user<'a>(
        &'a self,
        user_id: &'a str,
        id: &'a str,
    ) -> SessionFuture<'a, Option<SessionRow>> {
        Box::pin(async move {
            let actor = validate_actor(user_id)?;
            let rows = self.lock()?;
            Ok(rows
                .iter()
                .find(|row| row.id == id && row.user_id == actor)
                .cloned())
        })
    }

    fn save_revoke<'a>(&'a self, plan: &'a RevokePlan) -> SessionFuture<'a, SessionRow> {
        Box::pin(async move {
            check_revoke(plan)?;
            let mut rows = self.lock()?;
            let row = rows
                .iter_mut()
                .find(|row| row.id == plan.id)
                .ok_or_else(session_changed)?;
            if row.user_id != plan.user_id {
                return Err(session_changed());
            }
            if row.revoked_at.is_some() && row.version == plan.version {
                return Ok(row.clone());
            }
            if row.version.checked_add(1) != Some(plan.version) || row.revoked_at.is_some() {
                return Err(session_changed());
            }
            row.revoked_at = Some(plan.revoked_at);
            row.version = plan.version;
            Ok(row.clone())
        })
    }

    fn save_revoke_others<'a>(
        &'a self,
        plans: &'a [RevokePlan],
    ) -> SessionFuture<'a, Vec<SessionRow>> {
        Box::pin(async move {
            for plan in plans {
                check_revoke(plan)?;
            }
            let mut rows = self.lock()?;
            let mut seen = BTreeSet::new();
            for plan in plans {
                if !seen.insert(plan.id.as_str()) {
                    return Err(session_changed());
                }
                let row = rows
                    .iter()
                    .find(|row| row.id == plan.id)
                    .ok_or_else(session_changed)?;
                if row.user_id != plan.user_id {
                    return Err(session_changed());
                }
                if row.revoked_at.is_some() && row.version == plan.version {
                    continue;
                }
                if row.version.checked_add(1) != Some(plan.version) || row.revoked_at.is_some() {
                    return Err(session_changed());
                }
            }
            let mut saved = Vec::with_capacity(plans.len());
            for plan in plans {
                let row = rows
                    .iter_mut()
                    .find(|row| row.id == plan.id)
                    .ok_or_else(session_changed)?;
                if row.revoked_at.is_none() {
                    row.revoked_at = Some(plan.revoked_at);
                    row.version = plan.version;
                }
                saved.push(row.clone());
            }
            Ok(saved)
        })
    }

    fn save_renewal<'a>(&'a self, plan: &'a RenewPlan) -> SessionFuture<'a, SessionRow> {
        Box::pin(async move {
            check_renewal(plan)?;
            let mut rows = self.lock()?;
            let row = rows
                .iter_mut()
                .find(|row| row.id == plan.id)
                .ok_or_else(session_changed)?;
            if row.user_id != plan.user_id
                || row.version.checked_add(1) != Some(plan.version)
                || row.revoked_at.is_some()
            {
                return Err(session_changed());
            }
            row.expires_at = plan.expires_at;
            row.updated_at = plan.updated_at;
            row.version = plan.version;
            Ok(row.clone())
        })
    }
}
