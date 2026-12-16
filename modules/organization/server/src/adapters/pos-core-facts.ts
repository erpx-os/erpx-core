import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgLock,nativeOrgOne} from './native-organization-owner-write';
export function posCoreOrganizationFacts(db:SqlDatabase){return {
readOrganizationNodes1:(facts:{company:string;})=>nativeOrgLock(db,facts.company,'org_lock_pos_company',[facts.company]).then(statement=>statement.first()),
readOrganizationNodes2:(facts:{company:string;})=>nativeOrgOne<{display_name:string}>(db,facts.company,'org_read_node_display_name',[facts.company])
};}
