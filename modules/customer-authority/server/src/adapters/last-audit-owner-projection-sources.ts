import "server-only";
import contract from './read-head-sources.json' with { type: 'json' };
/** Closed owner read projections frozen in the native read-head contract
 * (`read_head.rs` over `read-head-sources.json`); consumers retain original
 * filters, aliases and binds in their supplied statement/transaction.
 * TypeScript assembles no statement text here. */
const heads = contract as {
  readonly selectHead: string;
  readonly customerAccessBindings: string;
  readonly customerAccessIdentities: string;
};
export const lastAuditOwnerProjectionSources = {
  customer_access_bindings: heads.customerAccessBindings,
  customer_access_identities: heads.customerAccessIdentities,
} as const;
