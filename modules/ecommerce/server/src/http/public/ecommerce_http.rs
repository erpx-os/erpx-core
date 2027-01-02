//! Owner-local HTTP ingress for the native Ecommerce slices.
pub use crate::cart::adapters::ecommerce_cart_http::{
    EcommerceCartAbandonHttpRequest, EcommerceCartCreateHttpRequest, EcommerceCartDetailHttpRequest,
    EcommerceCartHttpBackend, EcommerceCartHttpState, EcommerceCartHttpTarget,
    EcommerceCartLineHttpRequest, EcommerceCheckoutActionHttpRequest,
    EcommerceCheckoutCreateHttpRequest, ecommerce_cart_detail_router,
    ecommerce_cart_router,
};
pub use crate::http::adapters::ecommerce_http::{
    EcommerceCatalogHttpRequest, EcommerceChannelHttpRequest, EcommerceHttpBackend,
    EcommerceHttpFuture, EcommerceHttpResponse, EcommerceHttpState, EcommerceHttpTarget,
    EcommerceReviewHttpRequest, ecommerce_router,
};
pub use crate::http::adapters::ecommerce_listing_http::{
    EcommerceListingAuthHttpRequest, EcommerceListingChangeHttpRequest,
    EcommerceListingCreateHttpRequest, EcommerceListingHttpBackend,
    EcommerceListingHttpState, EcommerceListingHttpTarget, ecommerce_listing_router,
};
