import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgOne} from './native-organization-owner-write';
export async function financeSalesCompanyName(db: SqlDatabase, companyId: string) {
  return (await nativeOrgOne<{display_name:string}>(db, companyId, 'org_read_company_display_name', [companyId]))?.display_name ?? companyId;
}
