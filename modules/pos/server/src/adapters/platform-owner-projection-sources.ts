import "server-only";
import contract from "./owner-projection-fragments.json" with { type: "json" };
/** Closed owner projections for Platform review and operational snapshots in the caller transaction. Exact bytes live in the Rust-owned `owner-projection-fragments.json` contract (`owner_projection_fragments`); no statement token remains in TypeScript. */
export const platformOwnerProjectionSources = Object.freeze({
  pos_settings: contract.platformPosSettings,
} as const);
