import "server-only";
import contract from "./owner-projection-head-sources.json" with { type: "json" };
const heads = contract as { readonly employeeRequests: string };
/** Closed native projections for Legal, Asset, Maintenance and Customer joins. Callers retain their original scope/authority filters and execute the composed statement in their supplied transaction. No SQL or relation name is accepted from a caller. Exact bytes live in the Rust-owned contract `owner-projection-head-sources.json` (`include_str!` in adapters/owner_projection_head.rs); no statement token remains in TypeScript. */
export const commerceFinalOwnerProjectionSources = {
  employee_requests: heads.employeeRequests,
} as const;
