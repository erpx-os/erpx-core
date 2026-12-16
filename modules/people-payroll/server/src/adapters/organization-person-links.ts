import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { nativePeoplePayrollReadAll } from './native-people-payroll-read';

/** Person identity follows verified links, with the beta HR fallback explicitly opted in. */
export async function organizationPersonLinks(db: SqlDatabase, companyId: string, accounts: { id: string; email: string }[], allowBetaEmailFallback: boolean): Promise<{ accountId: string; personId: string | null }[]> {
  if (!accounts.length) return [];
  const links = (await nativePeoplePayrollReadAll<{ account_id: string; person_id: string | null }>('people_payroll_rd_organization_person_links', [JSON.stringify(accounts.map(({ id, email }) => ({ id, email }))), companyId, allowBetaEmailFallback ? 1 : 0], db)).results;
  return links.map(link => ({ accountId: link.account_id, personId: link.person_id }));
}
