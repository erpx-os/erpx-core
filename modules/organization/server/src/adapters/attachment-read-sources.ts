import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {nativeOrgLock,nativeOrgOne} from './native-organization-owner-write';
import {nativeOrgLockStatement} from './native-organization-lock';

/** Company foundation facts only; this point witness never grants Organization
 * management or provider access. All native rows remain inside the read unit. */
export function isOrganizationAttachmentReadTarget(target:string){return target==='organization_node'||target==='organization_change';}
export async function organizationAttachmentReadSourceLocks(database:SqlDatabase,companyId:string){return [await nativeOrgLock(database,companyId,'org_lock_attachment_read_sources')];}
export function foundationAttachmentOrganizationSourceLocks(database:SqlDatabase){return [nativeOrgLockStatement(database,'org_lock_foundation_attachment_source')];}
export function foundationAttachmentOrganizationSourceImage(database:SqlDatabase,companyId:string){return nativeOrgOne<{image:string}>(database,companyId,'attachment_organization_source_image',[companyId]).then(row=>row?.image??null);}
export async function organizationAttachmentReadSourceImage(database:SqlDatabase,actor:WorkContext,type:string,id:string){
 if(!isOrganizationAttachmentReadTarget(type))return null;
 const kind=type==='organization_node'?'attachment_source_node_image':'attachment_source_change_image';
 return nativeOrgOne<{image:string}>(database,actor.companyId,kind,[id,actor.companyId]).then(row=>row?.image??null);
}
