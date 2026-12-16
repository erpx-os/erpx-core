import contract from './owner-projection-sources.json' with { type: 'json' };
import { PP_RD20_HR_ENGAGEMENTS_COMPACT_SQL } from './pp-read-tail-r20-sources';
import "server-only";
import {PP_RD18_HR_PEOPLE_PROJ_SQL} from './pp-read-tail-r18-sources';
/** Closed native projections for commercial owner joins. Callers retain their original scope/authority filters and execute the composed statement in their supplied transaction. No SQL or relation name is accepted from a caller. */
export const commercialOwnerProjectionSources = {
  finance_expenses: contract.financeExpenses,
  hr_engagements: PP_RD20_HR_ENGAGEMENTS_COMPACT_SQL,
  hr_people: PP_RD18_HR_PEOPLE_PROJ_SQL,
} as const;
