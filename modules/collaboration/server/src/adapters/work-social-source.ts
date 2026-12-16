import 'server-only';
import {nativeOperationsReadSql} from '@erpx/operations-server/public/native-operations-read';
import {socialPmsSourceFacts} from '@erpx/pms-server/public/social-source-facts';
import {workOperationsSettlementSources} from '@erpx/operations-server/public/work-package-obligation-sources';
import {nativeInboxSqlFragment} from './native-inbox-statements';
const frag=(kind:string)=>nativeInboxSqlFragment('system',kind);
/** Owner-owned source-binding aggregate for one code-owned alias; the native
 * Collaboration owner plans the fixed bytes per alias. */
export async function operationalHandoverBindings(alias:'p'|'post'){return frag(`operational_handover_bindings_${alias}`);}
async function socialPmsSourceFactExists(rows:string,alias:string,sourceRef:string,companyRef:string){const [head,rowsClose,where,id,and,company]=await Promise.all([frag('social_pms_source_fact_exists_head'),frag('social_pms_source_fact_exists_rows_close'),frag('social_pms_source_fact_exists_where'),frag('social_pms_source_fact_exists_id'),frag('social_pms_source_fact_exists_and'),frag('social_pms_source_fact_exists_company')]);return `${head}${rows}${rowsClose}${alias}${where}${alias}${id}${sourceRef}${and}${alias}${company}${companyRef})`;}
/** Only the immutable original Operations publication receipt proves this
 * foundation. A caller-supplied purpose, source label or key cannot mint it. */
export async function operationalHandoverReceiptPredicate(alias:'p'|'post'){return frag(`operational_handover_receipt_predicate_${alias}`);}
/** Code-owned aliases only. Every source must resolve to the included native
 * owner; one foreign label never licenses mixed ordinary or missing sources. */
export async function workSocialNativePostPredicate(alias:'p'|'post'){
 const [projectSources,head,receipt,close,mid,includedHead,includedTail,includedClose,excludedHead,excludedClose,pms]=await Promise.all([nativeOperationsReadSql('operations_rd_project_social_purchase_sources'),frag('work_social_native_post_head'),operationalHandoverReceiptPredicate(alias),frag('work_social_handover_receipt_close'),frag('work_social_native_source_exists_mid'),frag('work_social_included_project_head'),frag('work_social_included_project_tail'),frag('work_social_included_project_close'),frag('work_social_native_post_excluded_head'),frag('work_social_native_post_excluded_close'),socialPmsSourceFactExists(socialPmsSourceFacts,'included_pms','native_source.source_id',`${alias}.company_id`)]);
 const included=`${includedHead}${projectSources.sql}${includedTail}${alias}${includedClose}${pms}`;
 return `${alias}${head}${receipt}${close}${alias}${mid}${alias}${excludedHead}${included}${excludedClose}`;
}
/** A historical publish receipt cannot prove an orphaned business source has
 * settled. Raw Company obligations retain it even when no actor can see it. */
export async function workSocialUnresolvedPostPredicate(){const [projectSources,head,taskTail,projectTail,pms]=await Promise.all([nativeOperationsReadSql('operations_rd_project_social_purchase_sources'),frag('work_social_unresolved_head'),frag('work_social_unresolved_task_tail'),frag('work_social_unresolved_project_tail'),socialPmsSourceFactExists(socialPmsSourceFacts,'source_pms','unresolved_source.source_id','p.company_id')]);return `${head}${workOperationsSettlementSources.tasks}${taskTail}${projectSources.sql}${projectTail}${pms}))`;}
