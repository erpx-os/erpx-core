//! Public owner port for the native POS startup-facts read.
//!
//! Stable re-exports for composition and the Next transport. The pool-backed
//! owner reader executes the registered settings/registers SQL itself; the
//! full retained startup GET (Finance prerequisites, Commerce posting
//! mapping, context-key derivation) stays in TypeScript until those owner
//! reads move.

pub use crate::adapters::native_r3_l10_startup_facts::{
    router, router_for_holdings, router_with_readers, valid_id, valid_slug, FactsFuture,
    FactsTarget, PgStartupFactsRead, Register, Settings, StartupFacts, StartupFactsRead,
    FACTS_PATH, REGISTERS_SQL, SETTINGS_SQL,
};
