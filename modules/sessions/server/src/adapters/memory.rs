use crate::application::session::{SessionFuture, SessionRepository};
use crate::domain::session::{RenewPlan, RevokePlan, SessionRow, session_changed, source_invalid};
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

    pub fn insert(&self, row: SessionRow) {
        if let Ok(mut rows) = self.rows.lock() {
            rows.push(row);
        }
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Vec<SessionRow>>, BusinessError> {
        self.rows.lock().map_err(|_| source_invalid())
    }
}

impl SessionRepository for MemorySessions {
    fn list_by_user<'a>(&'a self, user_id: &'a str) -> SessionFuture<'a, Vec<SessionRow>> {
        Box::pin(async move {
            let rows = self.lock()?;
            Ok(rows
                .iter()
                .filter(|row| row.user_id == user_id)
                .cloned()
                .collect())
        })
    }

    fn load_by_id<'a>(&'a self, id: &'a str) -> SessionFuture<'a, Option<SessionRow>> {
        Box::pin(async move {
            let rows = self.lock()?;
            Ok(rows.iter().find(|row| row.id == id).cloned())
        })
    }

    fn save_revoke<'a>(&'a self, plan: &'a RevokePlan) -> SessionFuture<'a, SessionRow> {
        Box::pin(async move {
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
            row.revoked_at = Some(plan.revoked_at);
            row.version = plan.version;
            Ok(row.clone())
        })
    }

    fn save_renewal<'a>(&'a self, plan: &'a RenewPlan) -> SessionFuture<'a, SessionRow> {
        Box::pin(async move {
            let mut rows = self.lock()?;
            let row = rows
                .iter_mut()
                .find(|row| row.id == plan.id)
                .ok_or_else(session_changed)?;
            if row.version.checked_add(1) != Some(plan.version) || row.revoked_at.is_some() {
                return Err(session_changed());
            }
            row.expires_at = plan.expires_at;
            row.updated_at = plan.updated_at;
            row.version = plan.version;
            Ok(row.clone())
        })
    }
}
