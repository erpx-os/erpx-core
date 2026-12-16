//! Public People purchase-controls port for composition.
//!
//! Consumers holding the request actor call
//! [`PgPeoplePurchaseControls::people_purchase_controls`] (or its
//! trait-shaped [`PgPeoplePurchaseControls::purchase_controls_for_actor`]
//! counterpart for a widened `PurchaseControlsPort`), exact in disabled,
//! shadow and enforced modes; the trait-shaped
//! [`PgPeoplePurchaseControls::purchase_controls`] `(company, user)` entry
//! mirrors the current people-payroll `PurchaseControlsPort` signature and
//! fails closed outside disabled mode (that trait carries no actor binds).
//! The reader never opens a transaction beyond the shared read unit, mints
//! no authority, and writes no guards.

pub use crate::adapters::people_purchase_controls::{
    PEOPLE_PURCHASE_CAPABILITIES, PeopleControlsActor, PeoplePurchaseControlsFuture,
    PgPeoplePurchaseControls, SQL_PEOPLE_CURRENT_ALLOWED_PG, people_enforcement_mode,
};
