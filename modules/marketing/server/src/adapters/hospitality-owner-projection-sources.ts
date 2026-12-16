import "server-only";
import contract from './marketing-select-head.json' with {type:'json'};
import { marketingProjectionSourceSql } from "./owner-projection-source";
/** Owner-local fixed projection for Marketing campaign evidence. The native
 * executive/campaign readers return this exact shape; one canonical source
 * keeps the hospitality and commercial projections from drifting apart.
 * Fam3: the fixed column list and table live in the native owner contract
 * (`hospitalityCampaignColumns`, `hospitalityCampaignTable`). */
const marketingCampaignProjection = marketingProjectionSourceSql(
  contract.hospitalityCampaignColumns,
  contract.hospitalityCampaignTable,
);
/** Closed owner projections for hospitality, Files and Runtime native joins. Callers retain original guards, filters and binds in one supplied statement/transaction. No SQL or table input is accepted. */
export const hospitalityOwnerProjectionSources = {
  marketing_campaigns: marketingCampaignProjection,
} as const;
