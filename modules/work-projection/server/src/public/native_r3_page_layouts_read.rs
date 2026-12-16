//! R3 native page-layout read contract for composition. The lead registers the
//! `adapters` and this `public` module and mounts
//! [`router_for_holdings_with_command`] with one exact `(LaneTarget, DatabasePool)` per
//! registered Holding plus read/command authority implementations that resolve the
//! current session, work context, navigation widgets and Company authority.
//! [`router_for_holdings`] remains the read-only constructor (POST fail-closed).

pub use crate::adapters::native_r3_page_layouts_read::{
    CommandQuery, HoldingsGuardBinds, LaneTarget, NativePageLayoutsBackend,
    PageLayoutsCommandAuthority, PageLayoutsCommandContext, PageLayoutsCommandPort,
    PageLayoutsReadAuthority, PageLayoutsReadContext, PageLayoutsReadPort, PgPageLayoutCommand,
    PgPageLayoutRead, ReadFuture, ReadQuery, command_hash, handle, handle_command,
    project_snapshot, replay_snapshot, router_for_holdings, router_for_holdings_with_command,
    validate, validate_command,
};
