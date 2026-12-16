import "server-only";
import contract from './planning-read-tail-sources.json' with {type:'json'};
/** Owner-local native Planning read-tail contract bound into Rust with
 * include_str!. The Rust owner renders the heads; this port only hands the
 * closed table-lock plans to the caller's unit. */
export const planningReadTailSources = contract;
