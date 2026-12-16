import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeSupportReadAll} from './native-support-read';

/** Owner-native read: the statement is planned by the Support native read
 * port (`RD_SERVICE_TEAM_NAME`) and executed on the caller's open unit.
 * This module carries no SQL for this read. */
export function createFlowRoutingSourceRepository(database:SqlDatabase){return {readDefinitionsTeam(company_id:string,teamId:string){return nativeSupportReadAll<{name: string}>('support_rd_service_team_name',[teamId, company_id],database).then(result => result.results[0] ?? null);}};}
