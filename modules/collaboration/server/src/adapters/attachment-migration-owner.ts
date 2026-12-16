import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOwnerReadFirst} from './native-owner-read';
export function legacyAttachmentScopecollaboration(db:SqlDatabase,kind:string,id:string){if(kind!=='social_draft')return Promise.resolve(null);return nativeOwnerReadFirst<{company_id:string;branch_id:string|null;department_id:string|null;version:number}>(db,'system','legacy_attachment_scope_social_draft',[id]);}
