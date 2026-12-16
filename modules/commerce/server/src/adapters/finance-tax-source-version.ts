import "server-only";
import type {SqlDatabase} from "@erpx/platform-runtime-server/public/runtime/types";
import { nativeCommerceGuard, nativeCommerceReadFirst } from "./native-commerce-read";
/** Tax register source reads and guards use the caller's existing connection. */
export function financeTaxSourceVersion(db:SqlDatabase){return {
 read:(id:string,companyId:string)=>nativeCommerceReadFirst<{version:number}>('commerce_rd_return_version_by_company',[id,companyId],db),
 guard:(key:string,label:string,id:string,companyId:string,version:number)=>nativeCommerceGuard(db,key,label,'commerce_rd_guard_return_version',[id,companyId,version]),
};}
