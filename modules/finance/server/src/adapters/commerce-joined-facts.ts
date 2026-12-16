import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from "@erpx/commerce-server/public/commerce-contracts";
import {
  nativeFinanceGuard, nativeFinanceReadAll, nativeFinanceReadFirst,
  
} from './native-finance-read';
export function commerceFinanceJoinedFacts(db:SqlDatabase){return {
readCommerceSettings1: async (facts: {
            companyId: string;
        }) => await nativeFinanceReadFirst<Row>('finance_rd_commerce_settings_image', [facts.companyId], db) ?? await nativeFinanceReadFirst<Row>('finance_rd_commerce_sales_defaults', [facts.companyId], db),
readCommerceOrders1: (facts: {
            id: string;
            fact1: Array<string | null>;
        }) => nativeFinanceReadFirst<Row>('finance_rd_commerce_order_row', [facts.id, ...facts.fact1], db),
readCommerceOrders2: (facts: {
            fact0: Array<string | null>;
        }) => nativeFinanceReadAll<Row>('finance_rd_commerce_order_list', facts.fact0, db),
readCommerceOrders3: (facts: {
            fact0: Array<string | null>;
        }) => nativeFinanceReadAll<Row>('finance_rd_commerce_order_work_list', facts.fact0, db),
readCommerceFulfillments1: (facts: {
            id: string;
        }) => nativeFinanceReadAll<Row>('finance_rd_commerce_fulfillment_list', [facts.id], db),
readCommerceReturns1: (facts: {
            id: string;
        }) => nativeFinanceReadAll<Row>('finance_rd_commerce_return_list', [facts.id], db),
readCommerceFulfillments2: (facts: {
            fulfillmentId: string;
        }) => nativeFinanceReadFirst<Row>('finance_rd_commerce_fulfillment_row', [facts.fulfillmentId], db),
readCommerceReturns2: (facts: {
            returnId: string;
            companyId: string;
        }) => nativeFinanceReadFirst<Row>('finance_rd_commerce_return_row', [facts.returnId, facts.companyId], db),
readCommerceFulfillments3: (facts: {
            fulfillment_id: string | number | null;
            companyId: string;
        }) => nativeFinanceReadFirst<Row>('finance_rd_commerce_fulfillment_journal', [facts.fulfillment_id, facts.companyId], db),
readCommerceReturns3: (facts: {
            returnId: string;
            companyId: string;
        }) => nativeFinanceReadFirst<Row>('finance_rd_commerce_return_invoice', [facts.returnId, facts.companyId], db),
guardRule4: (facts: {
            key: string;
            guardId: string;
            values: (string | number)[];
        }) => nativeFinanceGuard('finance_guard_commerce_fulfillment_invoiced', facts.key, facts.guardId, facts.values),
guardRule14: (facts: {
            key: string;
            guardId: string;
            values: (string | number | null)[];
        }) => nativeFinanceGuard('finance_guard_commerce_return_posted', facts.key, facts.guardId, facts.values),
guardRule16: (facts: {
            key: string;
            guardId: string;
            values: string[];
        }) => nativeFinanceGuard('finance_guard_commerce_return_fx_journal', facts.key, facts.guardId, facts.values)
};}
