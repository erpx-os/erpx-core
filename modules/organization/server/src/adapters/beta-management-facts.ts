import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOrgAll} from './native-organization-owner-write';
export function betaManagementFacts(db:SqlDatabase){return {async branches(companyId:string,branchId:string | null,branchId2:string | null){return await nativeOrgAll<{ id: string; display_name: string }>(db,companyId,'org_read_active_branches',[companyId,branchId,branchId2]);}};}
