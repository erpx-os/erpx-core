import 'server-only';
import {createHash} from 'node:crypto';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import {requireQueuedCommandAuthority} from '@erpx/identity-access-server/public/queued-command-authority';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {ApiError} from '@erpx/platform-runtime-server/public/http';
import {legalPackageEnforcementMode} from '@erpx/commercial-server/adapters/development-package-enforcement';
import type {LegalKind} from '@erpx/legal-server/domain/model';
import {visibility} from '@erpx/legal-server/adapters/legal/access';
import {scheduledFeaturePredicate} from "@erpx/pms-server/public/feature-availability";
import {engineeringVerificationPredicate, engineeringVerificationContext} from "@erpx/platform-administration-server/public/engineering-verification";
import {legalRetentionAuthorization} from '@erpx/collaboration-server/public/native/native-legal-retention-authorization';
import {nativeLegalReadFirst, nativeLegalReadAll} from './native-legal-read';
type Source={id:string;item_id:string;company_id:string;kind:LegalKind;item_version:number;requested_by:string;approved_by:string|null;image:string};
async function source(database:SqlDatabase,id:string){return nativeLegalReadFirst<Source>('legal_rd_retention_execution_source',[id],database);}
const hash=(image:string)=>createHash('sha256').update(image).digest('hex');
/** Byte-identical independent-review guard; both assertions prepare and run it. */
function queuedAuthority(actor:WorkContext){const {holdingId,holdingSlug,holdingName,companyId,branchId,departmentId,userId,assignmentId,role,authority,iam,name,email,scope,assignmentScope,inherited,modules}=actor;return {holdingId,holdingSlug,holdingName,companyId,branchId,departmentId,userId,assignmentId,role,authority,iam,name,email,scope,assignmentScope,inherited,modules,assignments:[],workspaces:[]};}
/** Called only after the original complete approve/retry receipt in its owned
 * transaction. Original approvals and populated legacy rows are never rewritten. */
export async function recordLegalRetentionExecution(database:SqlDatabase,actor:WorkContext,key:string,operation:string,raw:unknown){
 if(await legalPackageEnforcementMode()==='disabled'||!['retention.approve','retention.retry'].includes(operation))return;
 const input=raw as {requestId?:unknown},id=typeof input?.requestId==='string'?input.requestId:null,original=id?await source(database,id):null;
 if(!original||original.company_id!==actor.companyId||!original.approved_by)throw new ApiError(409,'LEGAL_RETENTION_SOURCE_CHANGED','The original approved destruction source is unavailable.');
 if((await nativeLegalReadAll<{same:boolean}>('legal_rd_retention_same_person',[actor.userId,original.requested_by,actor.companyId],database)).results[0]?.same)throw new ApiError(403,'LEGAL_INDEPENDENT_REVIEW','An independent current manager must authorize retained destruction work.');
 if(operation==='retention.approve'&&original.approved_by!==actor.userId)throw new ApiError(409,'LEGAL_RETENTION_SOURCE_CHANGED','The original approval identity changed.');
 const bound=await requireQueuedCommandAuthority(database,actor,'legal.destroy');
 await requireSourceAccess(database,bound,original.item_id);
 await legalRetentionAuthorization(database).authorize({ key, companyId: actor.companyId, destructionId: original.id, itemId: original.item_id, kind: operation==='retention.approve'?'approve':'retry', userId: actor.userId, assignmentId: actor.assignmentId, authority: JSON.stringify(queuedAuthority(bound)), sourceHash: hash(original.image), itemVersion: original.item_version, now: Date.now() });
}
async function requireSourceAccess(database:SqlDatabase,actor:WorkContext,itemId:string){const visible=visibility(actor);const scheduled=scheduledFeaturePredicate('i.company_id','legal');const engContext=engineeringVerificationContext();const vis=actor.role==='legal_requester'?'r':'n';let kind:string|null=null;let extra:(string|number|null)[]=[];if(scheduled==='TRUE')kind=vis==='n'?'legal_rd_retention_source_access_n':'legal_rd_retention_source_access_r';else if(process.env.NODE_ENV==='production'&&engineeringVerificationPredicate('engineering_subject.company_id')==='FALSE'&&scheduled.startsWith('EXISTS(')&&scheduled.includes("FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal'"))kind=vis==='n'?'legal_rd_retention_source_access_n_prod':'legal_rd_retention_source_access_r_prod';else if(engContext&&scheduled.includes('engineering_verification_contexts')){kind=vis==='n'?'legal_rd_retention_source_access_n_eng':'legal_rd_retention_source_access_r_eng';extra=['enf',scheduled];}if(!kind)throw new ApiError(500,'NATIVE_LEGAL_READ_PLAN_INVALID','The native Legal read plan was invalid.');if(!await nativeLegalReadFirst(kind,[itemId,...visible.values,...extra],database))throw new ApiError(403,'LEGAL_RETENTION_ACCESS_CHANGED','The exact retained Legal source is unavailable to its original queued reviewer.');}
