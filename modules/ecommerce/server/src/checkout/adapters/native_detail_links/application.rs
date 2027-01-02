//! Native Ecommerce checkout detail-link application: the SQL-free read port
//! and the reply renderer.
//!
//! Composition injects the owner reader. The handler validates the checkout
//! identity, projects the rows and owns the exact `{fulfillmentLinks,
//! returnLinks}` shape the retired TypeScript repository emitted.

use crate::checkout::adapters::native_detail_links::domain::{
    DetailLinkScope, DetailLinks, project, unavailable, validate_scope,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{future::Future, pin::Pin};

pub type DetailLinkFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait DetailLinkRead: Send + Sync {
    fn links<'a>(&'a self, scope: &'a DetailLinkScope) -> DetailLinkFuture<'a, DetailLinks>;
}

/// Validate, read and render the two owner-executed checkout link lists.
pub async fn read_detail_links(
    reader: &dyn DetailLinkRead,
    scope: &DetailLinkScope,
) -> Result<Value, BusinessError> {
    validate_scope(scope)?;
    let links = reader.links(scope).await.map_err(|error| {
        if error.kind == FailureKind::InvalidInput {
            error
        } else {
            unavailable()
        }
    })?;
    let links = project(links)?;
    let fulfillment = links
        .fulfillment
        .into_iter()
        .map(|row| row.0)
        .collect::<Vec<Value>>();
    let returns = links
        .returns
        .into_iter()
        .map(|row| row.0)
        .collect::<Vec<Value>>();
    Ok(json!({ "fulfillmentLinks": fulfillment, "returnLinks": returns }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkout::adapters::native_detail_links::domain::LinkRow;
    use std::sync::{Arc, Mutex};

    fn scope() -> DetailLinkScope {
        DetailLinkScope {
            checkout_id: "checkout-1".to_owned(),
            company_id: "company-1".to_owned(),
        }
    }

    struct Fake {
        seen: Arc<Mutex<Vec<DetailLinkScope>>>,
    }

    impl DetailLinkRead for Fake {
        fn links<'a>(&'a self, scope: &'a DetailLinkScope) -> DetailLinkFuture<'a, DetailLinks> {
            *self.seen.lock().unwrap() = vec![scope.clone()];
            Box::pin(async {
                Ok(DetailLinks {
                    fulfillment: vec![LinkRow(json!({
                        "id": "link-1",
                        "checkout_id": "checkout-1",
                        "fulfillment_id": "fulfillment-1",
                        "status": "confirmed",
                    }))],
                    returns: vec![LinkRow(json!({
                        "id": "return-link-1",
                        "checkout_id": "checkout-1",
                        "current_return_status": "approved",
                    }))],
                })
            })
        }
    }

    #[tokio::test]
    async fn handler_pins_the_retired_reply_shape_and_the_checkout_bind() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reader = Fake { seen: seen.clone() };
        let value = read_detail_links(&reader, &scope()).await.unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![scope()]);
        assert_eq!(
            value["fulfillmentLinks"][0]["fulfillment_id"],
            json!("fulfillment-1")
        );
        assert_eq!(
            value["returnLinks"][0]["current_return_status"],
            json!("approved")
        );
        assert_eq!(value.as_object().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn handler_fails_closed_before_reading_on_bad_identity() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reader = Fake { seen: seen.clone() };
        let bad = DetailLinkScope {
            checkout_id: "bad id".to_owned(),
            company_id: "company-1".to_owned(),
        };
        let error = read_detail_links(&reader, &bad).await.unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_DETAIL_LINKS_REQUEST_INVALID");
        let foreign = DetailLinkScope {
            checkout_id: "checkout-1".to_owned(),
            company_id: String::new(),
        };
        let error = read_detail_links(&reader, &foreign).await.unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_DETAIL_LINKS_REQUEST_INVALID");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn reader_failure_maps_to_the_named_owner_error() {
        struct Broken;
        impl DetailLinkRead for Broken {
            fn links<'a>(
                &'a self,
                _: &'a DetailLinkScope,
            ) -> DetailLinkFuture<'a, DetailLinks> {
                Box::pin(async { Err(unavailable()) })
            }
        }
        let error = read_detail_links(&Broken, &scope()).await.unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_DETAIL_LINKS_UNAVAILABLE");
    }
}
