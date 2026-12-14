import "server-only";
import contract from './marketing-select-head.json' with {type:'json'};
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {marketingSelectHeadSql} from './select-head-sql';
import {nativeMarketingLock} from './native-marketing-read';
/** Captured form identity and immutable submission event survive later form
 * retirement; a supplied source label is never a candidate handoff witness.
 * Fam3: the fixed candidate source head lives in the native owner contract
 * (`crmCandidateSourceHead`); this module names the segment only. */
export const crmMarketingCandidateSources=marketingSelectHeadSql(contract.crmCandidateSourceHead,'');
export async function crmMarketingSourceReadLocks(database:SqlDatabase){return [await nativeMarketingLock('marketing-lock-crm-purchase-source-read',{},database)];}
