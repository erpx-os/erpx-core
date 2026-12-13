import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import type {Row} from "@erpx/commerce-server/public/commerce-contracts";
import {isOwnedTransactionDatabase} from "@erpx/platform-runtime-server/public/runtime/postgres";
import {nativeSalesGuard,nativeSalesReadAll,nativeSalesReadRows} from "./native-sales-read";
export function CommerceSalesFacts(db:SqlDatabase){return {
/** Owner-local active price-list reads and the active price-list guard. The
 * fixed SQL is owned by the native Sales contracts; no TS SQL mirror remains.
 * Both reads page at 500 rows on their statement cursor: an owned transaction
 * handle (the locked sales editor) stays on caller-unit plan transport, an
 * autocommit handle (commerce overview) pages the Rust read-execute pool. */
readSalesPriceLists1:async(facts:{companyId:string;})=>{const rows:Row[]=[];let cust:string|null='',name='',id='';for(;;){const page:Row[]=isOwnedTransactionDatabase(db)?(await nativeSalesReadAll<Row>('sales_rd_price_list_active',[facts.companyId,cust,cust,name,id,cust,500],db)).results:await nativeSalesReadRows<Row>('sales_rd_price_list_active',[facts.companyId,cust,cust,name,id,cust,500]);rows.push(...page);if(page.length<500)return{results:rows,success:true,meta:{changes:0,duration:0}};const last:Row=page[page.length-1]!;cust=last.customer_id===null?null:String(last.customer_id);name=String(last.name);id=String(last.id);}},
readSalesPriceListItems1:async(facts:{companyId:string;})=>{const rows:Row[]=[];let guard:string|null=null,list='',ord=0;for(;;){const page:Row[]=isOwnedTransactionDatabase(db)?(await nativeSalesReadAll<Row>('sales_rd_price_list_items_active',[facts.companyId,guard,list,ord,500],db)).results:await nativeSalesReadRows<Row>('sales_rd_price_list_items_active',[facts.companyId,guard,list,ord,500]);rows.push(...page);if(page.length<500)return{results:rows,success:true,meta:{changes:0,duration:0}};const last:Row=page[page.length-1]!;guard=list=String(last.price_list_id);ord=Number(last.ordinal);}},
guardRule18:(facts:{key:string;guardId:string;values:(string | number | null)[];})=>nativeSalesGuard(db,facts.key,facts.guardId,'sales_guard_price_list_active',facts.values)
};}
