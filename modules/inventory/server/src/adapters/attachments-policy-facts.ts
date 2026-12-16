import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import {nativeInventoryReadFirst} from './native-inventory-read';
/**
 * Owner-native descriptor reads. The retired adapter interpolated a per-target
 * descriptor (table/branch/version columns, NULL department, empty extra); all
 * descriptors in use resolve to the five fixed owner plans below, so this
 * module emits no SQL. An unknown target type still fails closed with null.
 */
const descriptorKinds:Record<string,string>={
  landed_cost: 'inventory_rd_attachment_descriptor_landed_cost',
  stock_count: 'inventory_rd_attachment_descriptor_stock_count',
  inventory_stock_count: 'inventory_rd_attachment_descriptor_stock_count',
  stock_transfer: 'inventory_rd_attachment_descriptor_transfer',
  inventory_transfer: 'inventory_rd_attachment_descriptor_transfer',
  inventory_transit: 'inventory_rd_attachment_descriptor_transit',
  inventory_lot: 'inventory_rd_attachment_descriptor_lot',
};
export function policyInventoryFacts(db:SqlDatabase){return {
readDescriptor:(facts:{targetId:string;companyId:string;targetType:string;})=>{
  const kind=descriptorKinds[facts.targetType];
  if(!kind)return Promise.resolve(null);
  return nativeInventoryReadFirst<{ company_id: string; branch_id: string | null; department_id: string | null; version: number; }>(kind,[facts.targetId,facts.companyId],db);
},
readTransit:(facts:{targetId:string;companyId:string;})=>nativeInventoryReadFirst<{ company_id: string; source_branch_id: string; target_branch_id: string; version: number; }>('inventory_rd_transit_attachment_descriptor',[facts.targetId,facts.companyId],db)};}
