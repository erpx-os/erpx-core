import "server-only";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from '@erpx/platform-runtime-server/public/runtime/types';
import { hasPermission } from '@erpx/platform-contracts/permissions';
import { hasModuleAccess } from '@erpx/platform-catalogue/module-access';
import { visibility as legalVisibility } from "@erpx/legal-server/public/legal/access";
import { supportTicketReadPredicate } from '@erpx/support-server/public/support-ticket-read';
import { supportWorkspacePurchaseAccess } from '@erpx/support-server/public/support';

/** Shared timeline scope/axis inputs for the native timeline-events kinds,
 * the directory/visible-customer reads and the dynamic metric planner bridge.
 * Rust native read kinds own the SQL text; TypeScript retains only the bind
 * order and visibility flags, which are unchanged. */
interface TimelineScope {
  args: unknown[];
  legalRequester: boolean;
  serviceVisible: boolean;
  financeVisible: boolean;
  legalVisible: boolean;
  supportPolicy: ReturnType<typeof supportTicketReadPredicate>;
}

export function timelineScope(a: WorkContext): TimelineScope {
  const legal = legalVisibility(a);
  return {
    args: [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId, a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId, a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId, a.companyId, ...legal.values],
    legalRequester: a.role === 'legal_requester',
    serviceVisible: hasModuleAccess(a.modules, 'field_service'),
    financeVisible: hasPermission(a, 'finance.read'),
    legalVisible: hasPermission(a, 'legal.read'),
    supportPolicy: supportTicketReadPredicate(a),
  };
}

/** Support axis: support.read permission AND purchased support.tickets
 * history (DB axis computed by the caller via timelinePurchasedSupport). */
export function timelineSupportVisible(a: WorkContext, purchasedSupport: boolean): boolean {
  return hasPermission(a, 'support.read') && purchasedSupport;
}

/** DB support axis through the existing native purchase-facts plan. */
export async function timelinePurchasedSupport(a: WorkContext, db?: SqlDatabase): Promise<boolean> {
  return (await supportWorkspacePurchaseAccess(a, db)).history;
}
