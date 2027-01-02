//! Native Ecommerce checkout-detail application: the SQL-free read port
//! and the reply renderer.
//!
//! Composition injects the owner reader. The handler validates the
//! authorized scope, reads the one checkout row and owns the exact
//! `{checkout}` shape; an absent row keeps the retired
//! `CHECKOUT_NOT_FOUND` failure.

use crate::checkout::adapters::native_checkout_detail::domain::{
    CheckoutDetailScope, CheckoutRow, not_found, project, unavailable, validate_scope,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{future::Future, pin::Pin};

pub type CheckoutDetailFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub trait CheckoutDetailRead: Send + Sync {
    fn checkout<'a>(
        &'a self,
        scope: &'a CheckoutDetailScope,
    ) -> CheckoutDetailFuture<'a, Option<CheckoutRow>>;
}

/// Validate, read and render the one owner-executed checkout row.
pub async fn read_checkout_detail(
    reader: &dyn CheckoutDetailRead,
    scope: &CheckoutDetailScope,
) -> Result<Value, BusinessError> {
    validate_scope(scope)?;
    let row = reader.checkout(scope).await.map_err(|error| {
        if error.kind == FailureKind::InvalidInput || error.kind == FailureKind::NotFound {
            error
        } else {
            unavailable()
        }
    })?;
    let row = row.ok_or_else(not_found)?;
    let projected = project(&row.0, &scope.checkout_id)?;
    Ok(json!({ "checkout": projected.0 }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkout::adapters::native_checkout_detail::domain::unavailable;
    use std::sync::{Arc, Mutex};

    fn scope() -> CheckoutDetailScope {
        CheckoutDetailScope {
            checkout_id: "checkout-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
        }
    }

    fn row() -> CheckoutRow {
        CheckoutRow(json!({
            "id": "checkout-1",
            "cart_id": "cart-1",
            "sales_order_id": "order-ecommerce-order-cart-1",
            "status": "submitted",
            "version": 1,
            "number": "SO-1",
            "order_state": "submitted",
        }))
    }

    struct Fake {
        seen: Arc<Mutex<Vec<CheckoutDetailScope>>>,
        result: Option<CheckoutRow>,
    }

    impl CheckoutDetailRead for Fake {
        fn checkout<'a>(
            &'a self,
            scope: &'a CheckoutDetailScope,
        ) -> CheckoutDetailFuture<'a, Option<CheckoutRow>> {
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
        let value = read_checkout_detail(&reader, &scope()).await.unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![scope()]);
        assert_eq!(value["checkout"]["id"], json!("checkout-1"));
        assert_eq!(value["checkout"]["order_state"], json!("submitted"));
        assert_eq!(value.as_object().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn absent_checkout_keeps_the_retired_not_found() {
        let reader = Fake {
            seen: Arc::new(Mutex::new(Vec::new())),
            result: None,
        };
        let error = read_checkout_detail(&reader, &scope()).await.unwrap_err();
        assert_eq!(error.code, "CHECKOUT_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
    }

    #[tokio::test]
    async fn handler_fails_closed_before_reading_on_bad_scope() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reader = Fake {
            seen: seen.clone(),
            result: Some(row()),
        };
        let bad = CheckoutDetailScope {
            branch_id: Some("bad id".to_owned()),
            ..scope()
        };
        let error = read_checkout_detail(&reader, &bad).await.unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_CHECKOUT_DETAIL_REQUEST_INVALID");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn reader_failure_maps_to_the_named_owner_error() {
        struct Broken;
        impl CheckoutDetailRead for Broken {
            fn checkout<'a>(
                &'a self,
                _: &'a CheckoutDetailScope,
            ) -> CheckoutDetailFuture<'a, Option<CheckoutRow>> {
                Box::pin(async { Err(unavailable()) })
            }
        }
        let error = read_checkout_detail(&Broken, &scope()).await.unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_CHECKOUT_DETAIL_UNAVAILABLE");
    }

    #[tokio::test]
    async fn downstream_payment_failure_never_emits_a_checkout() {
        // The detail read has no payment step of its own; a failure in the
        // downstream sales-order/payment read behind the port must surface
        // as the named owner unavailable error, never as a checkout payload.
        struct PaymentDown;
        impl CheckoutDetailRead for PaymentDown {
            fn checkout<'a>(
                &'a self,
                _: &'a CheckoutDetailScope,
            ) -> CheckoutDetailFuture<'a, Option<CheckoutRow>> {
                Box::pin(async {
                    Err(BusinessError::new(
                        FailureKind::Conflict,
                        "DOWNSTREAM_PAYMENT_FAILED",
                        "The downstream payment read failed.",
                    ))
                })
            }
        }
        let error = read_checkout_detail(&PaymentDown, &scope())
            .await
            .unwrap_err();
        assert_eq!(error.code, "ECOMMERCE_CHECKOUT_DETAIL_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }
}
