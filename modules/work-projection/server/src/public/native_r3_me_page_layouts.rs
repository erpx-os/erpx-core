//! R3 native account page-layout contract for composition. The lead registers
//! the `adapters` and this `public` module and mounts [`router`] with the
//! exact registered Account hosts, one pool and read/command authority
//! implementations that resolve the current account session, workspace scope,
//! widget allow-list and publish flag (always false on this route).

pub use crate::adapters::native_r3_me_page_layouts::{
    ContextFuture, LayoutFuture, MeLayoutAuthority, MeLayoutCommand, MeLayoutCommandAuthority,
    MeLayoutCommandContext, MeLayoutCommandQuery, MeLayoutContext, MeLayoutQuery, MeLayoutRead,
    PgMeLayoutCommand, PgMeLayoutRead, command_hash, handle_command, hash_preimage,
    idempotency_conflict, layout_json, project, replay_snapshot, router, router_with_ports,
    scope_fence, validate, validate_command, version_conflict,
};
