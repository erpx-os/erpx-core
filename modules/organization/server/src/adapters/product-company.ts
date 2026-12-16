import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeOrgOne } from './native-organization-owner-write';

/** Called after account access has selected this exact active Company. The SQL
 * is owned by the Organization owner crate; transport never substitutes for
 * the caller's access check. */
export async function productCompany(db: SqlDatabase, companyId: string) {
  return nativeOrgOne<{ id: string; name: string }>(db, companyId, 'product_company_read', [companyId]);
}
