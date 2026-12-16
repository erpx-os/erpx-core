import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOrgOne,nativeOrgUnboundAll,nativeOrgUnboundOne} from './native-organization-owner-write';
export async function legacyBranchBrandScope(db:SqlDatabase,id:string){return nativeOrgUnboundOne<{company_id:string;branch_id:string}>(db,'org_read_system_brand_branch',[id]);}
export function legacyCompanyBrandScope(db:SqlDatabase,id:string){return nativeOrgOne<{company_id:string}>(db,id,'legacy_company_brand_scope',[id]);}
export async function legacyHoldingBrandCompanies(db:SqlDatabase){return nativeOrgUnboundAll<{company_id:string}>(db,'org_read_system_brand_companies');}
