import contract from "./owner-projection-fragments.json" with { type: "json" };
/** Closed POS cash-availability fragment for Finance bank automation. Exact
 * bytes live in the Rust-owned `owner-projection-fragments.json` contract
 * (`owner_projection_fragments`); no statement token remains in TypeScript. */
export const financeBankPosCashAvailableSql = contract.financeBankPosCashAvailable;
