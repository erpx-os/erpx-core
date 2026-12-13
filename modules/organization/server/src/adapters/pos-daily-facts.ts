import "server-only";
import {nativeOrgOne} from './native-organization-owner-write';
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
export function PosDayOrganizationFacts(db:SqlDatabase){return {
readOrganizationNodes1:(facts:{branch:string;companyId:string;})=>nativeOrgOne<{id:string}>(db,facts.companyId,'org_read_branch_by_id_company',[facts.branch,facts.companyId])
};}
