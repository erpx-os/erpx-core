use crate::application::session::{SessionFuture, SessionRepository};
use crate::domain::session::{
    MAX_VERSION, RenewPlan, RevokePlan, SessionRow, session_changed, session_invalid,
    source_invalid, valid_id, validate_actor, validate_row,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, SessionLock, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::Row;
use std::collections::BTreeSet;

pub const COLUMNS: &str =
    "id,user_id,created_at,updated_at,expires_at,absolute_expires_at,revoked_at,version,user_agent";
pub const SCHEMA_SQL: &str = "\
CREATE TABLE IF NOT EXISTS sessions (\
id TEXT PRIMARY KEY CHECK(id<>'' AND char_length(id)<=200 AND id~'^[A-Za-z0-9._:-]+$'),\
user_id TEXT NOT NULL CHECK(user_id<>''),\
created_at BIGINT NOT NULL CHECK(created_at>0),\
updated_at BIGINT NOT NULL CHECK(updated_at>0),\
expires_at BIGINT NOT NULL CHECK(expires_at>0),\
absolute_expires_at BIGINT NOT NULL CHECK(absolute_expires_at>0),\
revoked_at BIGINT CHECK(revoked_at IS NULL OR revoked_at>0),\
version BIGINT NOT NULL CHECK(version>=1 AND version<=9007199254740991),\
user_agent TEXT CHECK(user_agent IS NULL OR char_length(user_agent)<=1024));\
CREATE INDEX IF NOT EXISTS sessions_user_idx ON sessions(user_id,created_at DESC,id)";
pub const SQL_LIST: &str = "SELECT id,user_id,created_at,updated_at,expires_at,absolute_expires_at,revoked_at,version,user_agent FROM sessions WHERE user_id=$1 ORDER BY created_at DESC,id ASC";
pub const SQL_LOAD: &str = "SELECT id,user_id,created_at,updated_at,expires_at,absolute_expires_at,revoked_at,version,user_agent FROM sessions WHERE id=$1";
pub const SQL_INSERT: &str = "INSERT INTO sessions(id,user_id,created_at,updated_at,expires_at,absolute_expires_at,revoked_at,version,user_agent) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING id,user_id,created_at,updated_at,expires_at,absolute_expires_at,revoked_at,version,user_agent";
pub const SQL_REVOKE: &str = "UPDATE sessions SET revoked_at=$3,version=$4 WHERE id=$1 AND user_id=$2 AND version=$5 AND revoked_at IS NULL RETURNING id,user_id,created_at,updated_at,expires_at,absolute_expires_at,revoked_at,version,user_agent";
pub const SQL_RENEW: &str = "UPDATE sessions SET expires_at=$2,updated_at=$3,version=$4 WHERE id=$1 AND version=$5 AND revoked_at IS NULL RETURNING id,user_id,created_at,updated_at,expires_at,absolute_expires_at,revoked_at,version,user_agent";

pub struct PgSessions {
    unit: PgUnitOfWork,
}

impl PgSessions {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            unit: PgUnitOfWork::new(pool),
        }
    }

    pub async fn ensure_schema(&self) -> Result<(), BusinessError> {
        self.unit
            .run_once(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    sqlx::raw_sql(SCHEMA_SQL).execute(&mut *connection).await?;
                    Ok(())
                })
            })
            .await
            .map_err(map)
    }

    pub async fn insert(&self, row: &SessionRow) -> Result<SessionRow, BusinessError> {
        SessionRepository::save_new(self, row).await
    }
}

fn map(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => source_invalid(),
    }
}

fn from_row(row: &sqlx::postgres::PgRow) -> Result<SessionRow, PgTransactionError<BusinessError>> {
    Ok(SessionRow {
        id: row.try_get("id").map_err(|_| source_invalid())?,
        user_id: row.try_get("user_id").map_err(|_| source_invalid())?,
        created_at: row.try_get("created_at").map_err(|_| source_invalid())?,
        updated_at: row.try_get("updated_at").map_err(|_| source_invalid())?,
        expires_at: row.try_get("expires_at").map_err(|_| source_invalid())?,
        absolute_expires_at: row
            .try_get("absolute_expires_at")
            .map_err(|_| source_invalid())?,
        revoked_at: row.try_get("revoked_at").map_err(|_| source_invalid())?,
        version: row.try_get("version").map_err(|_| source_invalid())?,
        user_agent: row.try_get("user_agent").map_err(|_| source_invalid())?,
    })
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

fn check_revokes(plans: &[RevokePlan]) -> Result<(), BusinessError> {
    for plan in plans {
        check_revoke(plan)?;
    }
    let mut seen = BTreeSet::new();
    for plan in plans {
        if !seen.insert(plan.id.as_str()) {
            return Err(session_changed());
        }
    }
    Ok(())
}

fn check_renewal(plan: &RenewPlan) -> Result<(), BusinessError> {
    if !valid_id(&plan.id)
        || !(2..=MAX_VERSION).contains(&plan.version)
        || plan.expires_at < 1
        || plan.updated_at < 1
    {
        return Err(session_invalid());
    }
    Ok(())
}

impl SessionRepository for PgSessions {
    fn save_new<'a>(&'a self, row: &'a SessionRow) -> SessionFuture<'a, SessionRow> {
        Box::pin(async move {
            validate_row(row)?;
            let row = row.clone();
            self.unit
                .run_once(TransactionOptions::default(), |connection| {
                    let row = row.clone();
                    Box::pin(async move {
                        let stored = sqlx::query(SQL_INSERT)
                            .bind(&row.id)
                            .bind(&row.user_id)
                            .bind(row.created_at)
                            .bind(row.updated_at)
                            .bind(row.expires_at)
                            .bind(row.absolute_expires_at)
                            .bind(row.revoked_at)
                            .bind(row.version)
                            .bind(&row.user_agent)
                            .fetch_one(&mut *connection)
                            .await?;
                        from_row(&stored)
                    })
                })
                .await
                .map_err(map)
        })
    }

    fn list_by_user<'a>(&'a self, user_id: &'a str) -> SessionFuture<'a, Vec<SessionRow>> {
        let actor = validate_actor(user_id);
        Box::pin(async move {
            let actor = actor?;
            self.unit
                .run(TransactionOptions::default(), |connection| {
                    let actor = actor.clone();
                    Box::pin(async move {
                        let rows = sqlx::query(SQL_LIST)
                            .bind(actor.as_str())
                            .fetch_all(&mut *connection)
                            .await?;
                        rows.iter().map(from_row).collect()
                    })
                })
                .await
                .map_err(map)
        })
    }

    fn load_by_id<'a>(&'a self, id: &'a str) -> SessionFuture<'a, Option<SessionRow>> {
        let id = id.to_owned();
        Box::pin(async move {
            self.unit
                .run(TransactionOptions::default(), |connection| {
                    let id = id.clone();
                    Box::pin(async move {
                        let row = sqlx::query(SQL_LOAD)
                            .bind(id.as_str())
                            .fetch_optional(&mut *connection)
                            .await?;
                        row.as_ref().map(from_row).transpose()
                    })
                })
                .await
                .map_err(map)
        })
    }

    fn save_revoke<'a>(&'a self, plan: &'a RevokePlan) -> SessionFuture<'a, SessionRow> {
        Box::pin(async move {
            check_revoke(plan)?;
            let plan = plan.clone();
            self.unit
                .run_once(
                    TransactionOptions {
                        session_lock: Some(SessionLock {
                            namespace: "sessions".to_owned(),
                            key: plan.id.clone(),
                        }),
                        prefer_indexed_reads: false,
                    },
                    |connection| {
                        let plan = plan.clone();
                        Box::pin(async move {
                            let row = sqlx::query(SQL_REVOKE)
                                .bind(&plan.id)
                                .bind(&plan.user_id)
                                .bind(plan.revoked_at)
                                .bind(plan.version)
                                .bind(plan.version - 1)
                                .fetch_optional(&mut *connection)
                                .await?;
                            let row = row.ok_or_else(session_changed)?;
                            from_row(&row)
                        })
                    },
                )
                .await
                .map_err(map)
        })
    }

    fn save_revoke_others<'a>(
        &'a self,
        plans: &'a [RevokePlan],
    ) -> SessionFuture<'a, Vec<SessionRow>> {
        Box::pin(async move {
            check_revokes(plans)?;
            if plans.is_empty() {
                return Ok(Vec::new());
            }
            let plans = plans.to_vec();
            self.unit
                .run_once(TransactionOptions::default(), |connection| {
                    let plans = plans.clone();
                    Box::pin(async move {
                        let mut saved = Vec::with_capacity(plans.len());
                        for plan in &plans {
                            let row = sqlx::query(SQL_REVOKE)
                                .bind(&plan.id)
                                .bind(&plan.user_id)
                                .bind(plan.revoked_at)
                                .bind(plan.version)
                                .bind(plan.version - 1)
                                .fetch_optional(&mut *connection)
                                .await?;
                            let row = row.ok_or_else(session_changed)?;
                            saved.push(from_row(&row)?);
                        }
                        Ok(saved)
                    })
                })
                .await
                .map_err(map)
        })
    }

    fn save_renewal<'a>(&'a self, plan: &'a RenewPlan) -> SessionFuture<'a, SessionRow> {
        Box::pin(async move {
            check_renewal(plan)?;
            let plan = plan.clone();
            self.unit
                .run_once(
                    TransactionOptions {
                        session_lock: Some(SessionLock {
                            namespace: "sessions".to_owned(),
                            key: plan.id.clone(),
                        }),
                        prefer_indexed_reads: false,
                    },
                    |connection| {
                        let plan = plan.clone();
                        Box::pin(async move {
                            let row = sqlx::query(SQL_RENEW)
                                .bind(&plan.id)
                                .bind(plan.expires_at)
                                .bind(plan.updated_at)
                                .bind(plan.version)
                                .bind(plan.version - 1)
                                .fetch_optional(&mut *connection)
                                .await?;
                            let row = row.ok_or_else(session_changed)?;
                            from_row(&row)
                        })
                    },
                )
                .await
                .map_err(map)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn revoke_plan() -> RevokePlan {
        RevokePlan {
            id: "s-1".to_owned(),
            user_id: "user-1".to_owned(),
            version: 2,
            revoked_at: 1_700_000_000_000,
        }
    }

    fn renew_plan() -> RenewPlan {
        RenewPlan {
            id: "s-1".to_owned(),
            expires_at: 1_700_003_600_000,
            updated_at: 1_700_000_000_000,
            version: 2,
        }
    }

    #[test]
    fn schema_pins_domain_bounds() {
        assert!(SCHEMA_SQL.contains("CREATE TABLE IF NOT EXISTS sessions"));
        assert!(SCHEMA_SQL.contains("id~'^[A-Za-z0-9._:-]+$'"));
        assert!(SCHEMA_SQL.contains("version>=1 AND version<=9007199254740991"));
        assert!(SCHEMA_SQL.contains("char_length(user_agent)<=1024"));
        assert!(SCHEMA_SQL.contains("sessions_user_idx ON sessions(user_id,created_at DESC,id)"));
    }

    #[test]
    fn columns_match_session_row_fields() {
        let columns: Vec<&str> = COLUMNS.split(',').collect();
        assert_eq!(
            columns,
            vec![
                "id",
                "user_id",
                "created_at",
                "updated_at",
                "expires_at",
                "absolute_expires_at",
                "revoked_at",
                "version",
                "user_agent"
            ]
        );
    }

    #[test]
    fn list_sql_scopes_to_owner_only() {
        assert!(SQL_LIST.contains(COLUMNS));
        assert!(SQL_LOAD.contains(COLUMNS));
        assert!(SQL_INSERT.contains(COLUMNS));
        assert!(SQL_REVOKE.contains(COLUMNS));
        assert!(SQL_RENEW.contains(COLUMNS));
        assert_eq!(SQL_LIST.matches('$').count(), 1);
        assert!(SQL_LIST.contains("WHERE user_id=$1"));
        assert!(SQL_LIST.contains("ORDER BY created_at DESC,id ASC"));
    }

    #[test]
    fn load_sql_selects_by_id_only() {
        assert_eq!(SQL_LOAD.matches('$').count(), 1);
        assert!(SQL_LOAD.contains("WHERE id=$1"));
    }

    #[test]
    fn revoke_sql_guards_owner_expected_version_and_revoked() {
        assert_eq!(SQL_REVOKE.matches('$').count(), 5);
        assert!(SQL_REVOKE.contains("revoked_at=$3"));
        assert!(SQL_REVOKE.contains("version=$4"));
        assert!(SQL_REVOKE.contains("id=$1 AND user_id=$2 AND version=$5"));
        assert!(SQL_REVOKE.contains("revoked_at IS NULL"));
        assert!(SQL_REVOKE.contains("RETURNING "));
    }

    #[test]
    fn renew_sql_guards_expected_version_and_revoked_without_owner() {
        assert_eq!(SQL_RENEW.matches('$').count(), 5);
        assert!(SQL_RENEW.contains("expires_at=$2"));
        assert!(SQL_RENEW.contains("updated_at=$3"));
        assert!(SQL_RENEW.contains("version=$4"));
        assert!(SQL_REVOKE.contains("WHERE id=$1 AND user_id=$2"));
        assert!(SQL_RENEW.contains("WHERE id=$1 AND version=$5"));
        assert!(SQL_RENEW.contains("revoked_at IS NULL"));
        assert!(!SQL_RENEW.contains("user_id=$"));
    }

    #[test]
    fn insert_sql_binds_nine_columns_and_returns_row() {
        assert_eq!(SQL_INSERT.matches('$').count(), 9);
        assert!(SQL_INSERT.contains("INSERT INTO sessions("));
        assert!(SQL_INSERT.contains("VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"));
        assert!(SQL_INSERT.contains("RETURNING "));
    }

    #[test]
    fn revoke_plan_validation_accepts_only_next_version_plans() {
        assert!(check_revoke(&revoke_plan()).is_ok());
        let mut bad = revoke_plan();
        bad.version = 1;
        assert_eq!(check_revoke(&bad).unwrap_err().code, "SESSION_INVALID");
        let mut bad = revoke_plan();
        bad.version = MAX_VERSION + 1;
        assert_eq!(check_revoke(&bad).unwrap_err().code, "SESSION_INVALID");
        let mut bad = revoke_plan();
        bad.revoked_at = 0;
        assert_eq!(check_revoke(&bad).unwrap_err().code, "SESSION_INVALID");
        let mut bad = revoke_plan();
        bad.id = "bad id".to_owned();
        assert_eq!(check_revoke(&bad).unwrap_err().code, "SESSION_INVALID");
        let mut bad = revoke_plan();
        bad.user_id = String::new();
        assert_eq!(check_revoke(&bad).unwrap_err().code, "SESSION_INVALID");
    }

    #[test]
    fn revoke_others_plan_validation_covers_every_plan() {
        assert!(check_revokes(&[]).is_ok());
        assert_eq!(
            check_revokes(&[revoke_plan(), revoke_plan()]).unwrap_err().code,
            "SESSION_CHANGED"
        );
        let mut bad = RevokePlan {
            id: "s-2".to_owned(),
            user_id: "user-1".to_owned(),
            version: 1,
            revoked_at: 1_700_000_000_000,
        };
        assert_eq!(
            check_revokes(&[revoke_plan(), bad.clone()]).unwrap_err().code,
            "SESSION_INVALID"
        );
        bad.version = 2;
        bad.user_id = String::new();
        assert_eq!(
            check_revokes(&[revoke_plan(), bad]).unwrap_err().code,
            "SESSION_INVALID"
        );
    }

    #[test]
    fn renewal_plan_validation_accepts_only_next_version_plans() {
        assert!(check_renewal(&renew_plan()).is_ok());
        let mut bad = renew_plan();
        bad.version = 1;
        assert_eq!(check_renewal(&bad).unwrap_err().code, "SESSION_INVALID");
        let mut bad = renew_plan();
        bad.expires_at = 0;
        assert_eq!(check_renewal(&bad).unwrap_err().code, "SESSION_INVALID");
        let mut bad = renew_plan();
        bad.updated_at = 0;
        assert_eq!(check_renewal(&bad).unwrap_err().code, "SESSION_INVALID");
        let mut bad = renew_plan();
        bad.id = String::new();
        assert_eq!(check_renewal(&bad).unwrap_err().code, "SESSION_INVALID");
    }
}
