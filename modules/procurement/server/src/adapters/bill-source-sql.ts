import "server-only";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {nativeProcurementFragment} from "./native-procurement-read";

/** Supplier-bill whole-predicate fragments plan in Rust per alias and
 * variant (purchase clock, TRUE, denied-with-owner); no SQL is composed
 * here. Only the production aliases are registered — any other alias
 * fails closed like the native read bridge. */
const ALIASES=new Set(["r","procurement_bill_source"]);
export async function supplierBillFragment(alias:string,variant:"clock"|"true"|"denied"):Promise<string>{
 if(!ALIASES.has(alias))throw new ApiError(503,"PROCUREMENT_NATIVE_READ_UNAVAILABLE","The native Procurement read service is unavailable.");
 return nativeProcurementFragment(variant==="denied"?`procurement_frag_bill_denied_${alias}`:`procurement_frag_bill_${alias}_${variant}`);
}
