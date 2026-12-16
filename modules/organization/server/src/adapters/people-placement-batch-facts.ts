import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOrgAll} from './native-organization-owner-write';
export function peoplePlacementBatchFacts(database:SqlDatabase){return {activePositions(companyId:string){return nativeOrgAll<{id:string}>(database,companyId,'people_placement_active_positions',[companyId]).then(results=>({results}));}};}
