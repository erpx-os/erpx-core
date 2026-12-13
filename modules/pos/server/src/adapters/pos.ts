import { nativePosAll } from './native-owner-write';
import { nativePosCashMovementsStatement, nativePosConnectionsStatement, nativePosKeyedSaleDocumentStatement, nativePosRegisterByIdStatement, nativePosSalesEvidenceStatement, nativePosShiftsStatement, nativePosTablesStatement } from './native-pos-core-statement';
import { nativePosSaleLinesStatement, nativePosSalePaymentsStatement } from './native-pos-sale-child';
import { nativePosRegistersStatement, nativePosRegistersFrontStatement, nativePosSaleStatement, nativePosSettingsStatement } from './native-pos-registers-statement';
import { nativePosConnectionsRowStatement, nativePosExceptionJobsListStatement, nativePosRefundsListStatement, nativePosSalesListStatement, nativePosSettlementsListStatement } from './native-pos-list-reads';
import { nativePosPaymentMixStatement } from './native-pos-day-report';
import { nativePosEvidenceDetail } from './native-lane-25/detail-client';
import { nativePosDayCloses } from './native-lane-25/day-closes-client';
import { roomChargeReversalWork } from "@erpx/pos-server/adapters/room-charge-reversal-queue";
import { posGuestAccountInterface } from "@erpx/pms-server/public/pos-guest-account-interface";
import { nativePosAllocatedGroupsStatement, nativePosAllocatedSourcesStatement, nativePosKitchenLinesStatement, nativePosPmsSourceReversalStatement, nativePosRegisterCatalogListStatement, nativePosSalesPagePlan } from './native-pos-workspace-reads';
import { readListPage } from "@erpx/work-projection-server/public/list-page";
import 'server-only';
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {readPurchasedAccesses, type PurchasedAccess} from "@erpx/commercial-server/public/purchase-command-boundary";
import {posPackageEnforcementMode} from "@erpx/commercial-server/adapters/development-package-enforcement";
import { requirePosReportingPurchase } from "@erpx/pos-server/adapters/purchase-boundary";
import { hasPermission } from "@erpx/platform-contracts/permissions";
import { posCustomers } from "@erpx/pos-server/adapters/pos-daily";
import type { SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { createPosRead, type PosReadUnit, type PosExecutiveEvidenceMetric } from "@erpx/pos-server/application/pos";
import { createHash, randomUUID } from "node:crypto";
import { PosReadCommerceFacts } from "@erpx/commerce-server/public/pos-facts";
import { PosReadInventoryFacts } from "@erpx/inventory-server/public/pos-facts";
import { PosReadFinanceFacts } from "@erpx/finance-server/public/pos-facts";
import { PosReadOrganizationFacts } from "@erpx/organization-server/public/pos-facts";
function unit(db: SqlDatabase, actor: WorkContext): PosReadUnit<SqlStatement> {
    return {
        hotelLinks: (company,branch) => posGuestAccountInterface(db).hotels(company,branch),
        readPosRegisters1: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
        }) => nativePosRegistersStatement(db, actor),
        readPosSales1: (facts: {
            saleId: string;
        }) => nativePosSaleStatement(db, actor, facts.saleId),
        readPosSettings1: (facts: {
            company: string;
        }) => nativePosSettingsStatement(db, actor),
        readCommerceProducts1: facts => PosReadCommerceFacts(db).readCommerceProducts1(facts),
        readPosRegisters2: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
        }) => nativePosRegistersFrontStatement(db, actor),
        readCommerceSettings1: facts => PosReadCommerceFacts(db).readCommerceSettings1(facts),
        readCommerceSettings2: facts => PosReadCommerceFacts(db).readCommerceSettings2(facts),
        readPosRegisterCatalog1: (facts: {
            branch: string | null;
            branch2: string | null;
            company: string;
            fact3: boolean;
            branch3: string | null;
            branch4: string | null;
        }) => nativePosRegisterCatalogListStatement(db, facts),
        readCommerceWarehouses1: facts => PosReadCommerceFacts(db).readCommerceWarehouses1(facts),
        readPosPayments1: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
        }) => nativePosShiftsStatement(db, facts),
        readPosTables1: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
        }) => nativePosTablesStatement(db, facts),
        readPosSales2: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
            fact3: string;
            fact4: string;
            fact5: 0 | 1;
        }) => nativePosSalesListStatement(db, facts),
        readPosLines1: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
        }) => nativePosKitchenLinesStatement(db, facts),
        readPosRefunds1: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
            fact3: string | number | boolean | null | undefined;
            fact4: string | number | boolean | null | undefined;
        }) => nativePosRefundsListStatement(db, facts),
        readPosCashMovements1: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
        }) => nativePosCashMovementsStatement(db, facts),
        readInventoryActiveReservations1: facts => PosReadInventoryFacts(db).readInventoryActiveReservations1(facts),
        readFinanceAccounts1: facts => PosReadFinanceFacts(db).readFinanceAccounts1(facts),
        readPosLines2: (facts: {
            id: string | number | boolean | null;
        }) => nativePosSaleLinesStatement(db, facts.id),
        readPosPayments2: (facts: {
            id: string | number | boolean | null;
        }) => nativePosSalePaymentsStatement(db, facts.id),
        readFinanceBankTransactions1: facts => PosReadFinanceFacts(db).readFinanceBankTransactions1(facts),
        readPmsSources1: (facts: {
            id: string | number | boolean | null;
            fact1: string;
            company: string;
            branch_id: string | number | boolean | null;
        }) => nativePosPmsSourceReversalStatement(db, facts),
        readPosConnections1: (facts: {
            company: string;
        }) => nativePosConnectionsRowStatement(db, facts.company),
        readPmsProperties1: facts => posGuestAccountInterface(db).choices(facts.company,facts.branch_id,facts.currency,facts.propertyId),
        readPosRefundPayments1: (facts: {
            company: string;
        }) => nativePosExceptionJobsListStatement(db, facts.company),
        readPosLines3: (facts: {
            company: string;
            company2: string;
            branch: string | null;
            branch2: string | null;
        }) => nativePosAllocatedGroupsStatement(db, facts),
        readPosRefundPayments2: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
        }) => nativePosPaymentMixStatement(db, facts),
        readPosSaleDocuments1: (facts: {
            id: string | number | boolean | null;
            company: string;
        }) => nativePosKeyedSaleDocumentStatement(db, facts),
        readOrganizationNodes1: facts => PosReadOrganizationFacts(db).readOrganizationNodes1(facts),
        readFinanceBankTransactions2: facts => PosReadFinanceFacts(db).readFinanceBankTransactions2(facts),
        readOrganizationNodes2: facts => PosReadOrganizationFacts(db).readOrganizationNodes2(facts, actor),
        readPosDayCloses1: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
        }) => nativePosDayCloses({
            holdingId: actor.holdingId, holdingSlug: actor.holdingSlug,
            companyId: actor.companyId, branchId: facts.branch,
        }),
        readFinanceAccounts2: facts => PosReadFinanceFacts(db).readFinanceAccounts2(facts),
        readFinanceCharts1: facts => PosReadFinanceFacts(db).readFinanceCharts1(facts),
        readPosConnections2: (facts: {
            company: string;
        }) => nativePosConnectionsStatement(db, facts.company),
        readPosSettlements1: (facts: {
            company: string;
        }) => nativePosSettlementsListStatement(db, facts.company),
        readPosSales3: (facts: {
            id: string;
            company: string;
            branch: string | null;
            branch2: string | null;
            currency: string;
            from: string;
            to: string;
        }) => nativePosSalesEvidenceStatement(db, facts),
        readPosRefunds2: (facts: {
            id: string;
            company: string;
            branch: string | null;
            branch2: string | null;
            currency: string;
            from: string;
            to: string;
        }) => nativePosEvidenceDetail(
            { holdingId: actor.holdingId, holdingSlug: actor.holdingSlug, companyId: actor.companyId, branchId: facts.branch },
            { kind: "refund", id: facts.id, from: facts.from, to: facts.to, currency: facts.currency },
        ),
        readPosRefundPayments3: (facts: {
            id: string;
            company: string;
            branch: string | null;
            branch2: string | null;
            currency: string;
            from: string;
            to: string;
        }) => nativePosEvidenceDetail(
            { holdingId: actor.holdingId, holdingSlug: actor.holdingSlug, companyId: actor.companyId, branchId: facts.branch },
            { kind: "payment", id: facts.id, from: facts.from, to: facts.to, currency: facts.currency },
        ),
        readPosRefunds3: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
            userId: string;
        }) => nativePosAll(db, facts.company, 'pos_readposrefunds3_230', [facts.company, facts.branch, facts.branch2, facts.userId]),
        readPosShifts1: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
            userId: string;
        }) => nativePosAll(db, facts.company, 'pos_readposshifts1_236', [facts.company, facts.branch, facts.branch2, facts.userId]),
        readPosCashMovements2: (facts: {
            company: string;
            branch: string | null;
            branch2: string | null;
            userId: string;
        }) => nativePosAll(db, facts.company, 'pos_readposcashmovements2_242', [facts.company, facts.branch, facts.branch2, facts.userId]),
        readPosJobs1: (facts: {
            company: string;
        }) => nativePosAll(db, facts.company, 'pos_readposjobs1_245', [facts.company]),
        readPosRegisters3: (facts: {
            registerId: string;
        }) => nativePosRegisterByIdStatement(db, facts.registerId),
        readPosLines4: (facts: {
            companyId: string;
            companyId2: string;
            branchId: string | null;
            branchId2: string | null;
            businessDate: string;
            registerId: string;
            shiftId: string;
            currency: string;
            fact8: number;
        }) => nativePosAllocatedSourcesStatement(db, facts),
        posCustomers: (arg0: WorkContext) => posCustomers(db, arg0),
        salesPage: (facts: {
            company: string;
            branch: string | null;
            historyQuery: string;
            cursor?: string;
        }) => nativePosSalesPagePlan(facts.company, facts).then(planned => readListPage<import("@erpx/pos-server/public/pos-core").PosRow & {
            id: string;
            page_key: string;
        }>(db, {
            sql: planned.sql,
            args: planned.values, cursor: facts.cursor, descending: true, scope: [facts.company, facts.branch, 'pos-history', facts.historyQuery],
        })), batch: effects => db.batch(effects)
    };
}
const application = createPosRead<SqlStatement>({ clock: { now: () => Date.now() }, uuid: randomUUID, hash: value => createHash("sha256").update(value).digest("hex"), environment: key => process.env[key], require: requirePermission, error: (status, code, message) => new ApiError(status, code, message), forActor: async (actor) => unit((await holdingResources(actor.holdingId)).write, actor) });
export async function posWorkspace(actor: WorkContext, saleId?: string, historyQuery = '', section?: string, cursor?: string, frontMode = false, financeMode = false) {
    requirePermission(actor, financeMode ? "finance.read" : "pos.read");
    const mode = await posPackageEnforcementMode();
    const purchases = mode === "disabled" ? undefined : await readPurchasedAccesses(async () => (await holdingResources(actor.holdingId)).write, mode, actor.companyId,
      ["pos.sales", "pos.payments", "pos.refunds", "pos.shifts", "pos.restaurant", "pos.kitchen", "pos.hotel-charge", "inventory.stock-core", "finance.pos-posting", "finance.accounting", "finance.hotel-posting", "pms.guest-accounts"]);
    const allowed = financeMode ? purchases?.["finance.accounting"].history || purchases?.["finance.pos-posting"].history
      : purchases?.[section === "kitchen" ? "pos.kitchen" : section === "shifts" ? "pos.shifts" : "pos.sales"].history;
    if (purchases && !allowed) throw new ApiError(403, "PACKAGE_REQUIRED", "This package does not permit the requested POS workspace.");
    const data: Awaited<ReturnType<typeof application.posWorkspace>> & { purchases?: Record<string, PurchasedAccess> } = await application.posWorkspace(actor, saleId, historyQuery, section, cursor, frontMode, financeMode);
    if (purchases) {
      data.purchases = purchases;
      data.roomChargeEnabled = data.roomChargeEnabled && purchases["pos.hotel-charge"].newWork && purchases["pms.guest-accounts"].newWork && purchases["finance.hotel-posting"].newWork;
      if (!data.roomChargeEnabled) data.roomChargeStays = [];
      if (!purchases["pos.kitchen"].history) data.kitchen = [];
    }
    return data;
}
export async function posExecutiveEvidenceRow(db: SqlDatabase, actor: WorkContext, metric: PosExecutiveEvidenceMetric, recordId: string, filters: {
    from: string;
    to: string;
    currency: string;
}) { requirePermission(actor, "pos.reports"); await requirePosReportingPurchase(db, actor); return application.posExecutiveEvidenceRow(unit(db, actor), actor, metric, recordId, filters); }
export async function posWork(actor: WorkContext): Promise<import("@erpx/work-projection-ui/lib/work-item").WorkItem[]> {
    if (!hasPermission(actor, "pos.approve") || actor.departmentId) return [];
    const mode = await posPackageEnforcementMode(), access = mode === "disabled" ? undefined
      : (await readPurchasedAccesses(async () => (await holdingResources(actor.holdingId)).write, mode, actor.companyId, ["pos.sales"]))["pos.sales"];
    if (access && !access.history) return [];
    const rows = [...await application.posWork(actor), ...await roomChargeReversalWork(actor, "pos")];
    return access && !access.settleExisting ? rows.map(row => ({ ...row, canAct: false, queue: "waiting" })) : rows;
}
export async function posReportReceipts(actor: WorkContext, group: {
    businessDate: string;
    registerId: string;
    shiftId: string;
    currency: string;
}, page = 1) { requirePermission(actor, "pos.reports"); await requirePosReportingPurchase((await holdingResources(actor.holdingId)).write, actor); return application.posReportReceipts(actor, group, page); }
export type PosWorkspace = Awaited<ReturnType<typeof posWorkspace>>;
