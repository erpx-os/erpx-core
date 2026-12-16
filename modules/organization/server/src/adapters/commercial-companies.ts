import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeOrgUnboundAll} from './native-organization-owner-write';

/** Provider listing, called only after Platform Commercial authorization. */
export async function commercialCompanies(db: SqlDatabase) {
  return nativeOrgUnboundAll<{ id: string; slug: string; name: string }>(db, 'org_read_system_commercial_companies');
}
