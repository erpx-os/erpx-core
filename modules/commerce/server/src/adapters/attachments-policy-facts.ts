import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeCommerceReadFirst } from './native-commerce-read';
type Descriptor={company_id:string;branch_id:string|null;department_id:string|null;version:number};
/** Closed descriptor kinds; unknown targets fail closed before any SQL. */
export function policyCommerceFacts(db:SqlDatabase){return {readDescriptor:(facts:{targetId:string;companyId:string;targetType:string;}):Promise<Descriptor|null>=>{
 switch(facts.targetType){
  case "purchase_order":return nativeCommerceReadFirst<Descriptor>('commerce_rd_policy_purchase_order_descriptor',[facts.targetId,facts.companyId],db);
  case "product":return nativeCommerceReadFirst<Descriptor>('commerce_rd_policy_product',[facts.targetId,facts.companyId],db);
  case "commerce_order":return nativeCommerceReadFirst<Descriptor>('commerce_rd_policy_commerce_order',[facts.targetId,facts.companyId],db);
  case "commerce_order_delivery":return nativeCommerceReadFirst<Descriptor>('commerce_rd_policy_commerce_order_delivery',[facts.targetId,facts.companyId],db);
  case "commerce_return":return nativeCommerceReadFirst<Descriptor>('commerce_rd_policy_commerce_return',[facts.targetId,facts.companyId],db);
  default:return Promise.resolve(null);
 }
},readSalesDelivery:(facts:{targetId:string;companyId:string;})=>{return nativeCommerceReadFirst<{ company_id: string; branch_id: string | null; department_id: string | null; version: number; }>('commerce_rd_policy_sales_delivery',[facts.targetId,facts.companyId],db);},readPurchaseReceipt:(facts:{targetId:string;companyId:string;})=>{return nativeCommerceReadFirst<{ company_id: string; branch_id: string | null; department_id: string | null; version: number; }>('commerce_rd_policy_purchase_receipt',[facts.targetId,facts.companyId],db);},readFulfillment:(facts:{targetId:string;companyId:string;})=>{return nativeCommerceReadFirst<{ company_id: string; branch_id: string | null; department_id: null; kind: string; version: number; }>('commerce_rd_policy_fulfillment',[facts.targetId,facts.companyId],db);},readPurchaseOrder:(facts:{targetId:string;companyId:string;})=>{return nativeCommerceReadFirst<{ company_id: string; branch_id: string | null; department_id: string | null; version: number; }>('commerce_rd_policy_purchase_order',[facts.targetId,facts.companyId],db);},readProduct:(facts:{targetId:string;companyId:string;})=>{return nativeCommerceReadFirst<{ company_id: string; branch_id: null; department_id: null; version: number; }>('commerce_rd_policy_product',[facts.targetId,facts.companyId],db);}};}
