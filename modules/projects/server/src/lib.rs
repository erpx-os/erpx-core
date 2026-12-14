//! Projects owner. Qualified native slices cover the project detail and bounded
//! WBS milestone/dependency read, the project graph read (tasks and package
//! actuals), owner-managed milestone create/revise/transition commands, native
//! task binding/handoff lifecycle commands, native time/cost actual commands
//! (Finance remains the posting owner), the Company-scoped project member
//! roster read on the detail route and the project attachment target policy
//! consumed by the Files port. The `[[...path]]` catch-all router
//! (`project_catchall_http`) dispatches the retained staff projects
//! subpaths to composition-supplied reads and typed command slices.
//! Operations-owned staff task commands remain in
//! their owning retained paths until their native slices are implemented.
mod adapters;
mod application;
mod domain;
pub mod public;
