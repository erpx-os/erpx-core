use super::{
    PersistenceError,
    pool::{DatabasePool, SessionLease},
};
use sqlx::{Connection, PgConnection};
use std::{future::Future, pin::Pin, time::Duration};

#[derive(Clone, Debug)]
pub struct SessionLock {
    pub namespace: String,
    pub key: String,
}
#[derive(Clone, Debug, Default)]
pub struct TransactionOptions {
    pub session_lock: Option<SessionLock>,
    pub prefer_indexed_reads: bool,
}
#[derive(Debug)]
pub enum PgTransactionError<E> {
    Persistence(PersistenceError),
    Business(E),
}
impl<E> From<sqlx::Error> for PgTransactionError<E> {
    fn from(e: sqlx::Error) -> Self {
        Self::Persistence(e.into())
    }
}
impl<E> From<PersistenceError> for PgTransactionError<E> {
    fn from(e: PersistenceError) -> Self {
        Self::Persistence(e)
    }
}
impl From<erpx_platform_shared_server::public::BusinessError>
    for PgTransactionError<erpx_platform_shared_server::public::BusinessError>
{
    fn from(error: erpx_platform_shared_server::public::BusinessError) -> Self {
        Self::Business(error)
    }
}
fn commit_err(error: sqlx::Error) -> PersistenceError {
    if error.as_database_error().is_some() {
        error.into()
    } else {
        PersistenceError::new("TRANSACTION_COMMIT_AMBIGUOUS")
    }
}
fn can_retry<T, E>(result: &Result<T, PgTransactionError<E>>) -> bool {
    matches!(result, Err(PgTransactionError::Persistence(e)) if e.retryable())
}
pub type PgWorkFuture<'c, T, E> =
    Pin<Box<dyn Future<Output = Result<T, PgTransactionError<E>>> + Send + 'c>>;
#[derive(Clone)]
pub struct PgUnitOfWork {
    pool: DatabasePool,
}
impl PgUnitOfWork {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
    /// The callback may execute four times. External effects belong in a durable outbox.
    /// Returned values cannot borrow this transaction or its leased connection.
    pub async fn run<T: Send + 'static, E: Send + 'static, F>(
        &self,
        options: TransactionOptions,
        action: F,
    ) -> Result<T, PgTransactionError<E>>
    where
        F: for<'c> FnMut(&'c mut PgConnection) -> PgWorkFuture<'c, T, E> + Send,
    {
        let mut action = action;
        self.execute(options, 4, &mut (), move |connection, _| action(connection))
            .await
    }
    /// Borrow an already-held read connection or other request context during
    /// each attempt. The context must outlive all attempts and remain read-only
    /// across retries.
    pub async fn run_with_context<T: Send + 'static, E: Send + 'static, C: Send, F>(
        &self,
        options: TransactionOptions,
        context: &mut C,
        action: F,
    ) -> Result<T, PgTransactionError<E>>
    where
        F: for<'c> FnMut(&'c mut PgConnection, &'c mut C) -> PgWorkFuture<'c, T, E> + Send,
    {
        self.execute(options, 4, context, action).await
    }

    pub async fn run_with_control<T: Send + 'static, E: Send + 'static, F>(
        &self,
        options: TransactionOptions,
        control: &mut PgConnection,
        writes_control: bool,
        action: F,
    ) -> Result<T, PgTransactionError<E>>
    where
        F: for<'c> FnMut(&'c mut PgConnection, &'c mut PgConnection) -> PgWorkFuture<'c, T, E>
            + Send,
    {
        let attempts = if writes_control { 1 } else { 4 };
        self.execute(options, attempts, control, action).await
    }

    /// A Control write surrounding committed Holding effects must never replay
    /// its callback or commit attempt. Serialization/deadlock errors are returned
    /// unchanged for the caller's explicit resumable protocol.
    pub async fn run_once<T: Send + 'static, E: Send + 'static, F>(
        &self,
        options: TransactionOptions,
        action: F,
    ) -> Result<T, PgTransactionError<E>>
    where
        F: for<'c> FnOnce(&'c mut PgConnection) -> PgWorkFuture<'c, T, E> + Send,
    {
        let mut action = Some(action);
        self.execute(options, 1, &mut (), move |connection, _| {
            match action.take() {
                Some(action) => action(connection),
                None => Box::pin(async {
                    Err(PersistenceError::new("TRANSACTION_CALLBACK_REPLAY_REFUSED").into())
                }),
            }
        })
        .await
    }
    async fn execute<T: Send + 'static, E: Send + 'static, C: Send, F>(
        &self,
        options: TransactionOptions,
        attempts: usize,
        context: &mut C,
        mut action: F,
    ) -> Result<T, PgTransactionError<E>>
    where
        F: for<'c> FnMut(&'c mut PgConnection, &'c mut C) -> PgWorkFuture<'c, T, E> + Send,
    {
        if options.session_lock.as_ref().is_some_and(|l| {
            l.namespace.is_empty()
                || l.namespace.len() > 100
                || l.key.is_empty()
                || l.key.len() > 200
        }) {
            return Err(PersistenceError::new("INVALID_TRANSACTION_SESSION_LOCK").into());
        }
        for attempt in 0..attempts {
            let _turn = match &options.session_lock {
                Some(lock) => Some(self.pool.turn(&lock.namespace, &lock.key).await?),
                None => None,
            };
            let mut lease = SessionLease::acquire(&self.pool).await?;
            if let Some(lock) = &options.session_lock {
                sqlx::query("SELECT pg_advisory_lock(hashtext($1),hashtext($2))")
                    .bind(&lock.namespace)
                    .bind(&lock.key)
                    .execute(lease.connection())
                    .await?;
            }
            let (result, done) = async {
                let mut tx = match lease
                    .connection()
                    .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                    .await
                {
                    Ok(tx) => tx,
                    Err(error) => return (Err(error.into()), false),
                };
                if options.prefer_indexed_reads {
                    if let Err(error) = sqlx::query("SET LOCAL enable_seqscan=off")
                        .execute(&mut *tx)
                        .await
                    {
                        return (Err(error.into()), false);
                    }
                }
                match action(&mut tx, context).await {
                    Ok(value) => match tx.commit().await {
                        Ok(()) => (Ok(value), true),
                        Err(error) => (Err(commit_err(error).into()), false),
                    },
                    Err(error) => {
                        let rolled_back = tx.rollback().await.is_ok();
                        (Err(error), rolled_back)
                    }
                }
            }
            .await;
            let unlocked = match &options.session_lock {
                Some(lock) => {
                    sqlx::query_scalar::<_, bool>(
                        "SELECT pg_advisory_unlock(hashtext($1),hashtext($2))",
                    )
                    .bind(&lock.namespace)
                    .bind(&lock.key)
                    .fetch_one(lease.connection())
                    .await
                }
                None => Ok(true),
            };
            if done && matches!(unlocked, Ok(true)) {
                lease.dirty = false;
            }
            let retry = can_retry(&result) && attempt + 1 < attempts;
            drop(lease);
            drop(_turn);
            if !retry {
                return result;
            }
            tokio::time::sleep(Duration::from_millis(10 * (1 << attempt))).await;
        }
        unreachable!("the final attempt always returns")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_commit_is_not_retryable() {
        let error = commit_err(sqlx::Error::Io(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "commit response lost",
        )));
        assert_eq!(error.code, "TRANSACTION_COMMIT_AMBIGUOUS");
        assert!(!error.retryable());
        let result: Result<(), PgTransactionError<&str>> =
            Err(PgTransactionError::Persistence(error));
        assert!(!can_retry(&result));
    }
    #[test]
    fn pool_closed_commit_is_not_retryable() {
        let error = commit_err(sqlx::Error::PoolClosed);
        assert_eq!(error.code, "TRANSACTION_COMMIT_AMBIGUOUS");
        assert!(!error.retryable());
    }
    #[test]
    fn business_error_after_write_is_not_retryable() {
        let result: Result<(), PgTransactionError<&str>> =
            Err(PgTransactionError::Business("validation"));
        assert!(!can_retry(&result));
    }
    #[test]
    fn serialization_failure_is_retryable() {
        let result: Result<(), PgTransactionError<&str>> = Err(PgTransactionError::Persistence(
            PersistenceError::serialization_failure("TEST_SER"),
        ));
        assert!(can_retry(&result));
    }
}
