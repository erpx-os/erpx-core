import "server-only";
import type {SqlDatabase,SqlStatement} from "@erpx/platform-runtime-server/public/runtime/types";
import type {TargetRow} from "@erpx/files-server/public/contracts/attachments-operational";
import { nativeCommerceReadFirst } from './native-commerce-read';
/** No remaining operational Commerce target owns a versioned record here. */
export function OperationalAttachmentCommerceFacts(db:SqlDatabase){return {
readCommerceOrders1:(facts:{targetId:string;companyId:string;})=>nativeCommerceReadFirst<TargetRow & { state: string }>('commerce_rd_order_attachment_purchase',[facts.targetId,facts.companyId],db),
readCommerceOrders2:(facts:{targetId:string;companyId:string;})=>nativeCommerceReadFirst<TargetRow>('commerce_rd_order_attachment_quote_sales',[facts.targetId,facts.companyId],db),versionGuard:(_commandId:string,_targetType:string,_targetId:string,_companyId:string,_version:number,_index:number):SqlStatement|null=>null,versionStep:(_targetType:string,_targetId:string,_expectedVersion:number,_now:number):SqlStatement|null=>null
};}
