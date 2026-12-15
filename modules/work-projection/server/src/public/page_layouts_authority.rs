//! Pg-backed PageLayouts authority implementations for composition. The
//! lead mounts [`PgHoldingsLayoutAuthority`] with
//! `router_for_holdings_with_command`, [`PgMeLayoutAuthority`] with the
//! account `router`, and [`PgPlatformLayoutAuthority`] with
//! `router_with_command` (Control pool), as itemized in the lane report.

pub use crate::adapters::page_layouts_authority::{
    PgHoldingsLayoutAuthority, PgLayoutHolding, PgMeLayoutAuthority, PgPlatformLayoutAuthority,
};
