//! Marketing owner. The native slice reads the Company-scoped campaign ledger,
//! campaign/lead attribution summary, Marketing asset profiles and lead
//! candidate detail/engagement history, and performs owner-local campaign
//! create, candidate capture, asset create/review, engagement and CRM-port
//! handoff commands. Assets' Files-owned readiness, Finance cost linking and
//! the composition HTTP mount remain outside this crate.
pub mod assets;
pub mod campaigns;
pub mod engagement;
pub mod lead_candidates;
pub mod native;
pub mod public;
pub mod public_forms;
pub mod workspace;
