import 'server-only';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeFilesReadAll} from './native-files-command';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
/** Observe only denial events actually written by the original Files reader.
 * An owner may commit that denial without releasing bytes after repeating its
 * current authority/source guards. No caller can supply an audit event. */
export async function attachmentDeniedReadAudits(database:SqlDatabase,actor:WorkContext,linkId:string){return (await nativeFilesReadAll<{id:string;reason:string|null;witness:string}>('RD_FILES_PORTAL_DENIED_READ_AUDITS',[actor.companyId,actor.userId,linkId],database,actor.companyId,actor)).results;}
