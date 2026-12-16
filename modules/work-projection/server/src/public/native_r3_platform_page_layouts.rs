//! R3 native platform page-layout contract for composition. The lead
//! registers the `adapters` and this `public` module and mounts
//! [`router_with_command`] with the exact registered Platform hosts, one
//! Control pool and authority implementations that resolve the current
//! platform session, Company scope, widget allow-list and publish flag.
//! [`router`] remains the read-only constructor (POST fail-closed).

pub use crate::adapters::native_r3_platform_page_layouts::{
    ContextFuture, LayoutFuture, PgPlatformLayoutCommand, PgPlatformLayoutRead,
    PlatformLayoutAuthority, PlatformLayoutCommand, PlatformLayoutCommandAuthority,
    PlatformLayoutCommandContext, PlatformLayoutCommandQuery, PlatformLayoutContext,
    PlatformLayoutQuery, PlatformLayoutRead, command_hash, handle_command, hash_preimage,
    idempotency_conflict, layout_json, project, replay_snapshot, router,
    router_for_platforms_with_command, router_with_command,
    router_with_ports, router_with_reader, scope_fence, validate, validate_command,
    version_conflict,
};
