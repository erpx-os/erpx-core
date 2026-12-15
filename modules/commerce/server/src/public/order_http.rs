//! Owner-local Commerce order HTTP ingress.
pub use crate::adapters::order_http::{
    CommerceFulfillFacts, CommerceOrderHttpBackend, CommerceOrderHttpCommand,
    CommerceOrderHttpFuture, CommerceOrderHttpRequest, CommerceOrderHttpResponse,
    CommerceOrderHttpState, CommerceOrderHttpTarget, CommerceOrderReservationHttpRequest,
    CommerceOriginPolicy, CommercePurchaseReceiptHttpBackend,
    CommercePurchaseReceiptHttpRequest, CommercePurchaseReceiptHttpTarget,
    CommerceSalesDeliveryHttpBackend, CommerceSalesDeliveryHttpRequest,
    CommerceSalesDeliveryHttpTarget, CommerceSelectionOperation, ServiceCompletionInput,
    commerce_order_http_router, commerce_order_http_router_with_origin_policy,
    commerce_order_http_router_with_origin_policy_and_sales_delivery,
    commerce_order_http_router_with_origin_policy_and_sales_delivery_and_receipt,
    commerce_order_http_router_with_sales_delivery,
};
