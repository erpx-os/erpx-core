//! The committed Quality read use case and its owner port.
//!
//! The router depends only on this trait. A committed read opens one Holding
//! pool connection, runs the owner's allow-listed statement and returns the
//! typed rows. There is no command, no receipt ledger, no caller-unit plan and
//! no TypeScript fallback on this path.
use super::domain::{self, QualityReadQuery};
use crate::application::quality::QualityActor;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type QualityReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub type QualityReadActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<QualityActor, BusinessError>> + Send + 'a>>;

pub trait QualityReadActorPort: Send + Sync {
    fn actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> QualityReadActorFuture<'a>;
}

pub struct FailClosedQualityReadActorPort;

impl QualityReadActorPort for FailClosedQualityReadActorPort {
    fn actor<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> QualityReadActorFuture<'a> {
        Box::pin(async { Err(domain::unavailable()) })
    }
}

/// A committed owner read port. The owner resolves the allow-listed kind,
/// executes the statement on its Holding pool and returns the typed rows.
pub trait QualityRead: Send + Sync {
    fn rows<'a>(&'a self, kind: &'a str, values: Vec<Value>) -> QualityReadFuture<'a, Vec<Value>>;
}

/// Run one admitted committed read. The kind is resolved against the owner
/// data registry again before the reader runs, so a registry change cannot
/// let an unlisted statement reach the database.
pub fn read_rows<'a, R: QualityRead + ?Sized>(
    reader: &'a R,
    query: &'a QualityReadQuery,
) -> QualityReadFuture<'a, Vec<Value>> {
    Box::pin(async move {
        let statement = crate::adapters::native_quality_read_sql::data_statement(&query.kind)
            .ok_or_else(domain::invalid)?;
        if query.values.len() != statement.bind_count {
            return Err(domain::invalid());
        }
        reader.rows(&query.kind, query.values.clone()).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_quality_read_sql::{RD_HOLD_EXISTS, RD_SPEC_EXISTS};
    use serde_json::json;
    use std::{
        sync::Mutex,
        task::{Context, Poll, Waker},
    };

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Default)]
    struct Stub {
        calls: Mutex<Vec<(String, Vec<Value>)>>,
    }

    impl QualityRead for Stub {
        fn rows<'a>(
            &'a self,
            kind: &'a str,
            values: Vec<Value>,
        ) -> QualityReadFuture<'a, Vec<Value>> {
            self.calls
                .lock()
                .expect("calls")
                .push((kind.to_owned(), values.clone()));
            Box::pin(async move { Ok(vec![json!({"hold_id": "hold-1"})]) })
        }
    }

    #[test]
    fn an_admitted_committed_read_reaches_the_owner_reader() {
        let stub = Stub::default();
        let query = QualityReadQuery {
            kind: RD_HOLD_EXISTS.to_owned(),
            values: vec![json!("hold-1"), json!("company")],
        };
        let rows = block_on(read_rows(&stub, &query));
        assert_eq!(rows.expect("rows"), vec![json!({"hold_id": "hold-1"})]);
        assert_eq!(
            stub.calls.lock().expect("calls").clone(),
            vec![(RD_HOLD_EXISTS.to_owned(), vec![json!("hold-1"), json!("company")])]
        );
    }

    #[test]
    fn an_unlisted_kind_never_reaches_the_owner_reader() {
        let stub = Stub::default();
        let query = QualityReadQuery {
            kind: RD_SPEC_EXISTS.to_owned(),
            values: vec![json!("spec-1"), json!("company"), json!("extra")],
        };
        let rows = block_on(read_rows(&stub, &query));
        assert_eq!(rows.unwrap_err().code, "QUALITY_NATIVE_READ_INVALID");
        assert!(stub.calls.lock().expect("calls").is_empty());
    }
}
