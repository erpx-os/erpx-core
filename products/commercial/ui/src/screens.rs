#[path = "pages/mod.rs"]
pub mod pages;

pub use crate::plans::revise as plan_revision;
pub use crate::plans::view::{ReviseIntent, ReviseView, amount_satang, revise_view};
pub use pages::catalog;
pub use pages::catalog::{CatalogPlans, plan_row};
