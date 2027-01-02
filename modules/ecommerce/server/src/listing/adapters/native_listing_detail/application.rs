//! Native Ecommerce listing-detail application: the SQL-free read port
//! and the reply renderer.
//!
//! Composition injects the owner reader. The handler validates the
//! authorized scope, reads the one listing row and owns the exact
//! `{listing}` shape; an absent row keeps the retired
//! `ECOMMERCE_SOURCE_NOT_FOUND` failure.

use crate::listing::adapters::native_listing_detail::domain::{
    ListingDetailScope, ListingRow, not_found, project, unavailable, validate_scope,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{future::Future, pin::Pin};

pub type ListingDetailFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait ListingDetailRead: Send + Sync {
    fn listing<'a>(
        &'a self,
        scope: &'a ListingDetailScope,
    ) -> ListingDetailFuture<'a, Option<ListingRow>>;
}

/// Validate, read and render the one owner-executed listing row.
pub async fn read_listing_detail(
    reader: &dyn ListingDetailRead,
    scope: &ListingDetailScope,
) -> Result<Value, BusinessError> {
    validate_scope(scope)?;
    let row = reader.listing(scope).await.map_err(|error| {
        if error.kind == FailureKind::InvalidInput || error.kind == FailureKind::NotFound {
            error
        } else {
            unavailable()
        }
    })?;
    let row = row.ok_or_else(not_found)?;
    let projected = project(&row.0, scope)?;
    Ok(json!({ "listing": projected.0 }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listing::adapters::native_listing_detail::domain::unavailable;
    use std::sync::{Arc, Mutex};

    fn scope() -> ListingDetailScope {
        ListingDetailScope {
            listing_id: "listing-1".to_owned(),
            company_id: "company-1".to_owned(),
        }
    }

    fn row() -> ListingRow {
        ListingRow(json!({
            "id": "listing-1",
            "channel_id": "channel-1",
            "status": "published",
            "channel_status": "active",
            "version": 2,
            "company_id": "company-1",
        }))
    }

    struct Fake {
        seen: Arc<Mutex<Vec<ListingDetailScope>>>,
        result: Option<ListingRow>,
    }

    impl ListingDetailRead for Fake {
        fn listing<'a>(
            &'a self,
            scope: &'a ListingDetailScope,
        ) -> ListingDetailFuture<'a, Option<ListingRow>> {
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
        let value = read_listing_detail(&reader, &scope()).await.unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![scope()]);
        assert_eq!(value["listing"]["id"], json!("listing-1"));
        assert_eq!(value["listing"]["channel_status"], json!("active"));
        assert_eq!(value.as_object().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn absent_listing_keeps_the_retired_not_found() {
        let reader = Fake {
            seen: Arc::new(Mutex::new(Vec::new())),
            result: None,
        };
        let error = read_listing_detail(&reader, &scope()).await.unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_SOURCE_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
    }

    #[tokio::test]
    async fn handler_fails_closed_before_reading_on_bad_scope() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reader = Fake {
            seen: seen.clone(),
            result: Some(row()),
        };
        let bad = ListingDetailScope {
            listing_id: "bad id".to_owned(),
            ..scope()
        };
        let error = read_listing_detail(&reader, &bad).await.unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_LISTING_DETAIL_REQUEST_INVALID");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn reader_failure_maps_to_the_named_owner_error() {
        struct Broken;
        impl ListingDetailRead for Broken {
            fn listing<'a>(
                &'a self,
                _: &'a ListingDetailScope,
            ) -> ListingDetailFuture<'a, Option<ListingRow>> {
                Box::pin(async { Err(unavailable()) })
            }
        }
        let error = read_listing_detail(&Broken, &scope()).await.unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_LISTING_DETAIL_UNAVAILABLE");
    }
}
