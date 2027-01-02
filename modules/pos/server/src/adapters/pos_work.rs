//! PostgreSQL adapter for the POS work-queue read.
//!
//! Executes the four retired approval-queue owner plans
//! ([`POS_READPOSCASHMOVEMENTS2_242`], [`POS_READPOSREFUNDS3_230`],
//! [`POS_READPOSSHIFTS1_236`], [`POS_READPOSJOBS1_245`]) on the
//! caller's already-open serializable Holding transaction — the
//! same statements the retained TypeScript `posWork` ran through
//! the native owner-write transport. No SQL is duplicated here:
//! each statement (and its serializable guard) is resolved through
//! [`owner_write_statement`] and only its `?` markers are converted
//! to Postgres positional binds. The caller owns the transaction;
//! this adapter never commits. Job rows are read only for a
//! Company-wide actor, mirroring the retained `branch ? [] : jobs`.
//! Rows return in retained presentation order: cash, refunds,
//! shifts, jobs.

use crate::adapters::owner_writes::{
    POS_READPOSCASHMOVEMENTS2_242, POS_READPOSJOBS1_245, POS_READPOSREFUNDS3_230,
    POS_READPOSSHIFTS1_236, owner_write_statement,
};
use crate::application::pos_work::{PosWorkFuture, PosWorkRead};
use crate::domain::pos_work::{PosWorkRow, source_invalid_work};
use crate::domain::read::PosReadActor;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Convert the owner plan's `?` markers to Postgres `$n` binds, in
/// placeholder order. No approval-queue statement contains a literal
/// `?` beyond these markers.
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut chunks = sql.split('?');
    if let Some(first) = chunks.next() {
        out.push_str(first);
        for (index, chunk) in chunks.enumerate() {
            out.push_str(&format!("${}", index + 1));
            out.push_str(chunk);
        }
    }
    out
}

fn bind<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    values: &'q [Value],
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Null => query.bind(None::<&str>),
            Value::Bool(flag) => query.bind(*flag),
            Value::Number(number) => query.bind(number.as_i64()),
            other => panic!("unsupported POS work bind: {other:?}"),
        };
    }
    query
}

pub struct PgPosWork<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgPosWork<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("POS_WORK_TRANSACTION_REQUIRED").into());
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(PersistenceError::new("POS_WORK_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    async fn fetch(
        &mut self,
        actor: &PosReadActor,
        kind: &str,
        values: Vec<Value>,
    ) -> Result<Vec<sqlx::postgres::PgRow>, Error> {
        let statement =
            owner_write_statement(self.connection, actor.company_id(), kind, values).await?;
        bind(
            sqlx::query(AssertSqlSafe(positional(&statement.sql))),
            &statement.values,
        )
        .fetch_all(&mut *self.connection)
        .await
        .map_err(Error::from)
    }

    fn scoped(actor: &PosReadActor) -> Vec<Value> {
        let branch = actor.branch_id().map_or(Value::Null, |value| {
            Value::String(value.as_str().to_owned())
        });
        vec![
            Value::String(actor.company_id().as_str().to_owned()),
            branch.clone(),
            branch,
            Value::String(actor.user_id().to_owned()),
        ]
    }

    async fn rows(&mut self, actor: &PosReadActor) -> Result<Vec<PosWorkRow>, Error> {
        self.ready().await?;
        let scoped = Self::scoped(actor);
        let mut out = Vec::new();
        for raw in self
            .fetch(actor, POS_READPOSCASHMOVEMENTS2_242, scoped.clone())
            .await?
        {
            let row = (|| -> Result<PosWorkRow, sqlx::Error> {
                Ok(PosWorkRow::Cash {
                    id: raw.try_get("id")?,
                    reason: raw.try_get("reason")?,
                    created_at: raw.try_get("created_at")?,
                })
            })();
            out.push(row.map_err(Error::from)?);
        }
        for raw in self
            .fetch(actor, POS_READPOSREFUNDS3_230, scoped.clone())
            .await?
        {
            let row = (|| -> Result<PosWorkRow, sqlx::Error> {
                Ok(PosWorkRow::Refund {
                    id: raw.try_get("id")?,
                    reason: raw.try_get("reason")?,
                    state: raw.try_get("state")?,
                    created_at: raw.try_get("created_at")?,
                })
            })();
            out.push(row.map_err(Error::from)?);
        }
        for raw in self.fetch(actor, POS_READPOSSHIFTS1_236, scoped).await? {
            let row = (|| -> Result<PosWorkRow, sqlx::Error> {
                Ok(PosWorkRow::Shift {
                    id: raw.try_get("id")?,
                    state: raw.try_get("state")?,
                    variance_minor: raw.try_get("variance_minor")?,
                    closed_at: raw.try_get("closed_at")?,
                })
            })();
            out.push(row.map_err(Error::from)?);
        }
        // Retained `branch ? [] : readPosJobs1`: exception jobs are a
        // Company-wide queue only.
        if actor.branch_id().is_none() {
            let jobs = vec![Value::String(actor.company_id().as_str().to_owned())];
            for raw in self.fetch(actor, POS_READPOSJOBS1_245, jobs).await? {
                let row = (|| -> Result<PosWorkRow, sqlx::Error> {
                    Ok(PosWorkRow::Job {
                        id: raw.try_get("id")?,
                        state: raw.try_get("state")?,
                        last_error: raw.try_get("last_error")?,
                        created_at: raw.try_get("created_at")?,
                    })
                })();
                out.push(row.map_err(Error::from)?);
            }
        }
        for row in &out {
            row.validate_source().map_err(Error::from)?;
        }
        Ok(out)
    }
}

impl PosWorkRead for PgPosWork<'_> {
    fn work_rows<'a>(&'a mut self, actor: &'a PosReadActor) -> PosWorkFuture<'a, Vec<PosWorkRow>> {
        Box::pin(async move {
            match self.rows(actor).await {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid_work()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::owner_writes::supported;

    #[test]
    fn resolver_pins_the_four_registered_work_plans() {
        for kind in [
            POS_READPOSCASHMOVEMENTS2_242,
            POS_READPOSREFUNDS3_230,
            POS_READPOSSHIFTS1_236,
            POS_READPOSJOBS1_245,
        ] {
            assert!(supported(kind), "work plan must stay registered: {kind}");
        }
        assert!(!supported("pos_work_missing"));
    }

    #[test]
    fn positional_conversion_numbers_every_placeholder_in_order() {
        assert_eq!(
            positional(
                "SELECT * FROM pos_refunds WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND requested_by<>?"
            ),
            "SELECT * FROM pos_refunds WHERE company_id=$1 AND ($2::text IS NULL OR branch_id=$3) AND requested_by<>$4"
        );
        assert_eq!(positional("SELECT 1"), "SELECT 1");
        assert_eq!(positional("?"), "$1");
    }

    #[test]
    fn scoped_binds_company_branch_twice_then_viewer() {
        let actor = PosReadActor {
            user_id: "bob".into(),
            company_id: erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
            branch_id: Some(erpx_platform_shared_server::public::RecordId::new("branch").unwrap()),
            department_id: None,
            permissions: vec!["pos.approve".into()],
            modules: vec!["pos".into()],
            expires_at: i64::MAX,
        };
        assert_eq!(
            PgPosWork::scoped(&actor),
            vec![
                Value::String("company".into()),
                Value::String("branch".into()),
                Value::String("branch".into()),
                Value::String("bob".into()),
            ]
        );
        let wide = PosReadActor {
            branch_id: None,
            ..actor
        };
        assert_eq!(
            PgPosWork::scoped(&wide),
            vec![
                Value::String("company".into()),
                Value::Null,
                Value::Null,
                Value::String("bob".into()),
            ]
        );
    }
}
