//! Ecommerce owner. The qualified native slice reads the current Company's
//! channel/listing storefront catalog, creates independent channel and listing
//! drafts, retitles a draft listing under exact CAS and performs channel/listing
//! review transitions. Cart, checkout, fulfillment and return commands remain in
//! the retained TypeScript owner until their native slices are implemented.
mod cart;
mod catalog;
mod channel;
mod checkout;
mod exec_metric;
mod http;
mod listing;
mod plan;
mod read_tail;
mod review;
mod route;
mod shared;
mod workspace;
pub mod public;
