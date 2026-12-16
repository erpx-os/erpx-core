import 'server-only';
import {nativeCommerceReadPlan} from "./native-commerce-read";
/** Existing receipt tables only: pre1062 ordinary readers cannot query an absent
 * native relation. Once installed, reciprocal constraints protect this lineage.
 * Family-25: the source-rows text is the Rust-owned fragment
 * `commerce_rd_service_parts_posting_source_rows` (`native_commerce_read_sql.rs`),
 * byte-identical to the retired literal. Planned once through the owner
 * command-plan route and cached; a rejected plan evicts so the next call
 * retries. */
let cache:Promise<string>|undefined;
export function servicePartsPostingSourceRows():Promise<string>{
if(!cache){cache=nativeCommerceReadPlan("commerce_rd_service_parts_posting_source_rows",[]).then(plan=>plan.sql);cache.catch(()=>{cache=undefined;});}
return cache;
}
