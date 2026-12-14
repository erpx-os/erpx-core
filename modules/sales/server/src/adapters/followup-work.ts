import "server-only";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import type { Row } from "@erpx/commerce-server/public/commerce";
import { customerFollowupWorkItems } from "@erpx/sales-server/domain/followups";
import { filterFollowupPurchasedWork, followupProjectionScope, followupPurchasedAccess } from "./followup-purchases";
import { nativeSalesReadRows } from "./native-sales-read";

/** Owner-local follow-up list read: the axum `read-execute` registry owns the
 * exact composed statement for each purchase-scope variant (same selection
 * and binds as the retired followups list). The adapter pages the pool read
 * 500 rows at a time on the (due_date,id) cursor (first page '' sentinels)
 * until a short page, preserving the complete-set contract. */
async function list(db: SqlDatabase, a: WorkContext): Promise<Row[]> {
  const purchase = await followupProjectionScope(db, a, 'c');
  const kind = purchase.args.length ? (hasPermission(a, 'commerce.read') ? 'sales_rd_followup_list_purchase_read' : 'sales_rd_followup_list_purchase_deny') : 'sales_rd_followup_list_true';
  const binds = [a.companyId, a.branchId, a.branchId, a.departmentId, a.departmentId, ...purchase.args, null, null, null, null];
  const rows: Row[] = [];
  let due = '', cursor = '';
  for (;;) {
    const page = await nativeSalesReadRows<Row>(kind, [...binds, due, due, cursor, 500]);
    rows.push(...page);
    if (page.length < 500) return rows;
    const last = page[page.length - 1]!;
    due = String(last.due_date); cursor = String(last.id);
  }
}

/** Retained `customerFollowupWork` composition, moved out of the retired
 * followups read branch: no `commerce.read` means an empty queue, a purchase
 * without history contributes nothing, then the enforced purchase filter
 * applies over the scoped list mapping. */
export async function customerFollowupWork(db: SqlDatabase, a: WorkContext) {
  if (!hasPermission(a, 'commerce.read')) return [];
  requirePermission(a, 'commerce.read');
  const purchase = await followupPurchasedAccess(db, a);
  if (purchase && !purchase.history) return [];
  const items = customerFollowupWorkItems(await list(db, a), a.userId, hasPermission(a, 'commerce.sales'));
  return filterFollowupPurchasedWork(db, a, items);
}
