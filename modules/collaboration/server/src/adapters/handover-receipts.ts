import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import type {StaffActor} from '@erpx/operations-server/public/staff-policy';
import type {HandoverAcknowledgement} from '@erpx/operations-server/public/handover';
import {workSocialReadScope} from '@erpx/collaboration-server/public/work-social-read-policy';
import {nativeOwnerReadAll} from './native-owner-read';
/** Batch projection of exactly the native recipient/acknowledgement rows used
 * by Operations. Current source visibility remains in this one native read. */
export async function readableHandoverReceipts(database:SqlDatabase,actor:StaffActor,ids:readonly string[]):Promise<HandoverAcknowledgement[]>{
 if(!ids.length)return [];const scope=await workSocialReadScope(database,actor),now=Date.now();
 return (await nativeOwnerReadAll<HandoverAcknowledgement>(database,actor.companyId,'readable_handover_receipts',[...scope.args,actor.userId,actor.userId,JSON.stringify(ids),actor.companyId,actor.userId,now,now,actor.assignmentId],{ctePrefix:scope.prefixKey,runtimePredicate:scope.whereKey})).results;
}
