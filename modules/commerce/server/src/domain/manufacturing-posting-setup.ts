import {salesGoodsPostingSetupSchema} from '@erpx/commerce-server/domain/sales-goods-posting-setup';
import type {SalesGoodsPostingSetupInput,SalesGoodsPostingSetupView} from '@erpx/commerce-server/domain/sales-goods-posting-setup';
/** The same original nine real accounts and explicit approved-default edition.
 * No source, entitlement or account role is selected by caller metadata. */
export const manufacturingPostingSetupSchema=salesGoodsPostingSetupSchema;
export type ManufacturingPostingSetupInput=SalesGoodsPostingSetupInput;
export type ManufacturingPostingSetupView=Omit<SalesGoodsPostingSetupView,'unavailableReason'> & {
 unsupportedExistingMapping:boolean;
 unavailableReason:'authority-required'|'purchase-required'|'history-requires-review'|'sales-defaults-required'|null;
};
