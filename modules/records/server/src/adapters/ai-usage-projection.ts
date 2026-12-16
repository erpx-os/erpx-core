import contract from "./owner-projection-head-sources.json" with { type: "json" };
const heads = contract as { readonly requestAiUsage: string };
/** Canonical Records request-AI usage column projection. Exact bytes live
 * in the Rust-owned contract `owner-projection-head-sources.json`
 * (`include_str!` in adapters/owner_projection_head.rs); no statement
 * token remains in TypeScript. The proposal projection retired to the
 * Rust drain read. */
export const requestAiUsageProjectionSql = heads.requestAiUsage;
