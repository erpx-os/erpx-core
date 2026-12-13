import 'server-only';
import contract from "./owner-projection-fragments.json" with { type: "json" };
/** Byte-identical payment identity head shared by the retained Finance payment
 * source and its opaque source-image projection. Each caller keeps its own
 * FROM/WHERE or to_jsonb tail, so rendered SQL stays byte-identical. Exact
 * bytes live in the Rust-owned `owner-projection-fragments.json` contract
 * (`owner_projection_fragments`); no statement token remains in TypeScript. */
export const posFinanceRecordPaymentHeadSql = (): string => contract.financeRecordPaymentHead;
