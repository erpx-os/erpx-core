import "server-only";
import contract from './marketing-select-head.json' with {type:'json'};
import { marketingProjectionSourceSql } from "./owner-projection-source";
/** Owner-local fixed projection for Marketing campaign-cost evidence. The native
 * executive/cost readers return this exact shape; one canonical source keeps
 * the last-audit and commercial projections from drifting apart.
 * Fam3: the fixed column list and table live in the native owner contract
 * (`lastAuditCampaignCostColumns`, `lastAuditCampaignCostTable`). */
const marketingCampaignCostProjection = marketingProjectionSourceSql(
  contract.lastAuditCampaignCostColumns,
  contract.lastAuditCampaignCostTable,
);
/** Closed owner read projections; consumers retain original filters, aliases and binds in their supplied statement/transaction. */
export const lastAuditOwnerProjectionSources = {
  marketing_campaign_costs: marketingCampaignCostProjection,
} as const;
