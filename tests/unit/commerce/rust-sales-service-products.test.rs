//! Focused owner test for the native Commerce Sales service-product catalogue.
//! Pins the strict TS schema successor and the HTTP router target contract.

use erpx_commerce_server::public::sales_service_products::parse_sales_service_product;
use erpx_commerce_server::public::sales_service_products_http::{
    SalesServiceProductsHttpBackend, SalesServiceProductsHttpFuture,
    SalesServiceProductsHttpRequest, SalesServiceProductsHttpTarget,
    commerce_sales_service_products_http_router,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::sync::Arc;

fn raw() -> Value {
    json!({"itemType":"service","sku":"SVC-1","name":"Support","price":"10.00"})
}

#[test]
fn parses_service_only_product_with_defaults() {
    let v = parse_sales_service_product(&raw()).expect("service product");
    assert_eq!(v.sku, "SVC-1");
    assert_eq!(v.unit, "each");
    assert_eq!(v.status, "active");
    assert_eq!(v.price_minor, 1000);
    assert_eq!(v.tax_bps, 0);
}

#[test]
fn rejects_stock_tracking_and_version_bearing_products() {
    for patch in [
        json!({"itemType":"stock"}),
        json!({"trackingMode":"lot"}),
        json!({"expectedVersion":1}),
        json!({"price":"1.005"}),
        json!({"sku":"x"}),
    ] {
        let mut v = raw();
        v.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
        assert!(parse_sales_service_product(&v).is_err(), "{patch}");
    }
}

struct Noop;
impl SalesServiceProductsHttpBackend for Noop {
    fn list<'a>(&'a self, _: SalesServiceProductsHttpRequest<'a>) -> SalesServiceProductsHttpFuture<'a, Value> {
        Box::pin(async {
            Err(BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))
        })
    }
    fn create<'a>(&'a self, _: SalesServiceProductsHttpRequest<'a>) -> SalesServiceProductsHttpFuture<'a, Value> {
        Box::pin(async {
            Err(BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))
        })
    }
}

#[test]
fn router_requires_distinct_exact_holdings() {
    let backend = Arc::new(Noop);
    let target = || SalesServiceProductsHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: backend.clone(),
    };
    assert!(commerce_sales_service_products_http_router(vec![target()]).is_ok());
    assert!(commerce_sales_service_products_http_router(vec![target(), target()]).is_err());
    assert!(
        commerce_sales_service_products_http_router(vec![SalesServiceProductsHttpTarget {
            origin: "http://acme.example.test".into(),
            ..target()
        }])
        .is_err()
    );
}
