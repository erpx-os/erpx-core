//! Native Ecommerce review-record application: the SQL-free read port
//! and the reply renderer.
//!
//! Composition injects the owner reader. The handler validates the
//! authorized scope, reads the one record row and owns the exact
//! `{record}` shape; an absent row keeps the retired
//! `ECOMMERCE_RECORD_NOT_FOUND` failure.

use crate::review::adapters::native_review_record::domain::{
    ReviewRecordScope, ReviewRow, not_found, project, unavailable, validate_scope,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{future::Future, pin::Pin};

pub type ReviewRecordFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait ReviewRecordRead: Send + Sync {
    fn record<'a>(
        &'a self,
        scope: &'a ReviewRecordScope,
    ) -> ReviewRecordFuture<'a, Option<ReviewRow>>;
}

/// Validate, read and render the one owner-executed review record row.
pub async fn read_review_record(
    reader: &dyn ReviewRecordRead,
    scope: &ReviewRecordScope,
) -> Result<Value, BusinessError> {
    validate_scope(scope)?;
    let row = reader.record(scope).await.map_err(|error| {
        if error.kind == FailureKind::InvalidInput || error.kind == FailureKind::NotFound {
            error
        } else {
            unavailable()
        }
    })?;
    let row = row.ok_or_else(not_found)?;
    let projected = project(&row.0, scope)?;
    Ok(json!({ "record": projected.0 }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::adapters::native_review_record::domain::{ReviewKind, unavailable};
    use std::sync::{Arc, Mutex};

    fn scope() -> ReviewRecordScope {
        ReviewRecordScope {
            kind: ReviewKind::Listing,
            record_id: "listing-1".to_owned(),
            company_id: "company-1".to_owned(),
        }
    }

    fn row() -> ReviewRow {
        ReviewRow(json!({
            "id": "listing-1",
            "channel_id": "channel-1",
            "status": "draft",
            "version": 2,
            "company_id": "company-1",
        }))
    }

    struct Fake {
        seen: Arc<Mutex<Vec<ReviewRecordScope>>>,
        result: Option<ReviewRow>,
    }

    impl ReviewRecordRead for Fake {
        fn record<'a>(
            &'a self,
            scope: &'a ReviewRecordScope,
        ) -> ReviewRecordFuture<'a, Option<ReviewRow>> {
            *self.seen.lock().unwrap() = vec![scope.clone()];
            let result = self.result.clone();
            Box::pin(async move { Ok(result) })
        }
    }

    #[tokio::test]
    async fn handler_pins_the_reply_shape_and_the_scope_binds() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reader = Fake {
            seen: seen.clone(),
            result: Some(row()),
        };
        let value = read_review_record(&reader, &scope()).await.unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![scope()]);
        assert_eq!(value["record"]["id"], json!("listing-1"));
        assert_eq!(value["record"]["company_id"], json!("company-1"));
        assert_eq!(value.as_object().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn absent_record_keeps_the_retired_not_found() {
        let reader = Fake {
            seen: Arc::new(Mutex::new(Vec::new())),
            result: None,
        };
        let error = read_review_record(&reader, &scope()).await.unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_RECORD_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
    }

    #[tokio::test]
    async fn handler_fails_closed_before_reading_on_bad_scope() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reader = Fake {
            seen: seen.clone(),
            result: Some(row()),
        };
        let bad = ReviewRecordScope {
            company_id: "bad id".to_owned(),
            ..scope()
        };
        let error = read_review_record(&reader, &bad).await.unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_REVIEW_RECORD_REQUEST_INVALID");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn reader_failure_maps_to_the_named_owner_error() {
        struct Broken;
        impl ReviewRecordRead for Broken {
            fn record<'a>(
                &'a self,
                _: &'a ReviewRecordScope,
            ) -> ReviewRecordFuture<'a, Option<ReviewRow>> {
                Box::pin(async { Err(unavailable()) })
            }
        }
        let error = read_review_record(&Broken, &scope()).await.unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_REVIEW_RECORD_UNAVAILABLE");
    }
}
