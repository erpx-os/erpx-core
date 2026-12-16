import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import { executeNativeFirst } from '@erpx/platform-runtime-server/public/native-plan';
import { planIdentityStatement } from './native-control-read-plan';
import { planIdentityControlRead } from './native-control-read-plan';

/** Native sanitized review/migration evidence, with the exact optional directory
 * connection. This private witness grants neither IAM nor directory authority. */
export function isIamAttachmentReadTarget(target:string){return target==='iam_review'||target==='iam_migration';}
export function iamAttachmentReadSourceLocks(database:SqlDatabase){return [planIdentityStatement(database, 'pc_attachment_read_locks', [])];}
export async function iamAttachmentReadSourceImage(database:SqlDatabase,actor:WorkContext,type:string,id:string){
 if(!isIamAttachmentReadTarget(type))return null;
 if(type==='iam_review')return executeNativeFirst<string>(database, await planIdentityControlRead('pc_attachment_review_image',[id,actor.companyId]), 'image');
 return executeNativeFirst<string>(database, await planIdentityControlRead('pc_attachment_migration_image',[id,actor.companyId]), 'image');
}
