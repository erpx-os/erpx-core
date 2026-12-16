import 'server-only';
import type {WorkContext} from '@erpx/identity-access-server/public/authorization';
import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';
import {foundationAttachmentOrganizationSourceLocks,foundationAttachmentOrganizationSourceImage} from '@erpx/organization-server/public/attachment-read-sources';
import {nativeCompanyProvisioningAttachmentImage,nativeManageOwnerLockStatement} from './native-owner-read';

export function isCompanyProvisioningAttachmentReadTarget(target:string){return target==='company_provisioning';}
export async function companyProvisioningAttachmentReadSourceLocks(database:SqlDatabase){return [...foundationAttachmentOrganizationSourceLocks(database),await nativeManageOwnerLockStatement('manage_lock_company_provisioning_share_row_exclusive',[],database)];}
/** targetId is the actual Company primary key, never a guessed operation ID. */
export async function companyProvisioningAttachmentReadSourceImage(database:SqlDatabase,actor:WorkContext,type:string,id:string){
 if(!isCompanyProvisioningAttachmentReadTarget(type))return null;
 const source=await nativeCompanyProvisioningAttachmentImage(database,id,actor.companyId);
 return source?JSON.stringify({source,company:await foundationAttachmentOrganizationSourceImage(database,actor.companyId)}):null;
}
