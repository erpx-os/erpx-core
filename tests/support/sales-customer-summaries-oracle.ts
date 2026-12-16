/**
 * TEST ORACLE — lane 326 deleted the sales `customerSummaries` adapter
 * wrapper (application `summaries` retained). `package-surfaces.test.ts`
 * still asserts live open-support counts through it; this copy keeps the
 * adapter composition verbatim (package/relative paths only adjusted).
 */
import { oasisDemoStagingEnabled } from "@erpx/platform-contracts/holding-hosts";
import { followupProjectionScope, followupPurchasedAccess } from "@erpx/sales-server/adapters/followup-purchases";
import { supportWorkspacePurchaseAccess } from "@erpx/support-server/public/support";
import { salesOrderCounts, salesCustomerOpenOrders, salesSupportOrderSource, salesOrderWorkRows } from "@erpx/commerce-server/public/sales-order-sources";
import { salesCustomerProfile, salesCustomerDirectory } from "@erpx/finance-server/public/sales-customer-sources";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import type { Row } from "@erpx/commerce-server/public/commerce";
import type { WorkItem } from "@erpx/work-projection-ui/lib/work-item";
import { hasPermission } from "@erpx/identity-access-ui/lib/permissions";
import { legacyModuleCompatibility } from "@erpx/identity-access-server/public/rules/legacy-module-compatibility";
import { salesCustomerAccess, type HubQuery } from "@erpx/sales-server/domain/navigation";
import { availableNavigationAppIds } from "@erpx/work-projection-ui/lib/workplace-catalogue";
import { companyFeatureCatalogue } from "@erpx/pms-server/public/hospitality-rollout";
import { holdingResources } from "@erpx/platform-runtime-server/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { resolveFlow } from "@erpx/workflow-server/public/flow-routing";
import { crmWork } from "@erpx/crm-server/public/crm";
import { customerFollowupWork } from "@erpx/sales-server/adapters/followup-work";
import { nativeCustomerFollowupWorkspaceRead } from "@erpx/sales-ui/public/native-sales-followups";
import { nativeSalesReadAll } from "../../../modules/sales/server/src/adapters/native-sales-read";
import { nativeCustomerNotes } from "@erpx/customer-360-server/public/customer-notes";
import { customerNotesForCustomer } from "@erpx/sales-server/public/customer-notes";
import { headers } from "next/headers";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import { BusinessRuleError } from "@erpx/platform-shared-server/index";
import { createSalesCustomerApplication, type SalesCustomerRepository } from "@erpx/sales-server/application/customers";
import { salesOrderWorkItems } from "@erpx/sales-server/application/order-work";
import { nativeCrmSalesOpportunityCounts, nativeCrmSalesOpenOpportunities } from "../../../modules/crm/server/src/adapters/native-crm-sales-projection";
import { salesSupportCounts, salesOpenSupportCases } from "@erpx/support-server/public/sales-projection";
import { nativeSalesCustomerReviewCounts } from "@erpx/customer-authority-ui/lib/sales-review-counts";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";

function orderScope(actor: WorkContext, alias = "o") {
  return { sql: `${alias}.company_id=? AND (?::text IS NULL OR ${alias}.branch_id=?) AND (?::text IS NULL OR ${alias}.department_id=?)`, args: [actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId] };
}
async function accessContext(actor: WorkContext) {
  const compatibility = legacyModuleCompatibility(actor, actor.modules).flatMap(proof => proof.modules);
  const apps = oasisDemoStagingEnabled(process.env)
    ? ["crm", "sales"]
    : process.env.NODE_ENV === "production" ? availableNavigationAppIds((await companyFeatureCatalogue(actor))
      .map(entry => compatibility.includes(entry.id) ? { ...entry, permitted: true } : entry)) : undefined;
  const access = salesCustomerAccess(actor, apps), purchase = await supportWorkspacePurchaseAccess(actor);
  return { access: { ...access, support: access.support && purchase.history }, purchase };
}
async function salesOrderWork(actor: WorkContext): Promise<WorkItem[]> {
  const { write } = await holdingResources(actor.holdingId);
  const rows = await salesOrderWorkRows(write, actor);
  return salesOrderWorkItems(rows, actor.userId, id => resolveFlow(write, actor, "order", id));
}
async function application(actor: WorkContext) {
  const current = await accessContext(actor); let resource: Promise<SqlDatabase> | null = null;
  const database = () => resource ??= holdingResources(actor.holdingId).then(x => x.write), followup = await followupPurchasedAccess(await database(), actor);
  return createSalesCustomerApplication({ authorize: () => { requirePermission(actor, 'commerce.read'); }, access: async () => current.access, canReadSupport: hasPermission(actor, 'support.read') && current.purchase.history, canCreateSupport: hasPermission(actor, 'support.create') && current.purchase.newWork, canSell: hasPermission(actor, 'commerce.sales') && (!followup || followup.newWork), clock: { now: () => Date.now() }, repository: async () => repository(await database(), actor) });
}
/** Incoming headers for the native follow-up workspace read: the request
 * headers when the oracle runs in a request scope, otherwise synthesized
 * from the published follow-ups config entry for the actor slug. Empty
 * headers fail closed in the client when neither is available. */
async function followupIncoming(actor: WorkContext) {
  try { const incoming = await headers(); if (incoming.get('host')) return incoming; } catch { /* synthesized below */ }
  let host = '', origin = '';
  try { const config = JSON.parse(process.env.ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG ?? '{}'); const holding = (config.holdings ?? []).find((entry: { holdingSlug?: string }) => entry.holdingSlug === actor.holdingSlug); if (holding?.origin) { origin = String(holding.origin); host = new URL(origin).host; } } catch { /* fail closed */ }
  return new Headers(host ? { host, origin } : {});
}
function repository(write: SqlDatabase, actor: WorkContext): SalesCustomerRepository {
  const s = orderScope(actor), reader = { ...actor, pageRequest: undefined }; return {
    orderCounts: ids => salesOrderCounts(write, actor, ids),
    followupHeads: async ids => { if (!ids.length) return []; const purchase = await followupProjectionScope(write, actor, 'c'), kind = purchase.args.length ? (hasPermission(actor, 'commerce.read') ? 'sales_rd_customer_followup_heads_purchase_read' : 'sales_rd_customer_followup_heads_purchase_deny') : 'sales_rd_customer_followup_heads_true'; return (await nativeSalesReadAll<{ party_id: string; id: string; due_date: string; next_action: string; order_id: string }>(kind, [...s.args, ...purchase.args, ids.join(',')], write)).results; },
    opportunityCounts: ids => nativeCrmSalesOpportunityCounts(actor, { companyId: actor.companyId, branchId: actor.branchId, departmentId: actor.departmentId, customerIds: ids }), supportCounts: ids => salesSupportCounts(write, actor, ids),
    async directory(search, status, cursor) { const page = await salesCustomerDirectory(write, actor, search, status, cursor); return { items: page.items.map(row => ({ ...row, id: row.id as string, page_key: row.page_key as string })), nextCursor: page.nextCursor, previousCursor: page.previousCursor, hasMore: page.hasMore }; },
    customer: async id => salesCustomerProfile(write, actor, id), orders: async id => salesCustomerOpenOrders(write, actor, id), followups: async id => { const purchase = await followupProjectionScope(write, actor, 'c'), kind = purchase.args.length ? (hasPermission(actor, 'commerce.read') ? 'sales_rd_customer_followups_purchase_read' : 'sales_rd_customer_followups_purchase_deny') : 'sales_rd_customer_followups_true'; return (await nativeSalesReadAll<Row>(kind, [...s.args, ...purchase.args, id], write)).results; }, opportunities: id => nativeCrmSalesOpenOpportunities(actor, { companyId: actor.companyId, branchId: actor.branchId, departmentId: actor.departmentId, customerId: id }), cases: id => salesOpenSupportCases(write, actor, id), supportSource: id => salesSupportOrderSource(write, actor, id),
    notes: async id => { let incoming; try { incoming = await headers(); } catch { return customerNotesForCustomer(actor, id); } if (!incoming.get('host') || !incoming.get('cookie')) return customerNotesForCustomer(actor, id); return nativeCustomerNotes(incoming, actor, { customerId: id }); },
    reviews: async () => [...await nativeSalesCustomerReviewCounts(actor, await headers())],
    crmWork: () => crmWork(reader), followupWork: () => customerFollowupWork(write, reader), orderWork: () => salesOrderWork(reader), followupIds: async id => (await nativeCustomerFollowupWorkspaceRead(reader, id, await followupIncoming(reader))).items.map(row => String(row.id)),
  };
}
async function translated<Result>(action: () => Promise<Result>) { try { return await action(); } catch (error) { if (error instanceof BusinessRuleError) throw new ApiError(error.status, error.code, error.message); throw error; } }
export function customerSummaries(actor: WorkContext, ids: string[]) { return translated(async () => (await application(actor)).summaries(ids)); }
