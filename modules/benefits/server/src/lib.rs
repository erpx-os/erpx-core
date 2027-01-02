//! Benefits owner. The qualified native slice reads the Company-scoped
//! plans, enrollment windows, current worker's dependents, reviewer/self
//! enrollments, one election detail with immutable event history and its
//! released payroll input, plus released payroll-source facts for People
//! payroll. It owns native plan, window, dependent and election commands with
//! current actor policy, idempotency, optimistic versions, money minor units,
//! verified dependent and enrollment-window facts, persisted readback and the
//! payroll-input handoff row. Records/Files evidence binding and Learning
//! eligibility consumption are owner ports: the retained entrypoints fail
//! closed when they are absent, and composition mounts the concrete adapters.
//! External provider delivery and browser acceptance remain deferred.
mod benefit_source_read_scope { pub mod scope; pub mod public; }
mod benefit_work { pub mod domain; pub mod application; pub mod postgres; pub mod public; }
mod benefits_plan_execute { pub mod execute; pub mod public; }
mod command { pub mod domain; pub mod application; pub mod postgres; pub mod http; pub mod public; pub mod http_public; }
mod executive_evidence { pub mod evidence; pub mod public; }
mod native_benefit_lock_sql { pub mod locks; pub mod public; }
mod native_lane_32;
mod native_owner_read_sql { pub mod reads; pub mod public; }
mod native_settlement_events;
mod payroll_source { pub mod domain; pub mod application; pub mod postgres; pub mod public; }
mod workspace { pub mod domain; pub mod application; pub mod postgres; pub mod http; pub mod public; pub mod http_public; }
pub mod public;
