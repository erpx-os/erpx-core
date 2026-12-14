import 'server-only';
import {nativeCommerceReadPlan} from "./native-commerce-read";
/** Existing-table-only identity for readers before1060. The additive native
 * reciprocal constraints guarantee a committed private confirmation has its
 * immutable source row. This never relabels an initialize receipt. */
export const manufacturingExistingPostingMarker='_manufacturingExistingPostingSetup';
let cache:Promise<string>|undefined;
/** Family-25: the receipt-rows text is the Rust-owned fragment
 * `commerce_rd_manufacturing_posting_receipt_rows`
 * (`native_commerce_read_sql.rs`), byte-identical to the retired literal.
 * Planned once through the owner command-plan route and cached; a rejected
 * plan evicts so the next call retries. */
export function manufacturingPostingSetupReceiptRows():Promise<string>{
if(!cache){cache=nativeCommerceReadPlan("commerce_rd_manufacturing_posting_receipt_rows",[]).then(plan=>plan.sql);cache.catch(()=>{cache=undefined;});}
return cache;
}
