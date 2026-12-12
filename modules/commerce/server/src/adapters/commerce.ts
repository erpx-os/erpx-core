import{commercePages}from '@erpx/commerce-server/adapters/commerce-pages';
import { nativeCommerceOwnerWrite, nativeOwnerStatement, NativeCommerceOwnerWriteError } from "@erpx/commerce-server/adapters/native-owner-write";
import { nativeWarehouseSave } from "@erpx/commerce-server/adapters/native-wave2";
import { ApiError as NativeApiError } from "@erpx/platform-runtime-server/public/http";
/** Lazy owner write: the native command runs when the caller reaches this step,
 * after every earlier guard assertion, never while the steps are assembled. */
function nativeOrderStatement(kind: Parameters<typeof nativeOwnerStatement>[0], values: readonly unknown[], recordId: string, key: string, actorId: string, companyId: string): SqlStatement {
  const statement = nativeOwnerStatement(kind, values, recordId, actorId, key, companyId);
  return { ...statement, async run<T>() { try { return await statement.run<T>(); } catch (error) { if (error instanceof NativeCommerceOwnerWriteError) throw new NativeApiError(error.status, error.code, error.message); throw error; } } };
}

import{getOrder,nativeCommerceOrderReadRepository}from '@erpx/commerce-server/adapters/commerce-order-read';
export{getOrder};
import { commerceOrderReadKinds, requireCommercePurchasedRead, withCommercePurchasedCommand } from "@erpx/commerce-server/adapters/purchase-boundary";
import {ensureCustomerReceipt} from '@erpx/finance-server/public/customer-receipt-issue';

import { commerceFinalOwnerProjectionSources as procurementProjectionSources } from "@erpx/procurement-server/public/commerce-final-owner-projection-sources";
import { commerceFinalOwnerProjectionSources as recordsProjectionSources } from "@erpx/records-server/public/commerce-final-owner-projection-sources";
import {commerceCommerceStockEffects} from '@erpx/inventory-server/public/commerce-stock-owner-effects';
import { COMMERCE_LOCK_RETURN_UPDATE, nativeCommerceLock } from "./native-commerce-lock";
import { nativeCommerceGuard, nativeCommerceReadAll, nativeCommerceReadFirst } from './native-commerce-read';

/** r19/r20: normalized authority text for owner-planned master reads. The
 * statements execute only in the mounted native command-plan resolver. */

import { commerceExpensePaymentEffects } from "@erpx/people-payroll-server/public/commerce-expense-payment-effects";
import { commerceFinancePageSources } from "@erpx/finance-server/public/commerce-page-sources";

import { commerceFinanceJoinedFacts } from "@erpx/finance-server/public/commerce-joined-facts";
import { commerceInventoryJoinedFacts } from "@erpx/inventory-server/public/commerce-joined-facts";
import { nativeRefundNotification } from "@erpx/finance-server/public/refund-notifications";

import type { SqlDatabase, SqlStatement } from "@erpx/platform-runtime-server/public/runtime/types";
import { requirePermission } from "@erpx/identity-access-server/public/iam-permissions";
import { z } from "zod";
import { sha256 } from "@erpx/platform-runtime-server/public/crypto";
import type { WorkContext } from "@erpx/identity-access-server/public/authorization";
import { holdingResources } from "../../../../../platform/runtime/server/src/public/runtime";
import { ApiError } from "@erpx/platform-runtime-server/public/http";
import {replayCommand} from "@erpx/workflow-server/public/commands";
import {nativeCommerceCommandCommit} from "./native-commerce-commit";
import { prepareAttachmentBinding } from "@erpx/files-server/public/attachments/service";
import { attachmentsV2Readable } from "@erpx/files-server/public/attachments/feature";
import {snapshotMoney,snapshotMoneyReversal} from '@erpx/finance-server/public/company-money';
import { prepareBusinessEvidence } from "@erpx/records-server/public/business-evidence";
import { prepareReturnCredit, returnCompletionValues } from "@erpx/commerce-server/public/commerce-return-accounting";
import {confirmedFunctionalFx,prepareJournal} from '@erpx/finance-server/public/journal-planning';
import { prepareReturnGoodsFx } from "@erpx/commerce-server/public/commerce-goods-accounting";
import { assertControlledThaiTaxPaymentOwner } from "@erpx/finance-server/public/finance-withholding";
import { createCommerceApplication, type CommerceUnit, type Row } from "@erpx/commerce-server/application/commerce";
import { orderSchema, transitionSchema, fulfillmentSchema, invoiceFromDeliverySchema, settlementSchema, returnRequestSchema, returnDecisionSchema, returnCompleteSchema } from "@erpx/commerce-server/domain/commerce";
import type { Posting } from "@erpx/commerce-server/application/commerce";
export type { Row } from "@erpx/commerce-server/application/commerce";
export { orderSchema, fulfillmentSchema, invoiceFromDeliverySchema, settlementSchema, returnRequestSchema, returnDecisionSchema, returnCompleteSchema, productSchema, warehouseSchema, commercePermissions } from "@erpx/commerce-server/domain/commerce";
import { receiptQualityHoldSteps } from "@erpx/quality-server/public/quality";
import {nativeEmployeeRequestDetailVariant} from '@erpx/records-server/public/native-employee-requests';
import type {EmployeeRequest} from '@erpx/records-server/public/employee-requests';
import {prepareRequestOrderHandoff} from '@erpx/records-server/public/employee-requests';
import { resolveSalesPricing } from "@erpx/sales-server/public/sales-pricing";
import { prepareRfqOrderHandoff } from "@erpx/procurement-server/public/procurement-rfqs";
import { supplierBillInvoiceHandoff } from "@erpx/procurement-server/public/supplier-bill-matching";
import { CommerceFinanceFacts } from "@erpx/finance-server/public/commerce-facts";
import { CommerceInventoryFacts } from "@erpx/inventory-server/public/commerce-facts";
import { CommerceOrganizationFacts } from "@erpx/organization-server/public/commerce-facts";
import { CommerceSalesFacts } from "@erpx/sales-server/public/commerce-facts";
import { CommerceFilesFacts } from "@erpx/files-server/public/commerce-facts";
import { CommerceProcurementFacts } from "@erpx/procurement-server/public/commerce-facts";

/** Sales lists do not require posting setup; preparing documents still does. */

/** Native owner writes carry only positional values. Idempotency/actor/company
 * metadata is read defensively from each caller's facts object so a migrated
 * write never has to widen a typed facts contract with synthetic properties. */
type OwnerWriteMeta = {
    now?: number;
    fact19?: number;
    id?: string;
    userId?: string;
    actorId?: string;
    companyId?: string;
    record?: string;
};
const ownerWriteMeta = (facts: unknown): OwnerWriteMeta => (facts ?? {}) as OwnerWriteMeta;
const ownerWriteNonce = (facts: unknown): number => {
    const meta = ownerWriteMeta(facts);
    return meta.now ?? meta.fact19 ?? 0;
};
const ownerWriteActor = (facts: unknown): string => {
    const meta = ownerWriteMeta(facts);
    return meta.userId ?? meta.actorId ?? 'system';
};
const ownerWriteCompany = (facts: unknown, actor?: WorkContext): string => {
    const meta = ownerWriteMeta(facts);
    return meta.companyId ?? actor?.companyId ?? meta.record ?? meta.id ?? 'system';
};

function unit(db: SqlDatabase, actor?:WorkContext, cookie: string | null = null): CommerceUnit<SqlStatement> {
    return {
        readCommerceSettings1: facts => commerceFinanceJoinedFacts(db).readCommerceSettings1(facts),
        readFinancePeriods1: facts => CommerceFinanceFacts(db).readFinancePeriods1(facts),
        readCommerceOrders1(...args){return nativeCommerceOrderReadRepository(db).readCommerceOrders1(...args);},
        readCommerceOrders2: async facts => {
            const kinds=actor?await commerceOrderReadKinds(db,actor):null;
            if(kinds===null)return commerceFinanceJoinedFacts(db).readCommerceOrders2(facts);
            return {results: await nativeCommerceReadAll<Row>('commerce_rd_commerce_orders_page',[...facts.fact0,kinds.join(',')],db)};
        },
        readCommerceProducts1: async (facts: {
            companyId: string;
        }) => ({ results: await nativeCommerceReadAll<Row>('commerce_rd_product_master_rows', [facts.companyId], db) }),
        readFinanceParties1: facts => CommerceFinanceFacts(db).readFinanceParties1(facts),
        readCommerceWarehouses1: async (facts: {
            companyId: string;
            branchId: string | null;
            branchId2: string | null;
        }) => ({ results: await nativeCommerceReadAll<Row>('commerce_rd_warehouse_master_rows', [facts.companyId, facts.branchId, facts.branchId2], db) }),
        readInventoryActiveReservations1: facts => CommerceInventoryFacts(db).readInventoryActiveReservations1(facts),
        readInventoryLedger1: facts => CommerceInventoryFacts(db).readInventoryLedger1(facts),
        readOrganizationNodes1: facts => CommerceOrganizationFacts(db).readOrganizationNodes1(facts),
        readSalesPriceLists1: facts => CommerceSalesFacts(db).readSalesPriceLists1(facts),
        readSalesPriceListItems1: facts => CommerceSalesFacts(db).readSalesPriceListItems1(facts),
        readCommerceOrders3: async facts => {
            const rows=await commerceFinanceJoinedFacts(db).readCommerceOrders3(facts);
            if(!actor)return rows;
            const access=await (await import("@erpx/commerce-server/adapters/record-purchases")).commerceWorkAccess(db,actor,rows.results.map(row=>String(row.id)));
            return access===null?rows:{...rows,results:rows.results.filter(row=>access.get(String(row.id))?.history)};
        },
        readInventoryActiveReservations2(...args){return nativeCommerceOrderReadRepository(db).readInventoryActiveReservations2(...args);},
        readCommerceFulfillments1(...args){return nativeCommerceOrderReadRepository(db).readCommerceFulfillments1(...args);},
        readCommerceReturns1(...args){return nativeCommerceOrderReadRepository(db).readCommerceReturns1(...args);},
        readHrPeople1(...args){return nativeCommerceOrderReadRepository(db).readHrPeople1(...args);},
        readCommerceOrders4(...args){return nativeCommerceOrderReadRepository(db).readCommerceOrders4(...args);},
        readInventoryOrderReservations1(...args){return nativeCommerceOrderReadRepository(db).readInventoryOrderReservations1(...args);},
        readInventoryQualityHolds1(...args){return nativeCommerceOrderReadRepository(db).readInventoryQualityHolds1(...args);},
        readCommerceReturnLotAllocations1(...args){return nativeCommerceOrderReadRepository(db).readCommerceReturnLotAllocations1(...args);},
        readCommerceReturnLotAllocations2(...args){return nativeCommerceOrderReadRepository(db).readCommerceReturnLotAllocations2(...args);},
        readInventoryQualityHolds2(...args){return nativeCommerceOrderReadRepository(db).readInventoryQualityHolds2(...args);},
        readCommerceFulfillmentEvidence1(...args){return nativeCommerceOrderReadRepository(db).readCommerceFulfillmentEvidence1(...args);},
        readAttachments1(...args){return nativeCommerceOrderReadRepository(db).readAttachments1(...args);},
        readCommerceCustomerNotifications1(...args){return nativeCommerceOrderReadRepository(db).readCommerceCustomerNotifications1(...args);},
        readCommerceCustomerNotificationSettings1(...args){return nativeCommerceOrderReadRepository(db).readCommerceCustomerNotificationSettings1(...args);},
        readCommerceOrderLines1: (facts: {
            lineId: string;
            id: string;
        }) => nativeCommerceReadFirst<Row>('commerce_rd_order_line_by_order', [facts.lineId, facts.id], db),
        prepareInventoryOrderReservations1: facts => CommerceInventoryFacts(db).prepareInventoryOrderReservations1(facts),
        readInventoryOrderReservations2: facts => CommerceInventoryFacts(db).readInventoryOrderReservations2(facts),
        prepareInventoryOrderReservations2: facts => CommerceInventoryFacts(db).prepareInventoryOrderReservations2(facts),
        prepareCommerceOrders1: async (facts: {
            now: number;
            id: string;
        }) => nativeOrderStatement('order.version-bump', [facts.now, facts.id], facts.id, `commerce:owner-write:order.version-bump:${facts.id}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        readCommerceFulfillments2: facts => commerceFinanceJoinedFacts(db).readCommerceFulfillments2(facts),
        readCommerceFulfillmentLines1: (facts: {
            lineId: string;
            fulfillmentId: string;
        }) => nativeCommerceReadFirst<Row>('commerce_rd_fulfillment_line_source', [facts.lineId, facts.fulfillmentId], db),
        readProcurementBillMatchLines1: facts => CommerceProcurementFacts(db).readProcurementBillMatchLines1(facts),
        readCommerceReturnLines2: (facts: {
            id: string | number | null;
        }) => nativeCommerceReadFirst<{
            quantity: number;
            value: number;
            subtotal: number;
            tax: number;
            expected_subtotal: number;
        }>('commerce_rd_return_fulfillment_line_totals', [facts.id], db),
        readInventoryFulfillmentLotAllocations1: facts => CommerceInventoryFacts(db).readInventoryFulfillmentLotAllocations1(facts),
        readCommerceReturnLotAllocations3: (facts: {
            id: string | number | null;
        }) => nativeCommerceReadFirst<{
            quantity: number;
            value: number;
        }>('commerce_rd_return_allocation_totals', [facts.id], db),
        readInventoryLotBalances1: facts => CommerceInventoryFacts(db).readInventoryLotBalances1(facts),
        prepareCommerceReturns1: async (facts: {
            id: string;
            companyId: string;
            branch_id: string | number | null;
            order_id: string | number | null;
            fulfillmentId: string;
            invoice_id: string | number | null;
            kind: "supplier_return" | "customer_return";
            number: string;
            date: string;
            reason: string;
            subtotal: number;
            tax: number;
            total: number;
            userId: string;
            now: number;
            now2: number;
        }) => nativeOrderStatement('return.create', [facts.id, facts.companyId, facts.branch_id, facts.order_id, facts.fulfillmentId, facts.invoice_id, facts.kind, facts.number, facts.date, facts.reason, facts.subtotal, facts.tax, facts.total, facts.userId, facts.now, facts.now2], facts.id, `commerce:owner-write:return.create:${facts.id}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        prepareCommerceReturnLines1: async (facts: {
            returnLineId: string;
            id: string;
            id2: string | number | null;
            product_id: string | number | null;
            quantity: number;
            returnValue: number;
            returnSubtotal: number;
            returnTax: number;
            index: number;
            condition: string | number | null;
            fact10: string | number | null;
            fact11: string | number | null;
            expectedSubtotal: string | number | null;
        }) => nativeOrderStatement('return.line', [facts.returnLineId, facts.id, facts.id2, facts.product_id, facts.quantity, facts.returnValue, facts.returnSubtotal, facts.returnTax, facts.index, facts.condition, facts.fact10, facts.fact11, facts.expectedSubtotal], facts.returnLineId, `commerce:owner-write:return.line:${facts.returnLineId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        prepareCommerceReturnLotAllocations1: async (facts: {
            id: string;
            returnLineId: string;
            fulfillmentAllocationId: string;
            lotId: string;
            quantity: number;
            value: number;
            snapshotQuantity: number;
            snapshotValue: number;
            snapshotVersion: number;
        }) => nativeOrderStatement('return.lot-allocation', [facts.id, facts.returnLineId, facts.fulfillmentAllocationId, facts.lotId, facts.quantity, facts.value, facts.snapshotQuantity, facts.snapshotValue, facts.snapshotVersion], facts.id, `commerce:owner-write:return.lot-allocation:${facts.id}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        prepareCommerceFulfillments1: async (facts: {
            fulfillmentId: string;
            expectedVersion: number;
        }) => nativeOrderStatement('fulfillment.version-guarded', [facts.fulfillmentId, facts.expectedVersion], facts.fulfillmentId, `commerce:owner-write:fulfillment.version-guarded:${facts.fulfillmentId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        readCommerceReturns2: facts => commerceFinanceJoinedFacts(db).readCommerceReturns2(facts),
        prepareCommerceReturns2: async (facts: {
            userId: string;
            reason: string;
            fact2: number;
            returnId: string;
        }) => nativeOrderStatement('return.reject', [facts.userId, facts.reason, facts.fact2, facts.returnId], facts.returnId, `commerce:owner-write:return.reject:${facts.returnId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        readCommerceFulfillments3: facts => commerceFinanceJoinedFacts(db).readCommerceFulfillments3(facts),
        readFinanceJournalLines1: facts => CommerceFinanceFacts(db).readFinanceJournalLines1(facts),
        readCommerceReturnLines3: async (facts: {
            returnId: string;
        }) => ({ results: await nativeCommerceReadAll<Row>('commerce_rd_return_lines_evidence', [facts.returnId], db) }),
        readProcurementBillMatches1: facts => CommerceProcurementFacts(db).readProcurementBillMatches1(facts),
        prepareCommerceReturns3: (facts: {
            returnId: string;
        }) => nativeCommerceLock(COMMERCE_LOCK_RETURN_UPDATE,db,[facts.returnId]),
        prepareFinanceInvoices1: facts => CommerceFinanceFacts(db).prepareFinanceInvoices1(facts),
        readCommerceStock1: (facts: {
            warehouse_id: string | number | null;
            product_id: string | number | null;
        }) => nativeCommerceReadFirst<Row>('commerce_rd_stock_by_warehouse_product',[facts.warehouse_id, facts.product_id],db),
        prepareCommerceStock1: (facts: {
            fact0: string | number | null;
            fact1: string | number | null;
            warehouse_id: string | number | null;
            product_id: string | number | null;
        }) => commerceCommerceStockEffects(db).prepareCommerceStock1(facts),
        prepareCommerceReturnStockMoves1: async (facts: {
            fact0: string;
            returnId: string;
            warehouse_id: string | number | null;
            product_id: string | number | null;
            fact4: string | number | null;
            fact5: string | number | null;
            return_date: string | number | null;
            now: number;
        }) => nativeOrderStatement('return.stock-move', [facts.fact0, facts.returnId, facts.warehouse_id, facts.product_id, facts.fact4, facts.fact5, facts.return_date, facts.now], facts.fact0, `commerce:owner-write:return.stock-move:${facts.fact0}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        readCommerceReturnLotAllocations4: facts => commerceInventoryJoinedFacts(db).readCommerceReturnLotAllocations4(facts),
        prepareInventoryLotBalances1: facts => CommerceInventoryFacts(db).prepareInventoryLotBalances1(facts),
        prepareInventoryLots1: facts => CommerceInventoryFacts(db).prepareInventoryLots1(facts),
        prepareInventoryLotBalances2: facts => CommerceInventoryFacts(db).prepareInventoryLotBalances2(facts),
        prepareInventoryLots2: facts => CommerceInventoryFacts(db).prepareInventoryLots2(facts),
        prepareInventoryLotMoves1: facts => CommerceInventoryFacts(db).prepareInventoryLotMoves1(facts),
        prepareCommerceReturns4: async (facts: {
            userId: string;
            stockJournal: string | null;
            creditJournal: string;
            baseCreditMinor: number;
            fact4: string | null;
            now: number;
            returnId: string;
        }) => nativeOrderStatement('return.approve', [facts.userId, facts.stockJournal, facts.creditJournal, facts.baseCreditMinor, facts.fact4, facts.now, facts.returnId], facts.returnId, `commerce:owner-write:return.approve:${facts.returnId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        readCommerceReturns3: facts => commerceFinanceJoinedFacts(db).readCommerceReturns3(facts),
        readFinanceJournalLines2: facts => CommerceFinanceFacts(db).readFinanceJournalLines2(facts),
        readFinanceCharts1: facts => CommerceFinanceFacts(db).readFinanceCharts1(facts),
        readFinanceAccounts1: facts => CommerceFinanceFacts(db).readFinanceAccounts1(facts),
        prepareFinanceInvoices2: facts => CommerceFinanceFacts(db).prepareFinanceInvoices2(facts),
        prepareFinanceInvoices3: facts => CommerceFinanceFacts(db).prepareFinanceInvoices3(facts),
        prepareCommerceReturns5: async (facts: {
            credited: number;
            refund: number;
            carried: number;
            baseCreditedMinor: number;
            baseRefundMinor: number;
            fact5: string | null;
            now: number;
            returnId: string;
        }) => nativeOrderStatement('return.post', [facts.credited, facts.refund, facts.carried, facts.baseCreditedMinor, facts.baseRefundMinor, facts.fact5, facts.now, facts.returnId], facts.returnId, `commerce:owner-write:return.post:${facts.returnId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        prepareFinanceRefundObligations1: facts => CommerceFinanceFacts(db).prepareFinanceRefundObligations1(facts),
        readEmployeeRequests1: (facts: {
            companyId: string;
            id: string;
            id2: string;
        }) => nativeCommerceReadFirst<{
            id: string;
        }>('commerce_rd_employee_request_order',[facts.companyId, facts.id, facts.id2],db),
        readCommerceWarehouses2: (facts: {
            warehouseId: string;
            companyId: string;
            branchId: string | null;
            branchId2: string | null;
        }) => nativeCommerceReadFirst<Row>('commerce_rd_warehouse_active', [facts.warehouseId, facts.companyId, facts.branchId, facts.branchId2], db),
        readCommerceProducts2: (facts: {
            productId: string;
            companyId: string;
        }) => nativeCommerceReadFirst<Row>('commerce_rd_product_active', [facts.productId, facts.companyId], db),
        prepareCommerceOrders2: async (facts: {
            partyId: string;
            warehouseId: string | null;
            branch_id: string | number | null;
            orderDate: string;
            dueDate: string;
            note: string;
            subtotal: number;
            tax: number;
            fact8: string | number | null;
            fact9: string | number | null;
            fact10: string | null;
            fact11: 0 | 1;
            now: number;
            record: string;
        }) => nativeOrderStatement('order.update-parties', [facts.partyId, facts.warehouseId, facts.branch_id, facts.orderDate, facts.dueDate, facts.note, facts.subtotal, facts.tax, facts.fact8, facts.fact9, facts.fact10, facts.fact11, facts.now, facts.record], facts.record, `commerce:owner-write:order.update-parties:${facts.record}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        prepareCommerceOrderLines1: async (facts: {
            record: string;
        }) => nativeOrderStatement('order.lines-delete', [facts.record], facts.record, `commerce:owner-write:order.lines-delete:${facts.record}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        prepareCommerceOrders3: async (facts: {
            record: string;
            companyId: string;
            branch_id: string | number | null;
            departmentId: string | null;
            kind: "sales" | "purchase" | "quote";
            fact5: string;
            partyId: string;
            warehouseId: string | null;
            currency: string | number | null;
            orderDate: string;
            dueDate: string;
            note: string;
            subtotal: number;
            tax: number;
            fact14: string | number | null;
            fact15: string | number | null;
            fact16: string | null;
            fact17: 0 | 1;
            userId: string;
            now: number;
            now2: number;
        }) => nativeOrderStatement('order.create', [facts.record, facts.companyId, facts.branch_id, facts.departmentId, facts.kind, facts.kind, facts.companyId, facts.orderDate, facts.fact5, facts.partyId, facts.warehouseId, facts.currency, facts.orderDate, facts.dueDate, facts.note, facts.subtotal, facts.tax, facts.fact14, facts.fact15, facts.fact16, facts.fact17, facts.userId, facts.now, facts.now2], facts.record, `commerce:owner-write:order.create:${facts.record}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        prepareCommerceOrderLines2: async (facts: {
            id: string;
            record: string;
            productId: string;
            name: string | number | null;
            qty: number;
            price: number;
            taxBps: number;
            subtotal: number;
            tax: number;
            index: number;
            listPrice: number;
            discountBps: number;
            itemType: "stock" | "service";
        }) => nativeOrderStatement('order.lines-create', [facts.id, facts.record, facts.productId, facts.name, facts.qty, facts.price, facts.taxBps, facts.subtotal, facts.tax, facts.index, facts.listPrice, facts.discountBps, facts.itemType], facts.id, `commerce:owner-write:order.lines-create:${facts.id}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        readCommerceFulfillments4: (facts: {
            id: string;
        }) => nativeCommerceReadFirst<Record<string, unknown>>('commerce_rd_fulfillment_by_order', [facts.id], db),
        prepareInventoryOrderReservations3: facts => CommerceInventoryFacts(db).prepareInventoryOrderReservations3(facts),
        prepareCommerceOrders4: async (facts: {
            state: "draft" | "confirmed" | "cancelled" | "submitted" | "converted";
            fact1: string | number | null;
            fact2: boolean;
            userId: string;
            fact4: boolean;
            fact5: boolean;
            fact6: number;
            fact7: boolean;
            fact8: number;
            id: string;
        }) => nativeOrderStatement('order.transition', [facts.state, facts.fact1, facts.fact2, facts.userId, facts.fact4, facts.fact5, facts.fact6, facts.fact7, facts.fact8, facts.id], facts.id, `commerce:owner-write:order.transition:${facts.id}:${facts.state}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        prepareFinanceParties1: facts => CommerceFinanceFacts(db).prepareFinanceParties1(facts),
        prepareCommerceOrders5: async (facts: {
            salesId: string;
            fact1: string;
            userId: string;
            fact3: number;
            fact4: number;
            id: string;
        }) => nativeOrderStatement('order.convert', [facts.salesId, facts.fact1, facts.userId, facts.fact3, facts.fact4, facts.id], facts.salesId, `commerce:owner-write:order.convert:${facts.salesId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        prepareCommerceOrderLines3: async (facts: {
            salesId: string;
            salesId2: string;
            id: string;
        }) => nativeOrderStatement('order.lines-convert', [facts.salesId, facts.salesId2, facts.id], facts.salesId, `commerce:owner-write:order.lines-convert:${facts.salesId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        prepareFinanceJournals1: facts => CommerceFinanceFacts(db).prepareFinanceJournals1(facts),
        prepareFinanceJournalLines1: facts => CommerceFinanceFacts(db).prepareFinanceJournalLines1(facts),
        readAttachments2: facts => CommerceFilesFacts(db).readAttachments2(facts),
        readCommerceOrderLines2: (facts: {
            lineId: string;
            id: string;
        }) => nativeCommerceReadFirst<Row>('commerce_rd_order_line_product', [facts.lineId, facts.id], db),
        readCommerceFulfillmentLines2: (facts: {
            id: string | number | null;
        }) => nativeCommerceReadFirst<{
            subtotal: number;
            tax: number;
        }>('commerce_rd_order_line_fulfillment_totals', [facts.id], db),
        prepareCommerceStock2: (facts: {
            warehouse_id: string | number | null;
            product_id: string | number | null;
        }) => commerceCommerceStockEffects(db).prepareCommerceStock2(facts),
        prepareCommerceStock3: (facts: {
            fact0: number;
            fact1: number;
            warehouse_id: string | number | null;
            product_id: string | number | null;
        }) => commerceCommerceStockEffects(db).prepareCommerceStock3(facts),
        prepareCommerceStockMoves1: (facts: {
            fact0: string;
            warehouse_id: string | number | null;
            product_id: string | number | null;
            fulfillment: string;
            fact4: number;
            fact5: number;
            fact6: number;
        }) => commerceCommerceStockEffects(db).prepareCommerceStockMoves1(facts),
        readCommerceFulfillments5: (facts: {
            fulfillmentId: string;
        }) => nativeCommerceReadFirst<Row>('commerce_rd_fulfillment', [facts.fulfillmentId], db),
        readFinanceJournals1: facts => CommerceFinanceFacts(db).readFinanceJournals1(facts),
        readCommerceFulfillmentLines3: (facts: {
            fulfillmentId: string;
        }) => nativeCommerceReadFirst<{
            subtotal: number;
            tax: number;
        }>('commerce_rd_fulfillment_totals', [facts.fulfillmentId], db),
        prepareFinanceInvoices4: facts => CommerceFinanceFacts(db).prepareFinanceInvoices4(facts),
        prepareCommerceFulfillments4: async (facts: {
            invoice: string;
            fulfillmentId: string;
        }) => nativeOrderStatement('fulfillment.invoice-link', [facts.invoice, facts.fulfillmentId], facts.fulfillmentId, `commerce:owner-write:fulfillment.invoice-link:${facts.fulfillmentId}:${ownerWriteNonce(facts)}`, (ownerWriteActor(facts)), (ownerWriteCompany(facts, actor))),
        readFinanceInvoices1: facts => CommerceFinanceFacts(db).readFinanceInvoices1(facts),
        readCommerceFulfillments6: (facts: {
            source_id: string | number | null;
        }) => nativeCommerceReadFirst<{
            order_id: string;
        }>('commerce_rd_fulfillment_order_id', [facts.source_id], db),
        readFinanceExpenses1: facts => CommerceFinanceFacts(db).readFinanceExpenses1(facts),
        readFinanceSupplierInstructions1: facts => CommerceFinanceFacts(db).readFinanceSupplierInstructions1(facts),
        readAttachmentSets1: facts => CommerceFilesFacts(db).readAttachmentSets1(facts),
        readFinanceAccounts2: facts => CommerceFinanceFacts(db).readFinanceAccounts2(facts),
        prepareFinancePayments1: facts => CommerceFinanceFacts(db).prepareFinancePayments1(facts),
        prepareFinanceAllocations1: facts => CommerceFinanceFacts(db).prepareFinanceAllocations1(facts),
        prepareFinanceInvoices5: facts => CommerceFinanceFacts(db).prepareFinanceInvoices5(facts),
        prepareFinanceExpenses1: facts => CommerceFinanceFacts(db).prepareFinanceExpenses1(facts),
        // Product writes are executed by the native Commerce axum command route.
        prepareCommerceProducts1: (_facts: {
            sku: string; name: string; unit: string; trackingMode: "none" | "serial" | "lot";
            itemType: "stock" | "service"; fact4: number; taxBps: number;
            status: "active" | "archived"; id: string;
        }) => { throw new ApiError(503, 'COMMERCE_OWNER_WRITE_UNAVAILABLE', 'The native Commerce product service is unavailable.'); },
        prepareCommerceProducts2: (_facts: {
            record: string; companyId: string; sku: string; name: string; unit: string;
            trackingMode: "none" | "serial" | "lot"; itemType: "stock" | "service";
            fact6: number; taxBps: number; status: "active" | "archived";
        }) => { throw new ApiError(503, 'COMMERCE_OWNER_WRITE_UNAVAILABLE', 'The native Commerce product service is unavailable.'); },
        prepareFinanceParties2: facts => CommerceFinanceFacts(db).prepareFinanceParties2(facts),
        prepareFinanceParties3: facts => CommerceFinanceFacts(db).prepareFinanceParties3(facts),
        // Warehouse-master write authority is the native Commerce axum command
        // route (see application/commerce.ts saveMaster). These retained effect
        // slots fail closed: no TS SQL and no fallback writer remain.
        prepareCommerceWarehouses1: (_facts: {
            code: string;
            name: string;
            status: "active" | "archived";
            id: string;
        }) => { throw new ApiError(503, 'COMMERCE_WAVE2_UNAVAILABLE', 'The native Commerce warehouse service is unavailable.'); },
        prepareCommerceWarehouses2: (_facts: {
            record: string;
            companyId: string;
            branchId: string;
            code: string;
            name: string;
            status: "active" | "archived";
        }) => { throw new ApiError(503, 'COMMERCE_WAVE2_UNAVAILABLE', 'The native Commerce warehouse service is unavailable.'); },
        readInventoryInTransit1: facts => CommerceInventoryFacts(db).readInventoryInTransit1(facts),
        guardRule1: (facts: {
            key: string;
            guardId: string;
            values: (string | number)[];
            table: string;
            states: string[];
        }) => facts.table === "finance_expenses" ? commerceExpensePaymentEffects(db).version(facts.key, facts.guardId, facts.values, facts.states) : facts.table === "finance_invoices" ? CommerceFinanceFacts(db).invoiceVersion(facts.key, facts.guardId, facts.values, facts.states) : nativeCommerceGuard(db, facts.key, facts.guardId, facts.states.length === 1 ? 'commerce_rd_guard_order_state' : facts.states.length === 2 ? 'commerce_rd_guard_order_states' : (() => { throw new ApiError(503, 'COMMERCE_GUARD_UNAVAILABLE', 'The Commerce order-state guard is unavailable.'); })(), facts.values),
        guardRule2: facts => commerceInventoryJoinedFacts(db).guardRule2(facts),
        guardRule3: (facts: {
            key: string;
            guardId: string;
            values: (string | number | null)[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_warehouse_product_active', facts.values),
        guardRule4: facts => commerceFinanceJoinedFacts(db).guardRule4(facts),
        guardRule5: (facts: {
            key: string;
            guardId: string;
            values: (string | number | null)[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_return_line_remaining', facts.values),
        guardRule6: (facts: {
            key: string;
            guardId: string;
            values: (string | number)[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_return_requested_version', facts.values),
        guardRule7: facts => CommerceFinanceFacts(db).guardRule7(facts),
        guardRule8: (facts: {
            key: string;
            guardId: string;
            values: (string | number)[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_return_requested_version', facts.values),
        guardRule9: facts => CommerceInventoryFacts(db).guardRule9(facts),
        guardRule10: (facts: {
            key: string;
            guardId: string;
            values: (string | number | null)[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_stock_version', facts.values),
        guardRule11: facts => CommerceInventoryFacts(db).guardRule11(facts),
        guardRule12: facts => CommerceInventoryFacts(db).guardRule12(facts),
        guardRule13: facts => CommerceFinanceFacts(db).guardRule13(facts),
        guardRule14: facts => commerceFinanceJoinedFacts(db).guardRule14(facts),
        guardRule15: facts => CommerceFinanceFacts(db).guardRule15(facts),
        guardRule16: facts => commerceFinanceJoinedFacts(db).guardRule16(facts),
        guardRule17: facts => CommerceFinanceFacts(db).guardRule17(facts),
        guardRule18: facts => CommerceSalesFacts(db).guardRule18(facts),
        guardRule19: (facts: {
            key: string;
            guardId: string;
            values: (string | number | null)[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_product_active_version', facts.values),
        guardRule20: facts => CommerceFinanceFacts(db).guardRule20(facts),
        guardRule21: facts => CommerceFinanceFacts(db).guardRule21(facts),
        guardRule22: facts => CommerceFinanceFacts(db).guardRule22(facts),
        guardRule23: facts => CommerceFilesFacts(db).guardRule23(facts),
        guardRule25: (facts: {
            key: string;
            guardId: string;
            values: (string | number | null)[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_order_line_fulfillable', facts.values),
        guardRule26: (facts: {
            key: string;
            guardId: string;
            values: (string | number | null)[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_stock_version', facts.values),
        guardRule30: (facts: {
            key: string;
            guardId: string;
            values: (string | number)[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_fulfillment_invoice_absent', facts.values),
        guardRule31: facts => CommerceFinanceFacts(db).guardRule31(facts),
        guardRule32: facts => CommerceFilesFacts(db).guardRule32(facts),
        guardRule33: facts => CommerceFinanceFacts(db).guardRule33(facts),
        guardRule34: facts => CommerceFinanceFacts(db).guardRule34(facts),
        guardRule35: facts => CommerceFinanceFacts(db).guardRule35(facts),
        guardRule36: facts => CommerceFinanceFacts(db).guardRule36(facts),
        guardRule37: facts => CommerceFinanceFacts(db).guardRule37(facts),
        guardRule38: (facts: {
            key: string;
            guardId: string;
            values: string[];
        }) => commerceExpensePaymentEffects(db).independentClaimant(facts.key, facts.guardId, facts.values),
        guardRule39: (facts: {
            key: string;
            guardId: string;
            values: string[];
        }) => commerceExpensePaymentEffects(db).unclaimed(facts.key, facts.guardId, facts.values),
        guardRule40: (facts: {
            key: string;
            guardId: string;
            values: (string | number)[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_product_company_version', facts.values),
        guardRule41: facts => CommerceFinanceFacts(db).guardRule41(facts),
        guardRule42: facts => CommerceOrganizationFacts(db).guardRule42(facts),
        guardRule43: (facts: {
            key: string;
            guardId: string;
            values: (string | number)[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_warehouse_company_branch_version', facts.values),
        guardRule44: (facts: {
            key: string;
            guardId: string;
            values: string[];
        }) => nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_stock_warehouse_empty', facts.values),
        snapshotMoney: (arg0: WorkContext, arg1: {
            amountUnits: string;
            currencyScale: number;
            sourceType: string;
            sourceId: string;
            amountKind: string;
            transactionDate: string;
            currency: string;
        }) => snapshotMoney(db, arg0, arg1),
        prepareAttachmentBinding: (arg0: WorkContext, arg1: {
            attachmentSetIds: string[];
            bindingContract: {
                targetType: string;
                bindingType: string;
                contexts: {
                    purposeKey: string;
                    componentKind: "action";
                    componentRef: string;
                }[];
            };
            targetId: string;
            expectedTargetVersion: number;
            commandId: string;
            bindingId: string;
        }) => prepareAttachmentBinding(db, arg0, arg1),
        prepareBusinessEvidence: (arg0: WorkContext, arg1: {
            attachmentSetIds: string[];
            targetTypes: string[];
            targetId: string;
            expectedTargetVersion: number;
            commandId: string;
            bindingType: string;
            bindingId: string;
            contexts: {
                purposeKey: string;
                componentKind: "action";
                componentRef: string;
            }[];
        } | {
            attachmentSetIds: string[];
            targetTypes: string[];
            bindingType: string;
            contexts: {
                purposeKey: string;
                componentKind: "action";
                componentRef: string;
            }[];
            targetId: string;
            expectedTargetVersion: number;
            commandId: string;
            bindingId: string;
        }) => prepareBusinessEvidence(db, arg0, arg1),
        prepareReturnCredit: (arg0: WorkContext, arg1: {
            key: string;
            invoiceId: string;
            returnId: string;
            periodId: string;
            entryDate: string;
            postings: Posting[];
        }) => prepareReturnCredit(db, arg0, arg1),
        prepareReturnGoodsFx: (arg0: WorkContext, arg1: {
            invoiceId: string;
            returnId: string;
            key: string;
            periodId: string;
            entryDate: string;
            stockBase: number;
            clearingAccountId: string;
            creditPostings: {
                baseDebit: number;
                baseCredit: number;
                debit: number;
                credit: number;
                accountId: string;
                description?: string | undefined;
                dimensions?: Record<string, string> | undefined;
            }[];
        }) => prepareReturnGoodsFx(db, arg0, arg1),
        snapshotMoneyReversal: (arg0: WorkContext, arg1: {
            sourceType: string;
            sourceId: string;
            amountKind: string;
            transactionDate: string;
            amountUnits: string;
            original: {
                sourceType: string;
                sourceId: string;
                amountKind: string;
            };
        }) => snapshotMoneyReversal(db, arg0, arg1),
        receiptQualityHoldSteps: (arg0: WorkContext, arg1: {
            id: string;
            key: string;
            branchId: string;
            warehouseId: string;
            productId: string;
            lotId: string;
            quantityMilli: number;
            reason: string;
            dueDate: string;
            sourceType: "customer_return";
            sourceId: string;
        } | {
            id: string;
            key: string;
            branchId: string;
            warehouseId: string;
            productId: string;
            quantityMilli: number;
            reason: string;
            dueDate: string;
            sourceType: "customer_return";
            sourceId: string;
        } | {
            id: string;
            key: string;
            branchId: string;
            warehouseId: string;
            productId: string;
            lotId: string;
            quantityMilli: number;
            reason: string;
            dueDate: string;
            sourceId: string;
        }) => receiptQualityHoldSteps(db, arg0, arg1),
        prepareJournal: (arg0: WorkContext, arg1: {
            chartId: string;
            periodId: string;
            entryDate: string;
            currency: string;
            memo: string;
            sourceType: string;
            sourceId: string;
            isOpening: false;
            lines: {
                accountId: string;
                debit: string;
                credit: string;
            }[];
        } | {
            chartId: string;
            periodId: string;
            entryDate: string;
            currency: string;
            fxRate: string;
            sourceType: string;
            sourceId: string;
            memo: string;
            isOpening: false;
            lines: {
                accountId: string;
                debit: string;
                credit: string;
            }[];
        }, arg2: string, arg3: "posted" | "draft") => prepareJournal(db, arg0, arg1, arg2, arg3),
        refundNotifications: (arg0: string, arg1: string, arg2: "approval", arg3: "Posted return requires independent refund approval", arg4: string) => nativeRefundNotification(db, actor!, arg0, arg1, arg2, arg3, arg4),
        getEmployeeRequest: (arg0: WorkContext, arg1: string) => nativeEmployeeRequestDetailVariant(arg0, arg1, cookie, { includeEvidence: false }).then(detail => detail.request as unknown as EmployeeRequest),
        prepareRequestOrderHandoff: (arg0: WorkContext, arg1: string, arg2: string, arg3: string, arg4: number | undefined, arg5: boolean, arg6: string | undefined) => prepareRequestOrderHandoff(db, arg0, arg1, arg2, arg3, arg4, arg5, arg6),
        resolveSalesPricing: (arg0: WorkContext, arg1: {
            kind: "sales" | "purchase" | "quote";
            partyId: string;
            warehouseId: string;
            orderDate: string;
            dueDate: string;
            note: string;
            lines: {
                productId: string;
                quantity: string;
                price: string;
                taxBps: number;
            }[];
            requestId?: string | undefined;
            requestVersion?: number | undefined;
            rfqId?: string | undefined;
            rfqVersion?: number | undefined;
            priceListId?: string | undefined;
            discountReason?: string | undefined;
            expectedVersion?: number | undefined;
        }) => resolveSalesPricing(db, arg0, arg1),
        prepareRfqOrderHandoff: (arg0: WorkContext, arg1: {
            kind: "sales" | "purchase" | "quote";
            partyId: string;
            warehouseId: string;
            orderDate: string;
            dueDate: string;
            note: string;
            lines: {
                productId: string;
                quantity: string;
                price: string;
                taxBps: number;
            }[];
            requestId?: string | undefined;
            requestVersion?: number | undefined;
            rfqId?: string | undefined;
            rfqVersion?: number | undefined;
            priceListId?: string | undefined;
            discountReason?: string | undefined;
            expectedVersion?: number | undefined;
        }, arg2: string, arg3: string, arg4: boolean) => prepareRfqOrderHandoff(db, arg0, arg1, arg2, arg3, arg4),
        confirmedFunctionalFx: (arg0: WorkContext, arg1: string, arg2: string, arg3: string) => confirmedFunctionalFx(db, arg0, arg1, arg2, arg3),
        supplierBillInvoiceHandoff: (arg0: WorkContext, arg1: Row, arg2: {
            expectedVersion: number;
            date: string;
            dueDate: string;
            matchId?: string | undefined;
            matchVersion?: number | undefined;
        }, arg3: string, arg4: string) => supplierBillInvoiceHandoff(db, arg0, arg1, arg2, arg3, arg4),
        assertControlledThaiTaxPaymentOwner: (arg0: WorkContext, arg1: string) => assertControlledThaiTaxPaymentOwner(db, arg0, arg1),
        replayCommand: (...args) => replayCommand(db, ...args),
        commitCommand: (...args) => nativeCommerceCommandCommit(db, ...args),
        pages: (actor, query) => commercePages(db, actor, query)
    };
}
type ManufacturingStockMasterMoneyCapture={money:import("@erpx/finance-server/public/manufacturing-initial-physical-stock-master-sources").ManufacturingInitialPhysicalStockProductMoney|null;errorCode?:string};
function applicationFor(owner?:SqlDatabase,masterCapture?:ManufacturingStockMasterMoneyCapture){return createCommerceApplication<SqlStatement>({clock:{now:()=>Date.now()},nativeOwnerWrite:nativeCommerceOwnerWrite,nativeWarehouseSave:nativeWarehouseSave as never,require:requirePermission,error:(status,code,message)=>new ApiError(status,code,message),hash:sha256,forActor:async actor=>{
 const original=unit(owner??(await holdingResources(actor.holdingId)).write,actor);
 if(!masterCapture)return original;
 return {...original,snapshotMoney:async(quoteActor,input)=>{const plan=await original.snapshotMoney(quoteActor,input);if(masterCapture.money)throw new ApiError(409,masterCapture.errorCode??'MANUFACTURING_INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED','The original product command produced more than one price capture.');masterCapture.money={input:{...input},amountUnits:plan.amountUnits,usdUnits:plan.usdUnits,currencyScale:plan.currencyScale,rateId:plan.rateId,usedLatestFallback:plan.usedLatestFallback};return plan;}};
},forContext:async()=>{throw new Error('No registry context for this service');},attachmentReadable:attachmentsV2Readable,returnCompletionValues});}
/** Same-owner composition only. The public closed master commands supply their
 * already owned transaction; this bridge has no pool fallback or public port. */
export async function createManufacturingInitialPhysicalStockMasterInTransaction(database:SqlDatabase,actor:WorkContext,kind:'products'|'warehouses',input:unknown,key:string){
 const capture:ManufacturingStockMasterMoneyCapture={money:null};
 const result=await applicationFor(database,capture).saveMaster(actor,kind,null,input,key);
 return {result,money:capture.money};
}
const application = applicationFor();
export function commerceOverview(actor: WorkContext) { return application.commerceOverview(actor); }
export async function workOrderRows(actor: WorkContext, provided?: SqlDatabase, cookie: string | null = null) { const database=provided??(await holdingResources(actor.holdingId)).write;return application.workOrderRows(actor,unit(database,actor,cookie)); }

export function changeOrderReservation(actor: WorkContext, id: string, raw: unknown, key: string, ownerWrite?: SqlDatabase) {
 const input=raw as {action?:string};
 return withCommercePurchasedCommand(actor,{operation:"commerce.stock.reserve",key,target:{type:"order",id},purpose:input?.action==="release"?"settle-existing":"new-work",permissions:["inventory.prepare"],stock:true},database=>applicationFor(database).changeOrderReservation(actor,id,raw,key,unit(database)),ownerWrite);
}
export function requestCommerceReturn(actor: WorkContext, fulfillmentId: string, input: z.input<typeof returnRequestSchema>, key: string, ownerWrite?: SqlDatabase) {
 return withCommercePurchasedCommand(actor,{operation:"commerce.return.request",kindAuthority:true,key,target:{type:"fulfillment",id:fulfillmentId},purpose:"settle-existing",permissions:[]},database=>applicationFor(database).requestCommerceReturn(actor,fulfillmentId,input,key,unit(database)),ownerWrite);
}
export function decideCommerceReturn(actor: WorkContext, returnId: string, action: "approve" | "reject", input: z.infer<typeof returnDecisionSchema>, key: string) {
 return withCommercePurchasedCommand(actor,{operation:`commerce.return.${action}`,key,target:{type:"return",id:returnId},purpose:"settle-existing",permissions:["commerce.approve"],stock:action==="approve",financial:action==="approve"},database=>applicationFor(database).decideCommerceReturn(actor,returnId,action,input,key));
}
export function completeCommerceReturn(actor: WorkContext, returnId: string, input: z.infer<typeof returnCompleteSchema>, key: string) {
 return withCommercePurchasedCommand(actor,{operation:"commerce.return.complete",key,target:{type:"return",id:returnId},purpose:"settle-existing",permissions:["finance.write","finance.approve"],financial:true},database=>applicationFor(database).completeCommerceReturn(actor,returnId,input,key));
}
export function saveOrder(actor: WorkContext, id: string | null, input: z.infer<typeof orderSchema>, key: string, ownerWrite?: SqlDatabase, cookie: string | null = null) {
 return withCommercePurchasedCommand(actor,{operation:id?"commerce.order.update":"commerce.order.create",kindAuthority:true,key,target:id?{type:"order",id}:{type:"new",id:`order-${key}`,kind:input.kind},purpose:"new-work",permissions:[input.kind==="purchase"?"commerce.purchase":"commerce.sales"]},database=>applicationFor(database).saveOrder(actor,id,input,key,unit(database,actor,cookie)),ownerWrite);
}
export function transitionOrder(actor: WorkContext, id: string, input: z.infer<typeof transitionSchema>, key: string, ownerWrite?: SqlDatabase) {
 return withCommercePurchasedCommand(actor,{operation:`commerce.order.${input.action}`,kindAuthority:true,key,target:{type:"order",id},purpose:["cancel","return"].includes(input.action)?"settle-existing":"new-work",permissions:input.action==="approve"?["commerce.approve"]:[],convert:input.action==="convert"},database=>applicationFor(database).transitionOrder(actor,id,input,key,unit(database)),ownerWrite);
}
export function invoiceFulfillment(actor: WorkContext, fulfillmentId: string, input: z.infer<typeof invoiceFromDeliverySchema>, key: string) {
 return withCommercePurchasedCommand(actor,{operation:"commerce.invoice.create",key,target:{type:"fulfillment",id:fulfillmentId},purpose:"settle-existing",permissions:["finance.write"],transactional:true,financial:true},database=>applicationFor(database).invoiceFulfillment(actor,fulfillmentId,input,key));
}
export function settleInvoice(actor: WorkContext, invoiceId: string, input: z.input<typeof settlementSchema>, key: string) {
 return withCommercePurchasedCommand(actor,{operation:"commerce.invoice.settle",key,target:{type:"invoice",id:invoiceId},purpose:"settle-existing",permissions:["finance.write"],transactional:true,financial:true},async database=>{const result=await applicationFor(database).settleInvoice(actor,invoiceId,input,key);await ensureCustomerReceipt(database,actor,result.paymentId);return result;});
}
export function prepareInvoiceSettlement(write: SqlDatabase, actor: WorkContext, invoice: Row, expense: Row | null, input: z.infer<typeof settlementSchema>, key: string) { return application.prepareInvoiceSettlement(unit(write), actor, invoice, expense, input, key); }
export async function saveMaster(actor: WorkContext, kind: "products" | "parties" | "warehouses", id: string | null, input: unknown, key: string) {
    try { return await application.saveMaster(actor, kind, id, input, key); }
    catch (error) {
        if (error instanceof Error && error.message.includes("ITEM_TYPE_LOCKED")) throw new ApiError(409, "ITEM_TYPE_LOCKED", "This item has document or stock history. Create a new catalogue item to use a different type.");
        throw error;
    }
}
export function commercePage(actor: WorkContext, query: {
    view: string;
    kind?: string;
    q?: string;
    cursor?: string;
    movementCursor?: string;
    new?: string;
    edit?: string;
    request?: string;
    status?: string;
    startDate?: string;
    endDate?: string;
}) {
 if(["quote","sales","purchase"].includes(query.view))return holdingResources(actor.holdingId).then(async({write})=>{await requireCommercePurchasedRead(write,actor,query.view as "quote"|"sales"|"purchase");return application.commercePage(actor,query);});
 return application.commercePage(actor, query);
}

/** Same Commerce owner, same actual native application and supplied transaction.
 * This bridge is private to the two closed POS master commands. */
export async function createPosStartupMasterInTransaction(database:SqlDatabase,actor:WorkContext,kind:'products'|'warehouses',input:unknown,key:string){
 const capture:ManufacturingStockMasterMoneyCapture={money:null,errorCode:'POS_STARTUP_SOURCE_CHANGED'};
 const result=await applicationFor(database,capture).saveMaster(actor,kind,null,input,key);
 return {result,money:capture.money};
}

/** Sales service catalogue joins the original product writer in its owned unit. */
export async function createSalesServiceProductInTransaction(database:SqlDatabase,actor:WorkContext,input:unknown,key:string){
 const capture:ManufacturingStockMasterMoneyCapture={money:null,errorCode:'SALES_SERVICE_PRODUCT_SOURCE_CHANGED'};
 const result=await applicationFor(database,capture).saveMaster(actor,'products',null,input,key);return {result,money:capture.money};
}
