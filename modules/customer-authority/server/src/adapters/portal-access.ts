import "server-only";
import type { SqlDatabase } from "@erpx/platform-runtime-server/public/runtime/types";
type CustomerPortalBindingScope = { id: string; company_id: string; branch_id: string | null; department_id: string | null; version: number };
import {customerPortalPurchaseAllowed} from '@erpx/customer-authority-server/adapters/portal-read-purchases';
import {nativePortalReadFirst} from './native-owner-read';
export async function readCustomerPortalBindingScope(db:SqlDatabase,actor:{userId:string;email:string},bindingId:string,now:number) {
  const row=await nativePortalReadFirst<CustomerPortalBindingScope>('customer_authority_rd_portal_binding_scope',[actor.userId,actor.email.toLowerCase(),bindingId,actor.email.toLowerCase(),now],db);
  return row&&await customerPortalPurchaseAllowed(db,row.company_id,'history')?row:null;
}
