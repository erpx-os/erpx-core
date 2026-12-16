import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgAll,nativeOrgGuard} from './native-organization-owner-write';
import type {Row} from "@erpx/commerce-server/public/commerce-contracts";
export function CommerceOrganizationFacts(db:SqlDatabase){return {
readOrganizationNodes1:(facts:{companyId:string;branchId:string | null;branchId2:string | null;})=>nativeOrgAll<Row>(db,facts.companyId,'org_read_branch_nodes_optional',[facts.companyId,facts.branchId,facts.branchId2]).then(results=>({results})),
guardRule42:(facts:{key:string;guardId:string;values:string[];})=>nativeOrgGuard('org_guard_branch_active',facts.key,facts.guardId,facts.values,db,facts.values[1])
};}
